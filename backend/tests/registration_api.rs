// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTTP-level tests for the sign-up safeguards (AF-006 Phase B): every error
//! code the register endpoint can answer with, plus the name check on the
//! profile endpoints and the public config.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};

use common::*;

fn body(email: &str) -> Value {
    json!({
        "name": "Test Student",
        "email": email,
        "password": "long-enough-password",
        "role": "student",
        "locale": "ar",
    })
}

fn with(mut v: Value, key: &str, val: Value) -> Value {
    v[key] = val;
    v
}

/// One registration attempt against the test database (the sign-up circuit
/// breaker reads it first, like production).
async fn db_register(pool: &sqlx::PgPool, cfg: maqraa::config::AppConfig, payload: Value) -> Reply {
    let app = app(state(pool.clone(), cfg));
    post(&app, "/api/auth/register", payload, "203.0.113.10").await
}

#[tokio::test]
async fn closed_registration_answers_503_registration_closed() {
    let mut cfg = config();
    cfg.registration_enabled = false;
    // The switch answers before the database is reached.
    let app = app(state(unreachable_pool(), cfg));
    let r = post(&app, "/api/auth/register", body("a@example.com"), "203.0.113.10").await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.json, json!({"error": "registration_closed"}));
}

#[tokio::test]
async fn circuit_breaker_fails_closed_when_the_count_cannot_be_read() {
    // The database is unreachable: sign-up is refused instead of skipping the breaker.
    let app = app(state(unreachable_pool(), config()));
    let r = post(&app, "/api/auth/register", body("z@example.com"), "203.0.113.11").await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.json, json!({"error": "registration_closed"}));
}

#[tokio::test]
async fn per_ip_limit_answers_429_after_the_limit() {
    let Some(pool) = test_pool().await else { return };
    let mut cfg = config();
    cfg.registration_max_per_ip_per_hour = 3;
    let app = app(state(pool, cfg));
    // Every attempt counts, also invalid ones (as in production).
    for _ in 0..3 {
        let r = post(&app, "/api/auth/register", json!({"name":"x","email":"","password":"","role":"student"}), "198.51.100.7").await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST);
    }
    let r = post(&app, "/api/auth/register", body("b@example.com"), "198.51.100.7").await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(r.json, json!({"error": "too_many_registrations"}));
    // Another address is not affected.
    let r = post(&app, "/api/auth/register", json!({"name":"x","email":"","password":"","role":"student"}), "198.51.100.8").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn honeypot_answers_201_ok_without_creating_a_user() {
    let Some(pool) = test_pool().await else { return };
    let email = unique_email("honeypot");
    let r = db_register(&pool, config(), with(body(&email), "website", json!("http://spam.example"))).await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(r.json, json!({"ok": true}));
    let created: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE email = $1")
        .bind(&email)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(created, 0, "the honeypot created a user");
    // Whitespace only does not trip it.
    let r = db_register(&pool, config(), with(with(body(&email), "website", json!("  ")), "name", json!("x"))).await;
    assert_eq!(r.json, json!({"error": "invalid_name"}));
}

#[tokio::test]
async fn bad_input_answers_400_bad_request() {
    let Some(pool) = test_pool().await else { return };
    for payload in [
        with(body("d@example.com"), "role", json!("admin")),
        with(body("d@example.com"), "role", json!("")),
        with(body("d@example.com"), "email", json!("   ")),
        with(body("d@example.com"), "password", json!("short")),
        with(body("d@example.com"), "gender", json!("other")),
        with(body("d@example.com"), "birth_year", json!(1800)),
    ] {
        let r = db_register(&pool, config(), payload.clone()).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{payload}");
        assert_eq!(r.json, json!({"error": "bad_request"}), "{payload}");
    }
}

#[tokio::test]
async fn bad_names_answer_400_invalid_name() {
    let Some(pool) = test_pool().await else { return };
    for name in [
        "x",
        "   ",
        "Visit www.spam",
        "http link",
        "name@example",
        "join t.me/x",
        "buy at example.com now",
        "😀😀😀",
        "bad\u{202E}name",
        &"a".repeat(61),
    ] {
        let r = db_register(&pool, config(), with(body("e@example.com"), "name", json!(name))).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{name}");
        assert_eq!(r.json, json!({"error": "invalid_name"}), "{name}");
    }
}

#[tokio::test]
async fn disposable_domains_answer_400_email_domain_not_allowed() {
    let Some(pool) = test_pool().await else { return };
    for email in ["x@mailinator.com", "X@YopMail.com", "x@sub.guerrillamail.com"] {
        let r = db_register(&pool, config(), body(email)).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{email}");
        assert_eq!(r.json, json!({"error": "email_domain_not_allowed"}), "{email}");
    }
}

#[tokio::test]
async fn checks_run_in_production_order() {
    let Some(pool) = test_pool().await else { return };
    // Name is checked before the e-mail domain, role before the name.
    let r = db_register(&pool, config(), with(body("x@mailinator.com"), "name", json!("x"))).await;
    assert_eq!(r.error(), "invalid_name");
    let r = db_register(&pool, config(), with(with(body("e@example.com"), "name", json!("x")), "role", json!("admin"))).await;
    assert_eq!(r.error(), "bad_request");
    // The honeypot answers before any field check.
    let r = db_register(&pool, config(), with(with(body("e@example.com"), "name", json!("x")), "website", json!("y"))).await;
    assert_eq!(r.status, StatusCode::CREATED);
}

#[tokio::test]
async fn turnstile_missing_or_rejected_token_answers_400_captcha_failed() {
    let Some(pool) = test_pool().await else { return };
    let mut cfg = config();
    cfg.turnstile_secret_key = Some("test-secret".into());
    let mut st = state(pool, cfg);
    st.turnstile_verify_url = json_server(json!({"success": false})).await;
    let app = app(st);

    let r = post(&app, "/api/auth/register", body("f@example.com"), "203.0.113.20").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json, json!({"error": "captcha_failed"}));

    let r = post(&app, "/api/auth/register", with(body("f@example.com"), "turnstile_token", json!("bad")), "203.0.113.20").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json, json!({"error": "captcha_failed"}));
}

#[tokio::test]
async fn turnstile_accepted_token_moves_on_to_field_checks() {
    let Some(pool) = test_pool().await else { return };
    let mut cfg = config();
    cfg.turnstile_secret_key = Some("test-secret".into());
    let mut st = state(pool, cfg);
    st.turnstile_verify_url = json_server(json!({"success": true})).await;
    let app = app(st);
    let payload = with(with(body("g@example.com"), "turnstile_token", json!("good")), "name", json!("x"));
    let r = post(&app, "/api/auth/register", payload, "203.0.113.21").await;
    assert_eq!(r.json, json!({"error": "invalid_name"}));
}

#[tokio::test]
async fn turnstile_unreachable_answers_503_captcha_unavailable() {
    let Some(pool) = test_pool().await else { return };
    let mut cfg = config();
    cfg.turnstile_secret_key = Some("test-secret".into());
    let mut st = state(pool, cfg);
    st.turnstile_verify_url = "http://127.0.0.1:9/siteverify".into();
    let app = app(st);
    let r = post(&app, "/api/auth/register", with(body("h@example.com"), "turnstile_token", json!("tok")), "203.0.113.22").await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.json, json!({"error": "captcha_unavailable"}));
}

#[tokio::test]
async fn public_config_lists_google_client_id() {
    let app = app(state(unreachable_pool(), config()));
    let r = call(&app, Method::GET, "/api/config", None, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.json.get("google_client_id").is_some(), "{}", r.text);
}

// ---- With a database --------------------------------------------------

#[tokio::test]
async fn register_duplicate_and_breaker_with_database() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state(pool.clone(), config()));

    let email = unique_email("reg");
    let r = post(&app, "/api/auth/register", with(body(&email), "name", json!("  Spaced Name  ")), "203.0.113.30").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(r.json["token"].is_string());
    assert_eq!(r.json["user"]["name"], "Spaced Name");

    // Same address in other case: 409 conflict.
    let r = post(&app, "/api/auth/register", body(&email.to_uppercase()), "203.0.113.30").await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.json, json!({"error": "conflict"}));

    // The breaker counts users created in the last 10 minutes; a ceiling of
    // 0 always trips it.
    let mut cfg = config();
    cfg.registration_global_max_per_10_min = 0;
    let closed = common::app(state(pool.clone(), cfg));
    let r = post(&closed, "/api/auth/register", body(&unique_email("brk")), "203.0.113.31").await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.json, json!({"error": "registration_closed"}));
}

async fn register_user(app: &axum::Router, role: &str) -> (String, String, String) {
    let email = unique_email(role);
    let r = post(app, "/api/auth/register", with(body(&email), "role", json!(role)), "203.0.113.40").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    (
        r.json["token"].as_str().unwrap().to_string(),
        r.json["user"]["id"].as_str().unwrap().to_string(),
        email,
    )
}

#[tokio::test]
async fn profile_updates_check_names_with_database() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state(pool.clone(), config()));
    let (token, _, email) = register_user(&app, "student").await;
    let auth = format!("Bearer {token}");

    for path in ["/api/auth/me", "/api/auth/profile"] {
        let payload = json!({"name": "see www.spam", "email": email});
        let r = call(&app, Method::PUT, path, Some(payload), &[("authorization", &auth)]).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(r.json, json!({"error": "invalid_name"}), "{path}");
    }
    let payload = json!({"name": "  Good Name ", "email": email});
    let r = call(&app, Method::PUT, "/api/auth/me", Some(payload), &[("authorization", &auth)]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name"], "Good Name");
}

#[tokio::test]
async fn admin_user_update_checks_names_first_with_database() {
    let Some(pool) = test_pool().await else { return };
    let cfg = config();
    let secret = cfg.jwt_secret.clone();
    let app = app(state(pool.clone(), cfg));
    let (_, student_id, _) = register_user(&app, "student").await;

    let admin_id = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, name, email, password_hash, role) VALUES ($1, 'Admin', $2, 'x', 'admin')")
        .bind(admin_id)
        .bind(unique_email("admin"))
        .execute(&pool)
        .await
        .unwrap();
    let admin = format!("Bearer {}", maqraa::auth::jwt::create_token(admin_id, "admin", &secret).unwrap());
    let path = format!("/api/users/{student_id}");

    // Bad name with a bad role: the name is reported.
    let r = call(&app, Method::PUT, &path, Some(json!({"name": "x", "role": "nope"})), &[("authorization", &admin)]).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json, json!({"error": "invalid_name"}));

    let r = call(&app, Method::PUT, &path, Some(json!({"name": " Renamed "})), &[("authorization", &admin)]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name"], "Renamed");
}
