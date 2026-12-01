//! After the application goes out: stages (the Jobs tabs), "I sent it" with
//! a follow-up reminder, and pipeline retry.

use axum::extract::State;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::extract::{Json, Path};
use crate::{jobs, pipeline, validate, AppState};

pub const STAGES: &[&str] = &["saved", "applied", "interviewing", "offer", "closed"];

pub async fn event(
    db: &PgPool,
    uid: Uuid,
    app_id: Uuid,
    kind: &str,
    payload: Value,
) -> Result<(), AppError> {
    sqlx::query(
        "insert into events (kind, payload, application_id, user_id) values ($1, $2, $3, $4)",
    )
    .bind(kind)
    .bind(payload)
    .bind(app_id)
    .bind(uid)
    .execute(db)
    .await?;
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageRequest {
    pub stage: String,
}

/// PATCH /v1/applications/{id}/stage. Closing an application cancels its
/// pending reminders.
pub async fn set_stage(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(app_id): Path<Uuid>,
    Json(req): Json<StageRequest>,
) -> Result<Json<Value>, AppError> {
    validate::one_of("stage", &req.stage, STAGES)?;
    let previous: String = sqlx::query_scalar(
        r#"
        with old as (select stage from applications where id = $1 and user_id = $2)
        update applications a set stage = $3,
            submitted_at = case when $3 = 'applied' then coalesce(a.submitted_at, now()) else a.submitted_at end
        from old where a.id = $1 and a.user_id = $2
        returning old.stage
        "#,
    )
    .bind(app_id)
    .bind(user.id)
    .bind(&req.stage)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    if req.stage == "closed" || req.stage == "offer" {
        sqlx::query("update reminders set status = 'cancelled' where application_id = $1 and user_id = $2 and status = 'scheduled'")
            .bind(app_id)
            .bind(user.id)
            .execute(&state.db)
            .await?;
    }
    if previous != req.stage {
        event(
            &state.db,
            user.id,
            app_id,
            "stage_changed",
            json!({ "from": previous, "to": req.stage }),
        )
        .await?;
    }
    Ok(Json(
        json!({ "application_id": app_id, "stage": req.stage }),
    ))
}

#[derive(Debug, Serialize, FromRow)]
pub struct ReminderOut {
    pub id: Uuid,
    pub application_id: Uuid,
    pub due_at: DateTime<Utc>,
    pub status: String,
    pub sent_at: Option<DateTime<Utc>>,
}

pub const REMINDER_COLS: &str = "id, application_id, due_at, status, sent_at";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppliedRequest {
    /// Days until the follow-up reminder (the Send screen offers 5, 7, 10).
    /// None means no reminder.
    pub reminder_days: Option<i64>,
}

/// POST /v1/applications/{id}/applied: the user confirms they sent it.
/// Marks the application applied and schedules one follow-up reminder,
/// replacing any earlier scheduled one.
pub async fn mark_applied(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(app_id): Path<Uuid>,
    Json(req): Json<AppliedRequest>,
) -> Result<Json<Value>, AppError> {
    if let Some(d) = req.reminder_days {
        if !(1..=30).contains(&d) {
            return Err(AppError::validation(
                "reminder_days",
                "Choose between 1 and 30 days.",
            ));
        }
    }
    let due_at = match req.reminder_days {
        Some(d) => {
            Some(crate::followups::reminder_due_at(&state.db, user.id, d, Utc::now()).await?)
        }
        None => None,
    };
    let mut tx = state.db.begin().await?;
    let updated = sqlx::query(
        "update applications set stage = 'applied', submitted_at = coalesce(submitted_at, now()) where id = $1 and user_id = $2",
    )
    .bind(app_id)
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    sqlx::query("update reminders set status = 'cancelled' where application_id = $1 and user_id = $2 and status = 'scheduled'")
        .bind(app_id)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    let reminder = match due_at {
        Some(due) => Some(
            sqlx::query_as::<_, ReminderOut>(&format!(
                "insert into reminders (user_id, application_id, due_at) values ($1, $2, $3) returning {REMINDER_COLS}"
            ))
            .bind(user.id)
            .bind(app_id)
            .bind(due)
            .fetch_one(&mut *tx)
            .await?,
        ),
        None => None,
    };
    tx.commit().await?;
    event(
        &state.db,
        user.id,
        app_id,
        "applied",
        json!({ "reminder_days": req.reminder_days }),
    )
    .await?;
    Ok(Json(
        json!({ "application_id": app_id, "stage": "applied", "reminder": reminder }),
    ))
}

/// GET /v1/applications/stages: counts for the Jobs tabs.
pub async fn stage_counts(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Value>, AppError> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "select stage, count(*) from applications where user_id = $1 group by stage",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let mut counts = serde_json::Map::new();
    for s in STAGES {
        let n = rows
            .iter()
            .find(|(k, _)| k == s)
            .map(|(_, n)| *n)
            .unwrap_or(0);
        counts.insert((*s).to_string(), json!(n));
    }
    Ok(Json(json!({ "stages": counts })))
}

#[derive(Deserialize)]
pub struct BoardQuery {
    pub limit: Option<i64>,
}

#[derive(Serialize, FromRow)]
pub struct BoardRow {
    pub id: Uuid,
    pub company: Option<String>,
    pub role: Option<String>,
    pub status: String,
    pub stage: String,
    pub submitted_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(skip)]
    pub before: Option<i32>,
    #[serde(skip)]
    pub projected: Option<i32>,
    #[serde(skip)]
    pub decided: i64,
    #[serde(skip)]
    pub total: i64,
}

#[derive(Serialize)]
pub struct BoardItem {
    #[serde(flatten)]
    pub row: BoardRow,
    /// The match score the workspace shows, null before the first score.
    pub score: Option<i64>,
}

/// GET /v1/applications/board: the Jobs and Home lists, newest change first.
/// Only what a card shows, with its match score, so the list is one small
/// request instead of every posting's text plus a brief per card.
pub async fn board(
    State(state): State<AppState>,
    user: CurrentUser,
    axum::extract::Query(q): axum::extract::Query<BoardQuery>,
) -> Result<Json<Vec<BoardItem>>, AppError> {
    let limit = q.limit.unwrap_or(500).clamp(1, 500);
    let rows: Vec<BoardRow> = sqlx::query_as(
        r#"
        select a.id, a.company, a.role, a.status, a.stage, a.submitted_at, a.created_at, a.updated_at,
               (select score from ats_scores s where s.application_id = a.id and s.kind = 'before'
                 order by s.created_at desc limit 1) as before,
               (select score from ats_scores s where s.application_id = a.id and s.kind = 'projected'
                 order by s.created_at desc limit 1) as projected,
               (select count(*) from tailored_bullets t where t.application_id = a.id
                 and t.status in ('pending', 'accepted', 'edited'))
                 + (case when a.tailored_summary is not null
                         and a.summary_status in ('pending', 'accepted') then 1 else 0 end) as decided,
               (select count(*) from tailored_bullets t where t.application_id = a.id)
                 + (case when a.tailored_summary is not null then 1 else 0 end) as total
        from applications a
        where a.user_id = $1
        order by a.updated_at desc
        limit $2
        "#,
    )
    .bind(user.id)
    .bind(limit)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| {
                let score = pipeline::current_score(
                    row.before.map(i64::from),
                    row.projected.map(i64::from),
                    row.decided,
                    row.total,
                );
                BoardItem { row, score }
            })
            .collect(),
    ))
}

/// POST /v1/applications/{id}/pipeline/retry: queue the pipeline again after
/// it failed. Finished steps are skipped, so only the failed work reruns.
pub async fn retry_pipeline(
    State(state): State<AppState>,
    crate::auth::VerifiedUser(user): crate::auth::VerifiedUser,
    Path(app_id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let (job_id, options): (Option<Uuid>, Value) = sqlx::query_as(
        "select pipeline_job_id, options from applications where id = $1 and user_id = $2",
    )
    .bind(app_id)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    if let Some(id) = job_id {
        if let Some(j) = jobs::get_by_id(&state.db, user.id, id).await? {
            if j.status != "failed" {
                return Err(AppError::conflict(
                    "pipeline_not_failed",
                    "This job is still running or already finished.",
                ));
            }
        }
    }
    let research = options
        .get("research")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let letter = options
        .get("letter")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let job = jobs::enqueue_with_progress(
        &state.db,
        user.id,
        pipeline::KIND,
        json!({ "application_id": app_id }),
        2,
        Some(pipeline::initial_progress(research, letter)),
    )
    .await?;
    sqlx::query("update applications set pipeline_job_id = $3 where id = $1 and user_id = $2")
        .bind(app_id)
        .bind(user.id)
        .bind(job.id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "job_id": job.id, "progress": job.progress })))
}

/// GET /v1/applications/{id}/follow-ups: newest draft per channel and the
/// newest reminder, for the Follow-up screen.
pub async fn follow_ups(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(app_id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    use crate::followups::{FollowUpOut, FOLLOW_UP_COLS};
    crate::routes::ensure_application(&state.db, user.id, app_id).await?;
    let mut drafts = serde_json::Map::new();
    for ch in crate::prompts::follow_up::CHANNELS {
        let d = sqlx::query_as::<_, FollowUpOut>(&format!(
            "select {FOLLOW_UP_COLS} from follow_ups where application_id = $1 and user_id = $2 and channel = $3 order by created_at desc limit 1"
        ))
        .bind(app_id)
        .bind(user.id)
        .bind(ch)
        .fetch_optional(&state.db)
        .await?;
        drafts.insert((*ch).to_string(), json!(d));
    }
    let reminder = sqlx::query_as::<_, ReminderOut>(&format!(
        "select {REMINDER_COLS} from reminders where application_id = $1 and user_id = $2 and status <> 'cancelled' order by created_at desc limit 1"
    ))
    .bind(app_id)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?;
    Ok(Json(json!({ "drafts": drafts, "reminder": reminder })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftRequest {
    pub channel: String,
}

/// POST /v1/applications/{id}/follow-ups: write a new draft for a channel.
pub async fn new_follow_up(
    State(state): State<AppState>,
    crate::auth::VerifiedUser(user): crate::auth::VerifiedUser,
    Path(app_id): Path<Uuid>,
    Json(req): Json<DraftRequest>,
) -> Result<Json<Value>, AppError> {
    validate::one_of("channel", &req.channel, crate::prompts::follow_up::CHANNELS)?;
    crate::routes::ensure_application(&state.db, user.id, app_id).await?;
    let d = crate::followups::draft(&state, user.id, app_id, &req.channel).await?;
    Ok(Json(json!({ "draft": d })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnoozeRequest {
    pub days: i64,
}

/// POST /v1/reminders/{id}/snooze: remind again in 1 to 14 days, at the
/// user's send hour in their zone.
pub async fn snooze(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(req): Json<SnoozeRequest>,
) -> Result<Json<Value>, AppError> {
    if !(1..=14).contains(&req.days) {
        return Err(AppError::validation("days", "Snooze for 1 to 14 days."));
    }
    let due = crate::followups::reminder_due_at(&state.db, user.id, req.days, Utc::now()).await?;
    let r = sqlx::query_as::<_, ReminderOut>(&format!(
        r#"
        update reminders set status = 'scheduled', attempts = 0, due_at = $3
        where id = $1 and user_id = $2 and status in ('scheduled', 'sent', 'failed')
        returning {REMINDER_COLS}
        "#
    ))
    .bind(id)
    .bind(user.id)
    .bind(due)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(Json(json!({ "reminder": r })))
}

/// POST /v1/reminders/{id}/done: the user followed up.
pub async fn reminder_done(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let r = sqlx::query_as::<_, ReminderOut>(&format!(
        "update reminders set status = 'done' where id = $1 and user_id = $2 and status <> 'cancelled' returning {REMINDER_COLS}"
    ))
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    event(
        &state.db,
        user.id,
        r.application_id,
        "followed_up",
        json!({ "reminder_id": id }),
    )
    .await?;
    Ok(Json(json!({ "reminder": r })))
}
