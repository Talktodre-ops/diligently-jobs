//! The job workers: a hung job is stopped, a panicking job is caught, one
//! user cannot take every worker or queue without limit, lost jobs come back
//! but not forever, and a loop that dies is started again.

use crate::common;
use crate::fixture;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use common::TestApp;
use diligently_api::jobs::{self, worker};
use fixture::{answer_everything, ready_user, JD};
use serde_json::json;
use uuid::Uuid;

async fn user_id(app: &TestApp, email: &str) -> Uuid {
    sqlx::query_scalar("select id from users where email = $1")
        .bind(email)
        .fetch_one(&app.state.db)
        .await
        .unwrap()
}

async fn job_row(app: &TestApp, id: &str) -> (String, Option<String>) {
    sqlx::query_as("select status, last_error from jobs where id = $1::uuid")
        .bind(id)
        .fetch_one(&app.state.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_job_that_hangs_is_stopped_and_counted_as_a_failed_attempt() {
    let app =
        TestApp::spawn_with(|c| c.jobs.timeout_override = Some(Duration::from_millis(300))).await;
    let c = ready_user(&app, "ada@example.com").await;
    answer_everything(&app);
    app.ai.hang("jd_analysis");

    let res = c
        .post("/v1/applications/start", json!({ "jd_text": JD }))
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let job = res.body["job_id"].as_str().unwrap().to_string();

    let ran = tokio::time::timeout(Duration::from_secs(10), app.drain_jobs())
        .await
        .expect("the worker came back instead of waiting forever");
    assert_eq!(ran, 1);
    let (status, error) = job_row(&app, &job).await;
    // The first of two attempts: back in the queue with a delay.
    assert_eq!(status, "queued");
    assert!(error.unwrap_or_default().contains("timed out"));
}

#[tokio::test]
async fn a_job_that_panics_fails_and_the_worker_carries_on() {
    let app = TestApp::spawn().await;
    let c = ready_user(&app, "ada@example.com").await;
    answer_everything(&app);
    app.ai.panic_on("jd_analysis");

    let res = c
        .post("/v1/applications/start", json!({ "jd_text": JD }))
        .await;
    let job = res.body["job_id"].as_str().unwrap().to_string();
    assert_eq!(app.drain_jobs().await, 1, "the panic did not escape");
    let (status, error) = job_row(&app, &job).await;
    assert_eq!(status, "queued", "retried like any failure");
    assert!(error.unwrap_or_default().contains("panicked"));

    // The same worker runs the next job.
    common::verified_user(&app, "eve@example.com").await;
    let eve = user_id(&app, "eve@example.com").await;
    let queued = jobs::enqueue(&app.state.db, eve, "no_such_kind", json!({}), 1)
        .await
        .unwrap();
    assert!(worker::process_one(&app.state).await.unwrap());
    let (status, _) = job_row(&app, &queued.id.to_string()).await;
    assert_eq!(status, "failed", "handled, not stuck in running");
}

#[tokio::test]
async fn one_user_cannot_hold_every_worker() {
    let app = TestApp::spawn().await;
    common::verified_user(&app, "ada@example.com").await;
    common::verified_user(&app, "eve@example.com").await;
    let ada = user_id(&app, "ada@example.com").await;
    let eve = user_id(&app, "eve@example.com").await;

    // Ada already has the per-user number of jobs running, and one more
    // waiting that was queued first.
    for _ in 0..jobs::RUNNING_PER_USER {
        let j = jobs::enqueue(&app.state.db, ada, "cv_render", json!({}), 1)
            .await
            .unwrap();
        sqlx::query("update jobs set status = 'running', heartbeat_at = now() where id = $1")
            .bind(j.id)
            .execute(&app.state.db)
            .await
            .unwrap();
    }
    let ada_waiting = jobs::enqueue(&app.state.db, ada, "cv_render", json!({}), 1)
        .await
        .unwrap();
    let eve_job = jobs::enqueue(&app.state.db, eve, "cv_render", json!({}), 1)
        .await
        .unwrap();

    let claimed = jobs::claim_next(&app.state.db).await.unwrap().unwrap();
    assert_eq!(claimed.id, eve_job.id, "Eve goes ahead of Ada's third job");
    assert!(jobs::claim_next(&app.state.db).await.unwrap().is_none());

    // Once one of Ada's finishes, her waiting job is next.
    sqlx::query(
        "update jobs set status = 'done' where user_id = $1 and status = 'running' and id <> $2",
    )
    .bind(ada)
    .bind(ada_waiting.id)
    .execute(&app.state.db)
    .await
    .unwrap();
    let next = jobs::claim_next(&app.state.db).await.unwrap().unwrap();
    assert_eq!(next.id, ada_waiting.id);
}

#[tokio::test]
async fn a_user_cannot_queue_without_limit() {
    let app = TestApp::spawn().await;
    let c = ready_user(&app, "ada@example.com").await;
    let ada = user_id(&app, "ada@example.com").await;
    for _ in 0..jobs::WAITING_PER_USER {
        jobs::enqueue(&app.state.db, ada, "cv_render", json!({}), 1)
            .await
            .unwrap();
    }
    assert!(jobs::enqueue(&app.state.db, ada, "cv_render", json!({}), 1)
        .await
        .is_err());

    // Through the API it is a 429 with a code the app can show.
    answer_everything(&app);
    let res = c
        .post("/v1/applications/start", json!({ "jd_text": JD }))
        .await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
    assert_eq!(res.body["error"]["code"], "too_many_jobs");

    // Other people are not affected.
    common::verified_user(&app, "eve@example.com").await;
    let eve = user_id(&app, "eve@example.com").await;
    assert!(jobs::enqueue(&app.state.db, eve, "cv_render", json!({}), 1)
        .await
        .is_ok());
}

#[tokio::test]
async fn a_lost_job_comes_back_but_not_forever() {
    let app = TestApp::spawn().await;
    common::verified_user(&app, "ada@example.com").await;
    let ada = user_id(&app, "ada@example.com").await;
    let lost = |attempts: i32| {
        let db = app.state.db.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                r#"
                insert into jobs (user_id, kind, payload, status, attempts, max_attempts,
                                  started_at, heartbeat_at)
                values ($1, 'cv_render', '{}'::jsonb, 'running', $2, 1,
                        now() - interval '10 minutes', now() - interval '5 minutes')
                returning id
                "#,
            )
            .bind(ada)
            .bind(attempts)
            .fetch_one(&db)
            .await
            .unwrap()
        }
    };
    // Cut off by a deploy on its only attempt: it resumes.
    let deploy = lost(1).await;
    // Claimed twice more after its budget and lost every time: the job
    // itself is taking the worker down.
    let poison = lost(1 + jobs::EXTRA_CLAIMS_AFTER_LOSS).await;

    assert_eq!(jobs::recover_stuck(&app.state.db).await.unwrap(), 2);
    let (s1, _) = job_row(&app, &deploy.to_string()).await;
    let (s2, e2) = job_row(&app, &poison.to_string()).await;
    assert_eq!(s1, "queued");
    assert_eq!(s2, "failed");
    assert!(e2.unwrap_or_default().contains("stopped responding"));
}

#[tokio::test]
async fn a_loop_that_dies_is_started_again() {
    let runs = Arc::new(AtomicUsize::new(0));
    let seen = runs.clone();
    let handle = worker::supervise("test loop", move || {
        let runs = seen.clone();
        async move {
            if runs.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("first run dies");
            }
            std::future::pending::<()>().await;
        }
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        while runs.load(Ordering::SeqCst) < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the supervisor started the loop again");
    handle.abort();
}
