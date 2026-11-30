//! Async jobs subsystem.
//!
//! API handlers enqueue rows into `jobs` and return immediately with a job id.
//! A small pool of workers (see `worker.rs`) claims rows with
//! `for update skip locked`, runs each under a time limit, and marks it done
//! or failed. One user holds at most `RUNNING_PER_USER` workers at a time and
//! may have at most `WAITING_PER_USER` jobs queued or running, so one person's
//! work cannot starve everyone else's.

pub mod handlers;
pub mod worker;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::error::AppError;

/// A running job whose heartbeat is older than this has lost its worker and is
/// re-queued by the sweep. Several heartbeats fit in the window, so a slow
/// database write never re-queues live work.
pub const STUCK_RUNNING_AFTER: ChronoDuration = ChronoDuration::seconds(90);

/// How often a worker stamps the job it is running.
pub const HEARTBEAT_EVERY: std::time::Duration = std::time::Duration::from_secs(20);

/// Jobs one user may have running at once. The rest wait while other users'
/// jobs take the free workers. Two workers can claim for the same user in the
/// same instant, so this is a fairness limit, not a hard one.
pub const RUNNING_PER_USER: i64 = 2;

/// Jobs one user may have queued or running before new ones are refused.
pub const WAITING_PER_USER: i64 = 20;

/// A job lost by its worker is re-queued even past its retry budget, because
/// deploys and restarts cut work off routinely. Past this many extra claims
/// the job itself is likely what keeps taking the worker down, so it fails.
pub const EXTRA_CLAIMS_AFTER_LOSS: i32 = 2;

/// How the job workers run.
#[derive(Debug, Clone)]
pub struct JobsConfig {
    /// JOB_WORKERS: jobs that run at the same time in this process (1 to 16).
    pub workers: usize,
    /// Replaces every per-kind time limit. Tests use it to stop a hung job
    /// quickly; production leaves it unset.
    pub timeout_override: Option<std::time::Duration>,
}

impl Default for JobsConfig {
    fn default() -> Self {
        Self {
            workers: 3,
            timeout_override: None,
        }
    }
}

impl JobsConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        let mut c = Self::default();
        if let Ok(v) = std::env::var("JOB_WORKERS") {
            let n: usize = v
                .trim()
                .parse()
                .map_err(|_| anyhow::anyhow!("JOB_WORKERS must be a whole number"))?;
            anyhow::ensure!(
                (1..=16).contains(&n),
                "JOB_WORKERS must be between 1 and 16"
            );
            c.workers = n;
        }
        Ok(c)
    }

    /// How long a job of `kind` may run before it is stopped and counted as
    /// a failed attempt. Generous: each AI call has its own 180 s timeout,
    /// and a first render may download LaTeX packages.
    pub fn timeout(&self, kind: &str) -> std::time::Duration {
        use std::time::Duration;
        if let Some(t) = self.timeout_override {
            return t;
        }
        match kind {
            crate::pipeline::KIND => Duration::from_secs(15 * 60),
            handlers::KIND_CV_PARSE | handlers::KIND_ATS_SCORE => Duration::from_secs(6 * 60),
            handlers::KIND_CV_RENDER | handlers::KIND_COVER_LETTER_RENDER => {
                Duration::from_secs(4 * 60)
            }
            _ => Duration::from_secs(5 * 60),
        }
    }
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Job {
    pub id: Uuid,
    /// Owner. Handlers scope every read and write, and storage keys, to it.
    pub user_id: Uuid,
    pub kind: String,
    pub payload: serde_json::Value,
    pub status: String,
    pub result: Option<serde_json::Value>,
    pub attempts: i32,
    pub max_attempts: i32,
    pub last_error: Option<String>,
    pub scheduled_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Step-by-step progress for multi-step jobs (the application pipeline).
    pub progress: Option<serde_json::Value>,
}

/// Enqueue a job. Returns the persisted row so the caller can hand the id to
/// the client for status polling.
pub async fn enqueue(
    pool: &PgPool,
    user_id: Uuid,
    kind: &str,
    payload: serde_json::Value,
    max_attempts: i32,
) -> Result<Job, AppError> {
    enqueue_with_progress(pool, user_id, kind, payload, max_attempts, None).await
}

/// Enqueue with initial step progress, so the first poll already lists the
/// steps the Running screen shows.
pub async fn enqueue_with_progress(
    pool: &PgPool,
    user_id: Uuid,
    kind: &str,
    payload: serde_json::Value,
    max_attempts: i32,
    progress: Option<serde_json::Value>,
) -> Result<Job, AppError> {
    // The count and the insert are one statement, so a burst of requests
    // cannot slip past the limit between a check and a write.
    let job = sqlx::query_as::<_, Job>(
        r#"
        insert into jobs (kind, payload, max_attempts, user_id, progress)
        select $1, $2, $3, $4, $5
        where (select count(*) from jobs
               where user_id = $4 and status in ('queued', 'running')) < $6
        returning
            id, user_id, kind, payload, status, result, attempts, max_attempts,
            last_error, scheduled_at, started_at, completed_at, created_at, updated_at, progress
        "#,
    )
    .bind(kind)
    .bind(&payload)
    .bind(max_attempts)
    .bind(user_id)
    .bind(progress)
    .bind(WAITING_PER_USER)
    .fetch_optional(pool)
    .await?;
    job.ok_or_else(|| {
        AppError::coded(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "too_many_jobs",
            "You have a lot of work waiting already. Try again once some of it finishes.",
        )
    })
}

pub async fn get_by_id(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<Option<Job>, AppError> {
    let job = sqlx::query_as::<_, Job>(
        r#"
        select
            id, user_id, kind, payload, status, result, attempts, max_attempts,
            last_error, scheduled_at, started_at, completed_at, created_at, updated_at, progress
        from jobs
        where id = $1 and user_id = $2
        "#,
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(job)
}

/// Atomically claim the oldest ready job whose owner is not already using
/// `RUNNING_PER_USER` workers.
///
/// Uses `for update skip locked` so workers never double-claim the same row.
/// Returns `None` when nothing is ready.
pub async fn claim_next(pool: &PgPool) -> Result<Option<Job>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let candidate: Option<Job> = sqlx::query_as::<_, Job>(
        r#"
        select
            id, user_id, kind, payload, status, result, attempts, max_attempts,
            last_error, scheduled_at, started_at, completed_at, created_at, updated_at, progress
        from jobs
        where status = 'queued' and scheduled_at <= now()
          and (select count(*) from jobs r
               where r.user_id = jobs.user_id and r.status = 'running') < $1
        order by scheduled_at asc
        for update skip locked
        limit 1
        "#,
    )
    .bind(RUNNING_PER_USER)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(mut job) = candidate else {
        tx.commit().await?;
        return Ok(None);
    };

    let updated = sqlx::query_as::<_, Job>(
        r#"
        update jobs
        set status = 'running',
            attempts = attempts + 1,
            started_at = coalesce(started_at, now()),
            heartbeat_at = now()
        where id = $1
        returning
            id, user_id, kind, payload, status, result, attempts, max_attempts,
            last_error, scheduled_at, started_at, completed_at, created_at, updated_at, progress
        "#,
    )
    .bind(job.id)
    .fetch_one(&mut *tx)
    .await?;
    job = updated;

    tx.commit().await?;
    Ok(Some(job))
}

pub async fn mark_done(
    pool: &PgPool,
    id: Uuid,
    result: serde_json::Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        update jobs
        set status = 'done',
            result = $2,
            completed_at = now(),
            last_error = null
        where id = $1
        "#,
    )
    .bind(id)
    .bind(&result)
    .execute(pool)
    .await?;
    Ok(())
}

/// Mark a job failed. If retryable (attempts < max_attempts) the row is
/// re-queued with exponential backoff (2^attempts seconds, capped at 5 min).
/// Otherwise the row is terminal `failed`.
pub async fn mark_failed(pool: &PgPool, job: &Job, error: &str) -> Result<(), sqlx::Error> {
    if job.attempts < job.max_attempts {
        let backoff_secs = (1_u64 << job.attempts.min(8) as u32).min(300);
        let backoff = ChronoDuration::seconds(backoff_secs as i64);
        sqlx::query(
            r#"
            update jobs
            set status = 'queued',
                last_error = $2,
                scheduled_at = now() + $3::interval
            where id = $1
            "#,
        )
        .bind(job.id)
        .bind(error)
        .bind(format!("{} seconds", backoff.num_seconds()))
        .execute(pool)
        .await?;
    } else {
        sqlx::query(
            r#"
            update jobs
            set status = 'failed',
                last_error = $2,
                completed_at = now()
            where id = $1
            "#,
        )
        .bind(job.id)
        .bind(error)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Stamp a running job so the sweep knows its worker is alive.
pub async fn heartbeat(pool: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("update jobs set heartbeat_at = now() where id = $1 and status = 'running'")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Re-queue running jobs whose worker went away: no heartbeat for
/// STUCK_RUNNING_AFTER (rows from before heartbeats existed fall back to
/// started_at). Runs at boot and periodically, so work cut off by a restart
/// resumes within about two minutes. Handlers are idempotent per step, so a
/// re-run continues rather than duplicating. A job already claimed
/// `EXTRA_CLAIMS_AFTER_LOSS` times past its retry budget fails instead.
pub async fn recover_stuck(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let res = sqlx::query(
        r#"
        update jobs
        set status = case when attempts >= max_attempts + $2 then 'failed' else 'queued' end,
            scheduled_at = now(),
            completed_at = case when attempts >= max_attempts + $2 then now() end,
            last_error = case when attempts >= max_attempts + $2
                              then 'The worker stopped responding while running this job.'
                              else last_error end
        where status = 'running'
          and coalesce(heartbeat_at, started_at) < now() - $1::interval
        "#,
    )
    .bind(format!("{} seconds", STUCK_RUNNING_AFTER.num_seconds()))
    .bind(EXTRA_CLAIMS_AFTER_LOSS)
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

/// Idempotency helper for callers that don't want to enqueue a duplicate.
/// Returns Some(existing) if a job of the same kind with a payload that JSON-equals
/// `payload_match` is already queued or running.
pub async fn find_active(
    pool: &PgPool,
    user_id: Uuid,
    kind: &str,
    payload_match: &serde_json::Value,
) -> Result<Option<Job>, sqlx::Error> {
    sqlx::query_as::<_, Job>(
        r#"
        select
            id, user_id, kind, payload, status, result, attempts, max_attempts,
            last_error, scheduled_at, started_at, completed_at, created_at, updated_at, progress
        from jobs
        where kind = $1
          and user_id = $3
          and status in ('queued', 'running')
          and payload @> $2
        order by created_at desc
        limit 1
        "#,
    )
    .bind(kind)
    .bind(payload_match)
    .bind(user_id)
    .fetch_optional(pool)
    .await
}
