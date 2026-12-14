// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTTP-level tests for AF-012 (AF-009 Phase 1): Google sign-in for students
//! and teachers, password sign-in for staff only. Cases that need PostgreSQL
//! run when `TEST_DATABASE_URL` is set. Google's token check is replaced by
//! `FakeGoogle` (credential `sub|email|name`).

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

fn login_body(email: &str, password: &str) -> Value {
    json!({"email": email, "password": password})
}

fn google(sub: &str, email: &str, role: Option<&str>) -> Value {
    let mut v = json!({"credential": format!("{sub}|{email}|Google User")});
    if let Some(r) = role {
        v["role"] = json!(r);
    }
    v
}

fn new_sub() -> String {
    format!("sub-{}", Uuid::new_v4().simple())
}

// ---- Without a database ----------------------------------------------------

#[tokio::test]
async fn password_register_refused_by_default() {
    let app = app(state(unreachable_pool(), default_config()));
    let body = json!({"name": "New User", "email": "n@example.com", "password": PW, "role": "student"});
    let r = post(&app, "/api/auth/register", body.clone(), "203.0.113.60").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.json, json!({"error": "registration_password_disabled"}));

    // The switch answers first, before the sign-up controls.
    let mut cfg = default_config();
    cfg.registration_enabled = false;
    let app = common::app(state(unreachable_pool(), cfg));
    let r = post(&app, "/api/auth/register", body, "203.0.113.60").await;
    assert_eq!(r.json, json!({"error": "registration_password_disabled"}));
}

#[tokio::test]
async fn password_register_refuses_roles_without_password_sign_in() {
    // Password sign-up switched on, but students and teachers sign in with Google.
    let mut cfg = default_config();
    cfg.password_registration_enabled = true;
    let app = app(state(unreachable_pool(), cfg.clone()));
    for role in ["student", "teacher"] {
        let body = json!({"name": "New User", "email": "n@example.com", "password": PW, "role": role});
        let r = post(&app, "/api/auth/register", body, "203.0.113.61").await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role}");
        assert_eq!(r.json, json!({"error": "registration_password_disabled"}), "{role}");
    }

    let Some(pool) = test_pool().await else { return };
    // Something that is no role still gets the field check, as in production.
    let app = common::app(state(pool.clone(), cfg.clone()));
    let body = json!({"name": "New User", "email": unique_email("r"), "password": PW, "role": ""});
    let r = post(&app, "/api/auth/register", body, "203.0.113.62").await;
    assert_eq!(r.json, json!({"error": "bad_request"}));

    // Teachers allowed to use passwords still cannot sign up as teachers
    // (AF-022: sign-up creates students only); students still not with a password.
    cfg.password_login_roles = vec!["admin".into(), "teacher".into()];
    let app = common::app(state(pool, cfg));
    let body = json!({"name": "New Teacher", "email": unique_email("t"), "password": PW, "role": "teacher"});
    let r = post(&app, "/api/auth/register", body, "203.0.113.63").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(r.json, json!({"error": "teacher_signup_closed"}));
    let body = json!({"name": "New Student", "email": unique_email("s"), "password": PW, "role": "student"});
    let r = post(&app, "/api/auth/register", body, "203.0.113.63").await;
    assert_eq!(r.json, json!({"error": "registration_password_disabled"}));
}

#[tokio::test]
async fn public_config_reports_password_modes() {
    let app = app(state(unreachable_pool(), default_config()));
    let r = call(&app, Method::GET, "/api/config", None, &[]).await;
    assert_eq!(
        r.json,
        json!({"google_client_id": null, "google_calendar_enabled": false, "google_meet_enabled": false, "password_login": "staff_only", "password_registration": false, "male_registration_open": false, "recording_enabled": false, "meet_delivery_enabled": true})
    );

    let app = common::app(state(unreachable_pool(), config()));
    let r = call(&app, Method::GET, "/api/config", None, &[]).await;
    assert_eq!(r.json["password_login"], "all");
    assert_eq!(r.json["password_registration"], true);

    let mut cfg = default_config();
    cfg.password_login_roles = vec!["admin".into(), "teacher".into()];
    let app = common::app(state(unreachable_pool(), cfg));
    let r = call(&app, Method::GET, "/api/config", None, &[]).await;
    assert_eq!(r.json["password_login"], "staff_only");
}

// ---- Password sign-in ----------------------------------------------------------

#[tokio::test]
async fn admin_password_login_ok_teacher_and_student_get_the_generic_401() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state(pool.clone(), default_config()));
    let (_, admin) = insert_password_user(&pool, "admin", PW).await;
    let (_, teacher) = insert_password_user(&pool, "teacher", PW).await;
    let (_, student) = insert_password_user(&pool, "student", PW).await;

    let r = post(&app, "/api/auth/login", login_body(&admin, PW), "203.0.113.70").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["role"], "admin");

    // The same answer as an unknown e-mail, whether the password is right or not.
    let unknown = post(&app, "/api/auth/login", login_body(&unique_email("nobody"), PW), "203.0.113.70").await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);
    for email in [&teacher, &student] {
        for pw in [PW, "wrong-password"] {
            let r = post(&app, "/api/auth/login", login_body(email, pw), "203.0.113.70").await;
            assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{email}");
            assert_eq!(r.text, unknown.text, "{email}");
        }
    }

    // With every role allowed (local development), teachers sign in again.
    let app = common::app(state(pool.clone(), config()));
    let r = post(&app, "/api/auth/login", login_body(&teacher, PW), "203.0.113.70").await;
    assert_eq!(r.status, StatusCode::OK);
}

#[tokio::test]
async fn google_only_and_non_staff_accounts_count_as_failures() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state(pool.clone(), default_config()));
    let (_, teacher) = insert_password_user(&pool, "teacher", PW).await;
    // An account without a password (made by Google sign-in).
    let google_only = unique_email("g-only");
    sqlx::query("INSERT INTO users (id, name, email, role, google_sub) VALUES ($1, 'G', $2, 'student', $3)")
        .bind(Uuid::new_v4())
        .bind(&google_only)
        .bind(new_sub())
        .execute(&pool)
        .await
        .unwrap();

    for email in [&teacher, &google_only] {
        let ip = if email == &teacher { "198.18.9.1" } else { "198.18.9.2" };
        for i in 0..10 {
            let r = post(&app, "/api/auth/login", login_body(email, PW), ip).await;
            assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{email} attempt {i}");
            assert_eq!(r.json, json!({"error": "unauthorized"}));
        }
        // Counted like wrong passwords: this client is now blocked for that e-mail.
        let r = post(&app, "/api/auth/login", login_body(email, PW), ip).await;
        assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{email}");
    }

    // In parity mode (every role may use a password) an account without a
    // password still gets the generic 401.
    let app = common::app(state(pool.clone(), config()));
    let r = post(&app, "/api/auth/login", login_body(&google_only, PW), "198.18.9.3").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.json, json!({"error": "unauthorized"}));
}

#[tokio::test]
async fn failures_from_many_addresses_do_not_lock_the_admin_out() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state(pool.clone(), default_config()));
    let (_, admin) = insert_password_user(&pool, "admin", PW).await;

    for i in 0..10 {
        let r = post(&app, "/api/auth/login", login_body(&admin, "wrong-password"), &format!("198.18.1.{i}")).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "attempt {i}");
    }
    // The right password from an 11th address works.
    let r = post(&app, "/api/auth/login", login_body(&admin, PW), "198.18.1.200").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

#[tokio::test]
async fn failed_logins_are_limited_per_address_and_e_mail_and_per_address() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state(pool.clone(), default_config()));
    let (_, admin) = insert_password_user(&pool, "admin", PW).await;

    // Per (address, e-mail): 10 failures block that pair, even with the right password.
    for i in 0..10 {
        let r = post(&app, "/api/auth/login", login_body(&admin, "wrong-password"), "198.18.4.1").await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "attempt {i}");
    }
    let r = post(&app, "/api/auth/login", login_body(&admin, PW), "198.18.4.1").await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(r.json, json!({"error": "too_many_attempts"}));
    // Same address, another e-mail: not blocked (9 more failures would be allowed).
    let r = post(&app, "/api/auth/login", login_body(&unique_email("other"), PW), "198.18.4.1").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    // Another address for the same e-mail: not blocked.
    let r = post(&app, "/api/auth/login", login_body(&admin, PW), "198.18.4.2").await;
    assert_eq!(r.status, StatusCode::OK);

    // Per address: 30 failures (any e-mails) block that address only.
    let (_, other_admin) = insert_password_user(&pool, "admin", PW).await;
    for i in 0..30 {
        let r = post(&app, "/api/auth/login", login_body(&format!("nobody{i}@example.com"), PW), "198.18.2.1").await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    }
    let r = post(&app, "/api/auth/login", login_body(&other_admin, PW), "198.18.2.1").await;
    assert_eq!(r.json, json!({"error": "too_many_attempts"}));
    let r = post(&app, "/api/auth/login", login_body(&other_admin, PW), "198.18.2.2").await;
    assert_eq!(r.status, StatusCode::OK);

    // IPv6: the whole /64 shares one count.
    for i in 0..30 {
        let r = post(&app, "/api/auth/login", login_body(&format!("v6-{i}@example.com"), PW), &format!("2001:db8:5:6::{:x}", i + 1)).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    }
    let r = post(&app, "/api/auth/login", login_body(&other_admin, PW), "2001:db8:5:6:abcd::1").await;
    assert_eq!(r.json, json!({"error": "too_many_attempts"}));
    let r = post(&app, "/api/auth/login", login_body(&other_admin, PW), "2001:db8:5:7::1").await;
    assert_eq!(r.status, StatusCode::OK);
}

#[tokio::test]
async fn forgot_password_sends_nothing_to_google_roles() {
    let Some(pool) = test_pool().await else { return };
    let mut cfg = default_config();
    cfg.notifications_enabled = true;
    let app = app(state(pool.clone(), cfg));
    let (student_id, student) = insert_password_user(&pool, "student", PW).await;
    let (admin_id, admin) = insert_password_user(&pool, "admin", PW).await;

    let r_student = post(&app, "/api/auth/password/forgot", json!({"email": student}), "203.0.113.80").await;
    let r_admin = post(&app, "/api/auth/password/forgot", json!({"email": admin}), "203.0.113.80").await;
    // Same answer for both, so the reply does not tell who has an account.
    assert_eq!(r_student.status, StatusCode::OK);
    assert_eq!(r_student.json, r_admin.json);

    let count = |sql: &'static str, id: Uuid| {
        let pool = pool.clone();
        async move { sqlx::query_scalar::<_, i64>(sql).bind(id).fetch_one(&pool).await.unwrap() }
    };
    let mails = "SELECT COUNT(*) FROM notifications WHERE recipient_user_id = $1 AND template_key = 'password_reset'";
    let tokens = "SELECT COUNT(*) FROM password_reset_tokens WHERE user_id = $1";
    assert_eq!(count(mails, student_id).await, 0, "reset e-mail queued for a student");
    assert_eq!(count(tokens, student_id).await, 0, "reset token made for a student");
    assert_eq!(count(mails, admin_id).await, 1);
    assert_eq!(count(tokens, admin_id).await, 1);
}

#[tokio::test]
async fn reset_and_change_password_refused_for_google_roles() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let secret = cfg.jwt_secret.clone();
    let app = app(state(pool.clone(), cfg));
    let (student_id, _) = insert_password_user(&pool, "student", PW).await;
    let (admin_id, _) = insert_password_user(&pool, "admin", PW).await;

    // A reset link sent before the switch does not give a student a password.
    let token = maqraa::auth::create_reset_token(&pool, student_id).await.unwrap();
    let r = post(&app, "/api/auth/password/reset", json!({"token": token, "new_password": "another-password"}), "203.0.113.81").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.json["code"], "use_google_login");
    let token = maqraa::auth::create_reset_token(&pool, admin_id).await.unwrap();
    let r = post(&app, "/api/auth/password/reset", json!({"token": token, "new_password": "another-password"}), "203.0.113.81").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    let bearer = |id: Uuid, role: &str| format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &secret).unwrap());
    let body = json!({"current_password": PW, "new_password": "brand-new-password"});
    let r = call(&app, Method::PUT, "/api/auth/password", Some(body.clone()), &[("authorization", &bearer(student_id, "student"))]).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.json["code"], "use_google_login");
    let body = json!({"current_password": "another-password", "new_password": "brand-new-password"});
    let r = call(&app, Method::PUT, "/api/auth/password", Some(body), &[("authorization", &bearer(admin_id, "admin"))]).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
}

#[tokio::test]
async fn admins_come_only_from_the_command_line() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let secret = cfg.jwt_secret.clone();
    let app = app(state(pool.clone(), cfg));
    let (admin_id, _) = insert_password_user(&pool, "admin", PW).await;
    let (teacher_id, _) = insert_password_user(&pool, "teacher", PW).await;
    let admin = format!("Bearer {}", maqraa::auth::jwt::create_token(admin_id, "admin", &secret).unwrap());

    let body = json!({"name": "Second Admin", "email": unique_email("admin2"), "password": PW, "role": "admin"});
    let r = call(&app, Method::POST, "/api/users", Some(body), &[("authorization", &admin)]).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    let r = call(&app, Method::PUT, &format!("/api/users/{teacher_id}"), Some(json!({"role": "admin"})), &[("authorization", &admin)]).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    // AF-031 (B6): an admin account is locked on the user endpoints, also
    // for the admin herself (her own profile goes through /api/auth/me).
    let r = call(&app, Method::PUT, &format!("/api/users/{admin_id}"), Some(json!({"name": "Admin Renamed", "role": "admin"})), &[("authorization", &admin)]).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(r.json, json!({"error": "account_locked"}));

    // Teachers and students can still be created by an admin.
    let body = json!({"name": "New Teacher", "email": unique_email("t"), "password": PW, "role": "teacher"});
    let r = call(&app, Method::POST, "/api/users", Some(body), &[("authorization", &admin)]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

// ---- Google sign-in ----------------------------------------------------------------

#[tokio::test]
async fn google_never_links_an_admin_and_signs_her_in_by_subject_only() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state_with_google(pool.clone(), default_config()));
    let (admin_id, admin) = insert_password_user(&pool, "admin", PW).await;

    let r = post(&app, "/api/auth/google", google(&new_sub(), &admin, None), "203.0.113.90").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.json, json!({"error": "admin_password_only"}));
    let linked: Option<String> = sqlx::query_scalar("SELECT google_sub FROM users WHERE id = $1")
        .bind(admin_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(linked.is_none(), "admin got linked to a Google account");

    // The refused attempt changed nothing: the password still works.
    let r = post(&app, "/api/auth/login", login_body(&admin, PW), "203.0.113.90").await;
    assert_eq!(r.status, StatusCode::OK);

    // AF-031 (B7, plan 3.5): an admin linked to Google (by `promote-admin`)
    // signs in by her Google subject; her address with another subject is
    // still refused and links nothing.
    let sub = new_sub();
    sqlx::query("UPDATE users SET google_sub = $1 WHERE id = $2").bind(&sub).bind(admin_id).execute(&pool).await.unwrap();
    let r = post(&app, "/api/auth/google", google(&sub, &admin, None), "203.0.113.90").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["id"], json!(admin_id.to_string()));
    assert_eq!(r.json["user"]["role"], json!("admin"));
    let r = post(&app, "/api/auth/google", google(&new_sub(), &admin, None), "203.0.113.90").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.json, json!({"error": "admin_password_only"}));
    let linked: Option<String> = sqlx::query_scalar("SELECT google_sub FROM users WHERE id = $1")
        .bind(admin_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(linked.as_deref(), Some(sub.as_str()), "the other subject was not linked");

    // Her Google sign-in ended a leftover password, as for every account.
    let r = post(&app, "/api/auth/login", login_body(&admin, PW), "203.0.113.90").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn linking_a_password_account_clears_its_password() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state_with_google(pool.clone(), config()));
    let (teacher_id, teacher) = insert_password_user(&pool, "teacher", PW).await;

    let sub = new_sub();
    let r = post(&app, "/api/auth/google", google(&sub, &teacher, None), "203.0.113.91").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["id"], teacher_id.to_string());
    let (linked, hash): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT google_sub, password_hash FROM users WHERE id = $1")
            .bind(teacher_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(linked.as_deref(), Some(sub.as_str()));
    assert!(hash.is_none(), "password kept after linking");

    // Even where teachers may use passwords, the old one no longer works.
    let r = post(&app, "/api/auth/login", login_body(&teacher, PW), "203.0.113.91").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.json, json!({"error": "unauthorized"}));
}

#[tokio::test]
async fn google_sign_up_follows_the_registration_controls() {
    let Some(pool) = test_pool().await else { return };

    // Open: no role → role_required (not counted), bad roles refused, then created.
    let mut cfg = default_config();
    cfg.registration_max_per_ip_per_hour = 2;
    let app = app(state_with_google(pool.clone(), cfg));
    let ip = "198.18.3.1";
    let email = unique_email("g-new");
    let r = post(&app, "/api/auth/google", google(&new_sub(), &email, None), ip).await;
    assert_eq!(r.json, json!({"error": "role_required"}));
    let r = post(&app, "/api/auth/google", google(&new_sub(), &email, Some("admin")), ip).await;
    assert_eq!(r.json, json!({"error": "invalid_role"}));
    let sub = new_sub();
    let r = post(&app, "/api/auth/google", google(&sub, &email, Some("student")), ip).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["is_new"], true);
    assert_eq!(r.json["user"]["role"], "student");

    // Disposable domains are refused like on password sign-up.
    let r = post(&app, "/api/auth/google", google(&new_sub(), "x@mailinator.com", Some("student")), ip).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json, json!({"error": "email_domain_not_allowed"}));

    // Per address: 2 new accounts per hour here.
    let r = post(&app, "/api/auth/google", google(&new_sub(), &unique_email("g2"), Some("student")), ip).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = post(&app, "/api/auth/google", google(&new_sub(), &unique_email("g3"), Some("student")), ip).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(r.json, json!({"error": "too_many_registrations"}));
    // Signing in to an existing account is not a sign-up and is not limited.
    let r = post(&app, "/api/auth/google", google(&sub, &email, None), ip).await;
    assert_eq!(r.status, StatusCode::OK);

    // Closed: new accounts refused, existing ones (linked or by e-mail) sign in.
    let mut closed = default_config();
    closed.registration_enabled = false;
    let app = common::app(state_with_google(pool.clone(), closed));
    let r = post(&app, "/api/auth/google", google(&new_sub(), &unique_email("g4"), Some("student")), "198.18.3.2").await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.json, json!({"error": "registration_closed"}));
    let r = post(&app, "/api/auth/google", google(&new_sub(), &unique_email("g5"), None), "198.18.3.2").await;
    assert_eq!(r.json, json!({"error": "registration_closed"}), "closed is reported before asking for a role");
    let r = post(&app, "/api/auth/google", google(&sub, &email, None), "198.18.3.2").await;
    assert_eq!(r.status, StatusCode::OK, "linked user blocked while sign-up is closed");
    let (_, student) = insert_password_user(&pool, "student", PW).await;
    let r = post(&app, "/api/auth/google", google(&new_sub(), &student, None), "198.18.3.2").await;
    assert_eq!(r.status, StatusCode::OK, "user found by e-mail blocked while sign-up is closed");

    // Global circuit breaker (0 always trips): new accounts refused, existing fine.
    let mut breaker = default_config();
    breaker.registration_global_max_per_10_min = 0;
    let app = common::app(state_with_google(pool.clone(), breaker));
    let r = post(&app, "/api/auth/google", google(&new_sub(), &unique_email("g6"), Some("student")), "198.18.3.3").await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.json, json!({"error": "registration_closed"}));
    let r = post(&app, "/api/auth/google", google(&sub, &email, None), "198.18.3.3").await;
    assert_eq!(r.status, StatusCode::OK);
}

#[tokio::test]
async fn google_rejects_bad_tokens() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state_with_google(pool, default_config()));
    let r = post(&app, "/api/auth/google", json!({"credential": "not-a-token"}), "203.0.113.92").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.json, json!({"error": "invalid_google_token"}));
}

// ---- E-mail changes and Google links (review finding 1) ----------------------

async fn google_user(pool: &sqlx::PgPool, role: &str, sub: &str, email: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, name, email, role, google_sub, email_verified_at) \
         VALUES ($1, 'G User', $2, $3::user_role, $4, NOW())",
    )
    .bind(id)
    .bind(email)
    .bind(role)
    .bind(sub)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn link_state(pool: &sqlx::PgPool, id: Uuid) -> (String, Option<String>, bool) {
    sqlx::query_as("SELECT email, google_sub, email_verified_at IS NOT NULL FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_e_mail_cannot_be_pre_claimed_for_someone_elses_google_sign_in() {
    let Some(pool) = test_pool().await else { return };
    let app = app(state_with_google(pool.clone(), default_config()));
    let victim = unique_email("victim");

    // The attacker signs up with Google, then tries to put the victim's address on the account.
    let attacker_sub = new_sub();
    let r = post(&app, "/api/auth/google", google(&attacker_sub, &unique_email("attacker"), Some("student")), "203.0.113.93").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let attacker_id: Uuid = r.json["user"]["id"].as_str().unwrap().parse().unwrap();
    let bearer = format!("Bearer {}", r.json["token"].as_str().unwrap());
    let r = call(&app, Method::PUT, "/api/auth/me", Some(json!({"name": "Attacker", "email": victim})), &[("authorization", &bearer)]).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json, json!({"error": "email_managed_by_google"}));
    assert_ne!(link_state(&pool, attacker_id).await.0, victim);

    // An account that already carries the victim's address under another Google
    // subject (left from before this rule) is not taken over by the victim's sign-in.
    let squatter = google_user(&pool, "student", &new_sub(), &victim).await;
    let before = link_state(&pool, squatter).await;
    let r = post(&app, "/api/auth/google", google(&new_sub(), &victim, Some("student")), "203.0.113.93").await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.json, json!({"error": "account_linked_elsewhere"}));
    assert_eq!(link_state(&pool, squatter).await, before, "the account was changed");

    // The attacker's own name change (same e-mail) still works.
    let own = link_state(&pool, attacker_id).await.0;
    let r = call(&app, Method::PUT, "/api/auth/me", Some(json!({"name": "Renamed", "email": own.to_uppercase()})), &[("authorization", &bearer)]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["email_verified"], true, "same address stays verified");
}

#[tokio::test]
async fn changing_ones_own_e_mail_clears_its_verification() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let secret = cfg.jwt_secret.clone();
    let app = app(state(pool.clone(), cfg));
    let bearer = |id: Uuid, role: &str| format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &secret).unwrap());

    // A password account (made by an admin, not linked to Google).
    let (student_id, _) = insert_password_user(&pool, "student", PW).await;
    sqlx::query("UPDATE users SET email_verified_at = NOW() WHERE id = $1").bind(student_id).execute(&pool).await.unwrap();
    let pending = maqraa::auth::create_verification_token(&pool, student_id).await.unwrap();
    let new_email = unique_email("moved");
    let r = call(&app, Method::PUT, "/api/auth/me", Some(json!({"name": "Pw User", "email": new_email})), &[("authorization", &bearer(student_id, "student"))]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["email"], new_email);
    assert_eq!(r.json["email_verified"], false);
    // A link sent to the old address no longer verifies the new one.
    assert_eq!(maqraa::auth::consume_verification_token(&pool, &pending).await.unwrap(), None);

    // A password admin (no Google link) changes her own address.
    let (admin_id, _) = insert_password_user(&pool, "admin", PW).await;
    sqlx::query("UPDATE users SET email_verified_at = NOW() WHERE id = $1")
        .bind(admin_id)
        .execute(&pool)
        .await
        .unwrap();
    let r = call(&app, Method::PUT, "/api/auth/me", Some(json!({"name": "Pw User", "email": unique_email("admin-moved")})), &[("authorization", &bearer(admin_id, "admin"))]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["email_verified"], false);

    // AF-031 (plan 3.3): with a Google subject set, an admin's address is
    // Google's too, as for every other role.
    sqlx::query("UPDATE users SET email_verified_at = NOW(), google_sub = $2 WHERE id = $1")
        .bind(admin_id)
        .bind(new_sub())
        .execute(&pool)
        .await
        .unwrap();
    let r = call(&app, Method::PUT, "/api/auth/me", Some(json!({"name": "Pw User", "email": unique_email("admin-moved2")})), &[("authorization", &bearer(admin_id, "admin"))]).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.json, json!({"error": "email_managed_by_google"}));

    // A Google-linked teacher cannot, in any password mode.
    let teacher = google_user(&pool, "teacher", &new_sub(), &unique_email("gt")).await;
    let app = common::app(state(pool.clone(), config()));
    let r = call(&app, Method::PUT, "/api/auth/me", Some(json!({"name": "G User", "email": unique_email("gt2")})), &[("authorization", &bearer(teacher, "teacher"))]).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json, json!({"error": "email_managed_by_google"}));
    assert!(link_state(&pool, teacher).await.2, "still verified");
}

#[tokio::test]
async fn admin_e_mail_edit_clears_verification_and_the_google_link() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let secret = cfg.jwt_secret.clone();
    let app = app(state_with_google(pool.clone(), cfg));
    let (admin_id, _) = insert_password_user(&pool, "admin", PW).await;
    let admin = format!("Bearer {}", maqraa::auth::jwt::create_token(admin_id, "admin", &secret).unwrap());

    let old_sub = new_sub();
    let old_email = unique_email("old");
    let student = google_user(&pool, "student", &old_sub, &old_email).await;

    // A name-only edit keeps both.
    let r = call(&app, Method::PUT, &format!("/api/users/{student}"), Some(json!({"name": "Renamed Student"})), &[("authorization", &admin)]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(link_state(&pool, student).await, (old_email.clone(), Some(old_sub.clone()), true));

    let new_email = unique_email("new");
    let r = call(&app, Method::PUT, &format!("/api/users/{student}"), Some(json!({"email": new_email})), &[("authorization", &admin)]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(link_state(&pool, student).await, (new_email.clone(), None, false));

    // The old Google account no longer reaches it; the new address links on sign-in.
    let r = post(&app, "/api/auth/google", google(&old_sub, &old_email, None), "203.0.113.94").await;
    assert_eq!(r.json, json!({"error": "role_required"}), "old identity must not sign in to the account");
    let new_sub_value = new_sub();
    let r = post(&app, "/api/auth/google", google(&new_sub_value, &new_email, None), "203.0.113.94").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["id"], student.to_string());
    assert_eq!(link_state(&pool, student).await, (new_email, Some(new_sub_value), true));
}

#[tokio::test]
async fn google_sign_up_breaker_counts_on_the_sign_in_transaction() {
    let Some(pool) = test_pool().await else { return };
    // One connection only: the sign-in transaction holds it. A breaker that
    // asked the pool for a second connection would wait out the timeout and
    // then (before the fix) let the sign-up through.
    let url = std::env::var("TEST_DATABASE_URL").unwrap();
    let single = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(2))
        .connect(&url)
        .await
        .unwrap();
    drop(pool);

    let mut tripped = default_config();
    tripped.registration_global_max_per_10_min = 0;
    let app = app(state_with_google(single.clone(), tripped));
    let started = std::time::Instant::now();
    let email = unique_email("g-breaker");
    let r = post(&app, "/api/auth/google", google(&new_sub(), &email, Some("student")), "198.18.7.1").await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE, "{}", r.text);
    assert_eq!(r.json, json!({"error": "registration_closed"}));
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "breaker waited for a second connection");
    let created: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE email = $1")
        .bind(&email)
        .fetch_one(&single)
        .await
        .unwrap();
    assert_eq!(created, 0);

    // Not tripped: the sign-up goes through on the single connection.
    let app = common::app(state_with_google(single.clone(), default_config()));
    let r = post(&app, "/api/auth/google", google(&new_sub(), &email, Some("student")), "198.18.7.2").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}
