// SPDX-License-Identifier: AGPL-3.0-or-later
//! E-mail safeguards (AF-006 Phase B), against a real database
//! (`TEST_DATABASE_URL`): the welcome e-mail to an unverified address carries
//! no name, a verified recipient is greeted by name, and the hourly cap on
//! welcome e-mails holds.

mod common;

use axum::http::StatusCode;
use serde_json::json;
use uuid::Uuid;

use common::*;
use maqraa::notifications::{enqueue, TemplateVars};

#[tokio::test]
async fn welcome_mail_safeguards_with_database() {
    let Some(pool) = test_pool().await else { return };
    let mut cfg = config();
    cfg.notifications_enabled = true;
    let app = app(state(pool.clone(), cfg.clone()));

    // Start below the cap: forget earlier welcome rows of this test database.
    sqlx::query("DELETE FROM notifications WHERE template_key = 'welcome_verify'")
        .execute(&pool)
        .await
        .unwrap();

    // 1. Sign-up with a name that would be spam in someone else's inbox.
    let email = unique_email("unverified");
    let body = json!({"name": "Prize Winner Claim", "email": email, "password": "long-enough-password",
                      "role": "student", "locale": "en"});
    let r = post(&app, "/api/auth/register", body, "203.0.113.50").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let (subject, html, text): (String, String, String) = sqlx::query_as(
        "SELECT subject, body_html, body_text FROM notifications WHERE recipient_email = $1 AND template_key = 'welcome_verify'",
    )
    .bind(&email)
    .fetch_one(&pool)
    .await
    .expect("welcome e-mail queued");
    for part in [&subject, &html, &text] {
        assert!(!part.contains("Prize Winner"), "name shown to an unverified address: {part}");
        assert!(!part.contains("{{"), "unfilled placeholder");
    }

    // 2. A verified recipient is greeted by name.
    let user_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(&email)
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET email_verified_at = NOW() WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();
    enqueue(&pool, &cfg, "profile_completion_reminder", "en", &email, Some(user_id),
            TemplateVars::new().with("name", "Prize Winner Claim").with("app_url", "http://localhost"))
        .await
        .unwrap();
    let html: String = sqlx::query_scalar(
        "SELECT body_html FROM notifications WHERE recipient_email = $1 AND template_key = 'profile_completion_reminder'",
    )
    .bind(&email)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(html.contains("Prize Winner Claim"), "verified recipient should see their name");

    // 3. At 100 welcome e-mails in the last hour, sign-ups still succeed but
    //    no further welcome e-mail is queued.
    sqlx::query(
        "INSERT INTO notifications (template_key, locale, recipient_email, subject, body_html, body_text) \
         SELECT 'welcome_verify', 'en', 'cap-' || g || '@example.com', 's', 'h', 't' FROM generate_series(1, 100) g",
    )
    .execute(&pool)
    .await
    .unwrap();
    let capped = unique_email("capped");
    let body = json!({"name": "Capped User", "email": capped, "password": "long-enough-password", "role": "student"});
    let r = post(&app, "/api/auth/register", body, "203.0.113.51").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let queued: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE recipient_email = $1")
        .bind(&capped)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(queued, 0, "welcome e-mail queued above the hourly cap");

    sqlx::query("DELETE FROM notifications WHERE template_key = 'welcome_verify'")
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn unsubscribe_links_carry_a_versioned_token() {
    let Some(pool) = test_pool().await else { return };
    let cfg = config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (id, _) = insert_password_user(&pool, "student", "long-enough-password").await;

    let token = maqraa::notifications::preferences::sign_token(&cfg.jwt_secret, id);
    assert!(token.starts_with("v1."), "{token}");
    let url = maqraa::notifications::preferences::settings_url("https://afifa.test", &cfg.jwt_secret, id);
    assert!(url.ends_with(&format!("?token={token}")), "{url}");
    let r = call(&app, axum::http::Method::GET, &format!("/api/notification-preferences/token?token={token}"), None, &[]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["calendar_invites"], true);

    // The same signature without the version prefix (the old link format) is refused.
    let unversioned = token.trim_start_matches("v1.");
    let r = call(&app, axum::http::Method::GET, &format!("/api/notification-preferences/token?token={unversioned}"), None, &[]).await;
    assert!(r.status.is_client_error(), "{} {}", r.status, r.text);
}
