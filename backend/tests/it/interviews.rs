//! Interview sessions: saving notes keeps a session open, and it ends only
//! when the client sends the end time.

use crate::common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::json;

#[tokio::test]
async fn saving_notes_does_not_end_the_session() {
    let app = TestApp::spawn().await;
    let c = common::verified_user(&app, "ada@example.com").await;
    let res = c
        .post("/v1/interviews", json!({ "notes": "first round" }))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let path = format!("/v1/interviews/{}", res.body["id"].as_str().unwrap());

    let res = c
        .send(
            Method::PATCH,
            &path,
            Some(json!({ "notes": "asked about Kafka" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["notes"], "asked about Kafka");
    assert!(res.body["ended_at"].is_null(), "still running");

    let end = "2026-11-30T14:00:00Z";
    let res = c
        .send(Method::PATCH, &path, Some(json!({ "ended_at": end })))
        .await;
    assert_eq!(res.body["ended_at"], end);

    // A later edit keeps the end time.
    let res = c
        .send(Method::PATCH, &path, Some(json!({ "notes": "went well" })))
        .await;
    assert_eq!(res.body["ended_at"], end);
}
