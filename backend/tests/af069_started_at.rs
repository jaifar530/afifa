// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-069: the session answers carry `started_at`, the moment a حلقة really
//! began, so a screen does not count its minutes from the planned time.
//!
//! Needs `TEST_DATABASE_URL`; without it the database part is skipped.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

use common::*;

#[tokio::test]
async fn t_session_answers_say_when_it_really_started() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let cfg = default_config();
    let app = app(state_with_google(pool.clone(), cfg.clone()));
    let teacher = insert_password_user(&pool, "teacher", "long-enough-password")
        .await
        .0;
    let token = maqraa::auth::jwt::create_token(teacher, "teacher", &cfg.jwt_secret).unwrap();
    let bearer = format!("Bearer {token}");
    let headers = [
        ("authorization", bearer.as_str()),
        ("x-real-ip", "10.69.0.1"),
    ];

    let room: Uuid = sqlx::query_scalar(
        "INSERT INTO rooms (id, name, teacher_id, max_students, is_active) \
         VALUES (gen_random_uuid(), 'af069', $1, 20, true) RETURNING id",
    )
    .bind(teacher)
    .fetch_one(&pool)
    .await
    .unwrap();
    // Planned 20 minutes ago, not started yet.
    let session: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, $2, 60, 'scheduled') RETURNING id",
    )
    .bind(room)
    .bind(Utc::now() - Duration::minutes(20))
    .fetch_one(&pool)
    .await
    .unwrap();

    let detail = format!("/api/sessions/{session}");
    let r = call(&app, Method::GET, &detail, None, &headers).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        r.json.as_object().unwrap().contains_key("started_at"),
        "{}",
        r.text
    );
    assert_eq!(r.json["started_at"], Value::Null, "not started yet");

    let r = call(
        &app,
        Method::PUT,
        &detail,
        Some(json!({ "status": "in_progress" })),
        &headers,
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    let just_now = |v: &Value| {
        let at: DateTime<Utc> = v
            .as_str()
            .unwrap_or_else(|| panic!("no started_at: {v}"))
            .parse()
            .unwrap();
        (Utc::now() - at).num_seconds().abs() < 60
    };
    let r = call(&app, Method::GET, &detail, None, &headers).await;
    assert!(
        just_now(&r.json["started_at"]),
        "the session page: {}",
        r.text
    );

    let r = call(
        &app,
        Method::GET,
        "/api/sessions?status=in_progress&limit=100",
        None,
        &headers,
    )
    .await;
    let row = r.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == json!(session))
        .unwrap_or_else(|| panic!("not in the live list: {}", r.text))
        .clone();
    assert!(
        just_now(&row["started_at"]),
        "the live list (banner, home): {row}"
    );
}
