// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTTP-level tests for AF-020: the Oman profile rules (female only unless the
//! admin switch is on, country Oman, Omani mobile phone, optional spoken
//! languages from the list, university) and `GET/PUT /api/admin/settings`.
//! Cases that need PostgreSQL run when `TEST_DATABASE_URL` is set.
//!
//! The male switch is one row for the whole database, so every test that
//! reads or changes it holds `SWITCH` and leaves it off.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use common::*;

static SWITCH: Mutex<()> = Mutex::const_new(());

fn bearer(cfg: &maqraa::config::AppConfig, id: Uuid, role: &str) -> String {
    format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap())
}

async fn put(app: &axum::Router, uri: &str, body: Value, auth: &str) -> Reply {
    call(app, Method::PUT, uri, Some(body), &[("authorization", auth)]).await
}

async fn get(app: &axum::Router, uri: &str, auth: &str) -> Reply {
    call(app, Method::GET, uri, None, &[("authorization", auth)]).await
}

/// A valid profile-step body for a student.
fn step(gender: &str) -> Value {
    json!({
        "gender": gender,
        "birth_year": 2000,
        "country": "OM",
        "phone": "+96891234567",
        "spoken_languages": ["ar"],
    })
}

fn with(mut v: Value, key: &str, val: Value) -> Value {
    v[key] = val;
    v
}

/// Sets the male switch straight in the database (`None` removes the row: default).
async fn set_switch(pool: &PgPool, open: Option<bool>) {
    match open {
        None => {
            sqlx::query("DELETE FROM app_settings WHERE key = 'male_registration_open'")
                .execute(pool)
                .await
                .unwrap();
        }
        Some(v) => {
            sqlx::query(
                "INSERT INTO app_settings (key, value) VALUES ('male_registration_open', $1) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
            )
            .bind(json!(v))
            .execute(pool)
            .await
            .unwrap();
        }
    }
}

async fn stored_gender(pool: &PgPool, id: Uuid) -> Option<String> {
    sqlx::query_scalar("SELECT gender FROM users WHERE id = $1").bind(id).fetch_one(pool).await.unwrap()
}

/// The settings answer: exactly these keys (AF-024 added
/// `university_email_check`, a global switch other suites may flip).
fn assert_settings(json: &Value, male_open: bool) {
    let mut keys: Vec<&str> = json.as_object().expect("object").keys().map(String::as_str).collect();
    keys.sort();
    // AF-026 adds the support contact (switch, WhatsApp number, e-mail);
    // AF-030 the Meet switch; AF-035 the Google settings (build notes 1.2);
    // AF-036 the reminder settings and the month's e-mail count.
    assert_eq!(
        keys,
        [
            "calendar_sync_mode",
            "email_month",
            "google_cap_guard_lifted",
            "google_verified",
            "male_registration_open",
            "meet_attendance_auto_close_hours",
            "meet_attendance_enabled",
            "meet_auto_mode",
            "meet_delivery_enabled",
            "meet_rest_access",
            "meet_self_confirm_absent",
            "reminder_a_enabled",
            "reminder_a_minutes",
            "reminder_b_enabled",
            "reminder_b_minutes",
            "support_email",
            "support_enabled",
            "support_whatsapp",
            "university_email_check"
        ],
        "{json}"
    );
    assert_eq!(json["male_registration_open"], json!(male_open), "{json}");
    assert!(json["university_email_check"].is_boolean(), "{json}");
}

#[tokio::test]
async fn settings_need_a_signed_in_user() {
    let app = app(state(unreachable_pool(), default_config()));
    let r = call(&app, Method::GET, "/api/admin/settings", None, &[]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn migration_adds_settings_table_and_university_column() {
    let Some(pool) = test_pool().await else { return };
    let cols: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns \
         WHERE table_name = 'app_settings' ORDER BY ordinal_position",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cols, ["key", "value", "updated_at", "updated_by"]);
    let nullable: String = sqlx::query_scalar(
        "SELECT is_nullable::text FROM information_schema.columns \
         WHERE table_name = 'users' AND column_name = 'university_code'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(nullable, "YES");
}

#[tokio::test]
async fn settings_api_is_admin_only_and_config_shows_the_switch() {
    let Some(pool) = test_pool().await else { return };
    let _guard = SWITCH.lock().await;
    set_switch(&pool, None).await;
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));

    for role in ["student", "teacher"] {
        let (id, _) = insert_password_user(&pool, role, "long-enough-password").await;
        let auth = bearer(&cfg, id, role);
        let r = get(&app, "/api/admin/settings", &auth).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role}");
        let r = put(&app, "/api/admin/settings", json!({"male_registration_open": true}), &auth).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role}");
    }

    let (admin_id, _) = insert_password_user(&pool, "admin", "long-enough-password").await;
    let admin = bearer(&cfg, admin_id, "admin");

    // Default: off (no row).
    let r = get(&app, "/api/admin/settings", &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_settings(&r.json, false);
    let r = call(&app, Method::GET, "/api/config", None, &[]).await;
    assert_eq!(r.json["male_registration_open"], false, "{}", r.text);

    let r = put(&app, "/api/admin/settings", json!({"male_registration_open": true}), &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_settings(&r.json, true);
    let r = call(&app, Method::GET, "/api/config", None, &[]).await;
    assert_eq!(r.json["male_registration_open"], true);
    let by: Option<Uuid> = sqlx::query_scalar("SELECT updated_by FROM app_settings WHERE key = 'male_registration_open'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(by, Some(admin_id));

    // A body without the key changes nothing.
    let r = put(&app, "/api/admin/settings", json!({}), &admin).await;
    assert_settings(&r.json, true);

    let r = put(&app, "/api/admin/settings", json!({"male_registration_open": false}), &admin).await;
    assert_settings(&r.json, false);
    let r = call(&app, Method::GET, "/api/config", None, &[]).await;
    assert_eq!(r.json["male_registration_open"], false);
}

#[tokio::test]
async fn male_is_refused_everywhere_while_the_switch_is_off() {
    let Some(pool) = test_pool().await else { return };
    let _guard = SWITCH.lock().await;
    set_switch(&pool, Some(false)).await;
    let cfg = config(); // password sign-up on
    let app = app(state_with_google(pool.clone(), cfg.clone()));
    let (id, _) = insert_password_user(&pool, "student", "long-enough-password").await;
    let auth = bearer(&cfg, id, "student");

    // Profile step.
    let r = put(&app, "/api/profile", step("male"), &auth).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.json["code"], "male_registration_closed");
    assert_eq!(stored_gender(&pool, id).await, None);

    // Soft demographics on the profile.
    let r = put(&app, "/api/auth/profile", json!({"name": "Pw User", "gender": "male"}), &auth).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.json, json!({"error": "male_registration_closed"}));

    // Password register.
    let email = unique_email("male-register");
    let body = json!({"name": "Test Student", "email": email, "password": "long-enough-password",
                      "role": "student", "gender": "male"});
    let r = post(&app, "/api/auth/register", body, "203.0.113.120").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.json, json!({"error": "male_registration_closed"}));

    // Google sign-up.
    let email = unique_email("male-google");
    let sub = format!("sub-{}", Uuid::new_v4().simple());
    let body = json!({"credential": format!("{sub}|{email}|Google User"), "role": "student", "gender": "male"});
    let r = post(&app, "/api/auth/google", body, "203.0.113.121").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.json, json!({"error": "male_registration_closed"}));
    let made: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email = $1)")
        .bind(&email)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!made, "a refused Google sign-up created an account");

    // Female passes on every path.
    let r = put(&app, "/api/profile", step("female"), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["gender"], "female");
    let r = put(&app, "/api/auth/profile", json!({"name": "Pw User", "gender": "female"}), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let body = json!({"credential": format!("{sub}|{email}|Google User"), "role": "student", "gender": "female"});
    let r = post(&app, "/api/auth/google", body, "203.0.113.121").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["gender"], "female");
}

#[tokio::test]
async fn male_is_allowed_when_the_switch_is_on() {
    let Some(pool) = test_pool().await else { return };
    let _guard = SWITCH.lock().await;
    set_switch(&pool, Some(true)).await;
    let cfg = config();
    let app = app(state_with_google(pool.clone(), cfg.clone()));
    let (id, _) = insert_password_user(&pool, "student", "long-enough-password").await;
    let auth = bearer(&cfg, id, "student");

    let r = put(&app, "/api/profile", step("male"), &auth).await;
    let status = r.status;
    let text = r.text.clone();

    let r2 = put(&app, "/api/auth/profile", json!({"name": "Pw User", "gender": "male"}), &auth).await;

    let email = unique_email("male-register-open");
    let body = json!({"name": "Test Student", "email": email, "password": "long-enough-password",
                      "role": "student", "gender": "male"});
    let r3 = post(&app, "/api/auth/register", body, "203.0.113.122").await;

    let email = unique_email("male-google-open");
    let body = json!({"credential": format!("sub-{}|{email}|Google User", Uuid::new_v4().simple()),
                      "role": "student", "gender": "male"});
    let r4 = post(&app, "/api/auth/google", body, "203.0.113.123").await;

    set_switch(&pool, Some(false)).await;

    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(r2.status, StatusCode::OK, "{}", r2.text);
    assert_eq!(r2.json["gender"], "male");
    assert_eq!(r3.status, StatusCode::OK, "{}", r3.text);
    assert_eq!(r3.json["user"]["gender"], "male");
    assert_eq!(r4.status, StatusCode::OK, "{}", r4.text);
    assert_eq!(r4.json["user"]["gender"], "male");
}

#[tokio::test]
async fn admins_are_exempt_from_the_male_switch() {
    let Some(pool) = test_pool().await else { return };
    let _guard = SWITCH.lock().await;
    set_switch(&pool, Some(false)).await;
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (admin_id, _) = insert_password_user(&pool, "admin", "long-enough-password").await;
    let admin = bearer(&cfg, admin_id, "admin");

    // Own profile: step and soft demographics.
    let r = put(&app, "/api/profile", step("male"), &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["gender"], "male");
    let r = put(&app, "/api/auth/profile", json!({"name": "Admin", "gender": "male", "country_code": "SA"}), &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["country_code"], "SA");

    // Editing another user through the admin users API.
    let (student_id, _) = insert_password_user(&pool, "student", "long-enough-password").await;
    let r = put(&app, &format!("/api/users/{student_id}"), json!({"gender": "male"}), &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(stored_gender(&pool, student_id).await.as_deref(), Some("male"));
}

#[tokio::test]
async fn an_existing_male_account_keeps_its_gender() {
    let Some(pool) = test_pool().await else { return };
    let _guard = SWITCH.lock().await;
    set_switch(&pool, Some(false)).await;
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (id, _) = insert_password_user(&pool, "teacher", "long-enough-password").await;
    sqlx::query("UPDATE users SET gender = 'male' WHERE id = $1").bind(id).execute(&pool).await.unwrap();
    let auth = bearer(&cfg, id, "teacher");

    let teacher_step = with(step("male"), "qiraat_taught", json!(["hafs_asim"]));
    let r = put(&app, "/api/profile", teacher_step.clone(), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["gender"], "male");
    let r = put(&app, "/api/auth/profile", json!({"name": "Pw User", "gender": "male"}), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    // After changing to female, male is closed again.
    let r = put(&app, "/api/profile", with(teacher_step.clone(), "gender", json!("female")), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = put(&app, "/api/profile", teacher_step, &auth).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.json["code"], "male_registration_closed");
    assert_eq!(stored_gender(&pool, id).await.as_deref(), Some("female"));
}

#[tokio::test]
async fn phone_must_be_an_omani_mobile_and_country_oman() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (id, _) = insert_password_user(&pool, "student", "long-enough-password").await;
    let auth = bearer(&cfg, id, "student");

    for phone in ["+96821234567", "+9689123456", "+968912345678", "+966512345678", "+96881234567", ""] {
        let r = put(&app, "/api/profile", with(step("female"), "phone", json!(phone)), &auth).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{phone}: {}", r.text);
        assert_eq!(r.json["code"], "invalid_phone", "{phone}");
    }

    for (phone, stored) in [("+968 7123 4567", "+96871234567"), ("+96891234567", "+96891234567")] {
        let r = put(&app, "/api/profile", with(step("female"), "phone", json!(phone)), &auth).await;
        assert_eq!(r.status, StatusCode::OK, "{phone}: {}", r.text);
        assert_eq!(r.json["phone"], stored);
        assert_eq!(r.json["country_code"], "OM");
    }

    let r = put(&app, "/api/profile", with(step("female"), "country", json!("SA")), &auth).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json["code"], "invalid_country");
    let r = put(&app, "/api/auth/profile", json!({"name": "Pw User", "country_code": "SA"}), &auth).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json, json!({"error": "invalid_country"}));
    let r = put(&app, "/api/auth/profile", json!({"name": "Pw User", "country_code": "om"}), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["country_code"], "OM");

    // A new account from another country is refused too.
    let email = unique_email("sa-register");
    let body = json!({"name": "Test Student", "email": email, "password": "long-enough-password",
                      "role": "student", "country_code": "SA"});
    let app_open = app_with(pool.clone(), config());
    let r = post(&app_open, "/api/auth/register", body, "203.0.113.124").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.json, json!({"error": "invalid_country"}));
}

fn app_with(pool: PgPool, cfg: maqraa::config::AppConfig) -> axum::Router {
    app(state(pool, cfg))
}

#[tokio::test]
async fn spoken_languages_are_optional_and_from_the_list() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (id, _) = insert_password_user(&pool, "student", "long-enough-password").await;
    let auth = bearer(&cfg, id, "student");

    // Old stored codes stay until the user saves.
    sqlx::query("UPDATE users SET spoken_languages = ARRAY['fr','ru'] WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let r = get(&app, "/api/auth/me", &auth).await;
    assert_eq!(r.json["spoken_languages"], json!(["fr", "ru"]));

    for old in ["fr", "id", "ru", "xx"] {
        let r = put(&app, "/api/profile", with(step("female"), "spoken_languages", json!([old])), &auth).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{old}");
        assert_eq!(r.json["code"], "invalid_language", "{old}");
    }

    let r = put(&app, "/api/profile", with(step("female"), "spoken_languages", json!([])), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["spoken_languages"], json!([]));
    assert_eq!(r.json["profile_completion_pending"], false);

    let mut no_field = step("female");
    no_field.as_object_mut().unwrap().remove("spoken_languages");
    let r = put(&app, "/api/profile", no_field, &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    let r = put(&app, "/api/profile", with(step("female"), "spoken_languages", json!(["ar", "en", "sw", "bal"])), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["spoken_languages"], json!(["ar", "en", "sw", "bal"]));
}

#[tokio::test]
async fn university_is_stored_and_unknown_codes_are_refused() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (id, _) = insert_password_user(&pool, "student", "long-enough-password").await;
    let auth = bearer(&cfg, id, "student");

    let r = get(&app, "/api/auth/me", &auth).await;
    assert_eq!(r.json["university_code"], Value::Null);

    let r = put(&app, "/api/profile", with(step("female"), "university_code", json!("squ")), &auth).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json["code"], "invalid_university");

    // Absent: the default is stored.
    let r = put(&app, "/api/profile", step("female"), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_code"], "a_sharqiyah");

    let r = put(&app, "/api/profile", with(step("female"), "university_code", json!("a_sharqiyah")), &auth).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_code"], "a_sharqiyah");

    // The admin user detail shows it.
    let (admin_id, _) = insert_password_user(&pool, "admin", "long-enough-password").await;
    let admin = bearer(&cfg, admin_id, "admin");
    let r = get(&app, &format!("/api/users/{id}"), &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["university_code"], "a_sharqiyah");
}
