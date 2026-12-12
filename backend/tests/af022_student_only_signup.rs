// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-022: sign-up creates students only. There is no switch to reopen
//! teacher sign-up; the system admin makes someone a teacher. Needs
//! `TEST_DATABASE_URL`; without it the database part is skipped.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::json;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

/// Even with password sign-up on and every role allowed to use a password
/// (the most open settings the backend has), sign-up refuses `teacher`,
/// through Google and through the password form, and creates no account.
#[tokio::test]
async fn sign_up_never_creates_a_teacher() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state_with_google(pool.clone(), config()));

    let email = unique_email("af022-google");
    let cred = format!("sub-{}|{email}|Would Be", Uuid::new_v4().simple());
    let r = post(&app, "/api/auth/google", json!({"credential": cred, "role": "teacher"}), "10.22.0.1").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(r.error(), "teacher_signup_closed");

    let pw_email = unique_email("af022-pw");
    let r = post(
        &app,
        "/api/auth/register",
        json!({"name": "Would Be", "email": pw_email, "password": PW, "role": "teacher"}),
        "10.22.0.2",
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(r.error(), "teacher_signup_closed");

    // Admin and unknown roles stay refused as before.
    let r = post(&app, "/api/auth/google", json!({"credential": cred, "role": "admin"}), "10.22.0.1").await;
    assert_eq!(r.error(), "invalid_role", "{}", r.text);
    let r = post(&app, "/api/auth/google", json!({"credential": cred, "role": "supervisor"}), "10.22.0.1").await;
    assert_eq!(r.error(), "invalid_role", "{}", r.text);

    let made: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE email IN ($1, $2)")
        .bind(&email)
        .bind(&pw_email)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(made, 0);

    // The same person signs up as a student.
    let r = post(&app, "/api/auth/google", json!({"credential": cred, "role": "student"}), "10.22.0.1").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["role"], json!("student"));
}

/// The public config no longer offers a teacher sign-up flag: the website has
/// nothing to switch on.
#[tokio::test]
async fn public_config_has_no_teacher_signup_switch() {
    let app = app(state(unreachable_pool(), config()));
    let r = call(&app, Method::GET, "/api/config", None, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.json.get("teacher_signup").is_none(), "{}", r.text);
}
