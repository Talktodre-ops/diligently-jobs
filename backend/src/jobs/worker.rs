//! The job workers and the periodic sweeps, each in its own supervised task.
//!
//! `JobsConfig::workers` loops claim and run jobs. Every job runs in a task of
//! its own under a time limit, so a hung job is stopped and a panicking one
//! is caught and marked failed; neither takes the worker down. The sweeps
//! (lost jobs, follow-up reminders, the Monday email) run on a separate loop,
//! so a slow job never delays an email. A loop that ends for any reason is
//! started again by its supervisor.

use std::future::Future;
use std::time::Duration;

use anyhow::anyhow;
use tokio::task::{JoinError, JoinHandle};
use tokio::time::sleep;

use super::Job;
use crate::AppState;

const IDLE_POLL_INTERVAL: Duration = Duration::from_secs(1);
const CLAIM_ERROR_BACKOFF: Duration = Duration::from_secs(5);
const SWEEP_TICK: Duration = Duration::from_secs(5);
const REMINDER_SWEEP_EVERY: Duration = Duration::from_secs(60);
const WEEKLY_SWEEP_EVERY: Duration = Duration::from_secs(5 * 60);
const STUCK_SWEEP_EVERY: Duration = Duration::from_secs(30);
/// Pause before a supervisor starts a loop again, so a loop that fails on
/// start cannot spin.
const RESTART_AFTER: Duration = Duration::from_secs(1);

/// Start the job workers and the sweeps.
pub fn spawn(state: AppState) {
    let workers = state.config.jobs.workers;
    tracing::info!(workers, "jobs: starting workers");
    for _ in 0..workers {
        let state = state.clone();
        supervise("job worker", move || run_jobs(state.clone()));
    }
    supervise("sweeps", move || run_sweeps(state.clone()));
}

/// Run the loop `make` builds in its own task, and start a new one whenever
/// it returns or panics.
pub fn supervise<F, Fut>(name: &'static str, mut make: F) -> JoinHandle<()>
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(async move {
        loop {
            match tokio::spawn(make()).await {
                Ok(()) => tracing::warn!(name, "loop stopped; starting it again"),
                Err(err) if err.is_panic() => {
                    tracing::error!(name, error = %panic_message(err), "loop panicked; starting it again")
                }
                // Cancelled: the runtime is shutting down.
                Err(_) => return,
            }
            sleep(RESTART_AFTER).await;
        }
    })
}

async fn run_jobs(state: AppState) {
    loop {
        match process_one(&state).await {
            Ok(true) => {} // There may be more work ready.
            Ok(false) => sleep(IDLE_POLL_INTERVAL).await,
            Err(err) => {
                tracing::error!(?err, "jobs: claim failed, backing off");
                sleep(CLAIM_ERROR_BACKOFF).await;
            }
        }
    }
}

async fn run_sweeps(state: AppState) {
    // Due straight away: lost jobs are re-queued at boot.
    let mut last_stuck = std::time::Instant::now() - STUCK_SWEEP_EVERY;
    let mut last_reminders = std::time::Instant::now() - REMINDER_SWEEP_EVERY;
    let mut last_weekly = std::time::Instant::now() - WEEKLY_SWEEP_EVERY;
    loop {
        if last_stuck.elapsed() >= STUCK_SWEEP_EVERY {
            last_stuck = std::time::Instant::now();
            match super::recover_stuck(&state.db).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(n, "jobs: lost running jobs re-queued or failed"),
                Err(err) => tracing::warn!(?err, "jobs: stuck-job sweep failed (continuing)"),
            }
        }
        if last_reminders.elapsed() >= REMINDER_SWEEP_EVERY {
            last_reminders = std::time::Instant::now();
            match crate::followups::sweep(&state).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(sent = n, "reminders: sent"),
                Err(err) => tracing::error!(?err, "reminders: sweep failed"),
            }
        }
        if last_weekly.elapsed() >= WEEKLY_SWEEP_EVERY {
            last_weekly = std::time::Instant::now();
            match crate::digest::weekly_sweep(&state).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(sent = n, "weekly summaries: sent"),
                Err(err) => tracing::error!(?err, "weekly summaries: sweep failed"),
            }
        }
        sleep(SWEEP_TICK).await;
    }
}

/// Claim and run at most one ready job. Returns `Ok(false)` when the queue had
/// nothing ready. Workers call this; tests call it directly so job execution
/// is deterministic instead of racing a background task.
pub async fn process_one(state: &AppState) -> Result<bool, sqlx::Error> {
    let Some(job) = super::claim_next(&state.db).await? else {
        return Ok(false);
    };
    run_claimed(state, job).await;
    Ok(true)
}

/// Stops the heartbeat however the job ends.
struct AbortOnDrop(JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn run_claimed(state: &AppState, job: Job) {
    let job_id = job.id;
    let kind = job.kind.clone();
    tracing::info!(%job_id, %kind, attempt = job.attempts, "jobs: claimed");

    // Keep the heartbeat fresh while the handler runs, so the sweep can tell
    // live work from lost. Dropped (and so stopped) on every path out.
    let _beat = AbortOnDrop({
        let db = state.db.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(super::HEARTBEAT_EVERY);
            tick.tick().await; // the claim already stamped it
            loop {
                tick.tick().await;
                if let Err(err) = super::heartbeat(&db, job_id).await {
                    tracing::warn!(%job_id, ?err, "jobs: heartbeat failed");
                }
            }
        })
    });

    // The handler runs in its own task: a panic comes back as a JoinError
    // instead of unwinding through the worker, and a timeout can abort it.
    // Aborting drops the handler's future, which kills a running Tectonic
    // (spawned with kill_on_drop) and cancels an AI request in flight.
    let limit = state.config.jobs.timeout(&kind);
    let task = {
        let state = state.clone();
        let job = job.clone();
        tokio::spawn(async move { super::handlers::dispatch(&state, &job).await })
    };
    let abort = task.abort_handle();
    let outcome = match tokio::time::timeout(limit, task).await {
        Ok(Ok(result)) => result,
        Ok(Err(err)) => Err(anyhow!(panic_message(err))),
        Err(_) => {
            abort.abort();
            Err(anyhow!("timed out after {} s", limit.as_secs()))
        }
    };

    match outcome {
        Ok(result) => {
            if let Err(err) = super::mark_done(&state.db, job_id, result).await {
                tracing::error!(%job_id, ?err, "jobs: mark_done failed");
            } else {
                tracing::info!(%job_id, %kind, "jobs: done");
            }
        }
        Err(handler_err) => {
            let msg = format!("{handler_err:#}");
            tracing::warn!(%job_id, %kind, error = %msg, "jobs: handler failed");
            if let Err(err) = super::mark_failed(&state.db, &job, &msg).await {
                tracing::error!(%job_id, ?err, "jobs: mark_failed failed");
            }
        }
    }
}

fn panic_message(err: JoinError) -> String {
    if err.is_cancelled() {
        return "the job was cancelled".to_string();
    }
    let payload = err.into_panic();
    let detail = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no message".to_string());
    format!("the job panicked: {detail}")
}
