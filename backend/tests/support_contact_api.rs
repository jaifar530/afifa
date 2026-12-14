// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTTP-level tests for AF-026: the support contact (switch, WhatsApp number,
//! e-mail) in `GET/PUT /api/admin/settings` and the public
//! `GET /api/support-contact`. Cases that need PostgreSQL run when
//! `TEST_DATABASE_URL` is set. The values are one set for the whole database,
//! so every test here holds `CONTACT` and clears them at the end.
//! Only obviously fake values are used (the fork is public).

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use common::*;

static CONTACT: Mutex<()> = Mutex::const_new(());

const FAKE_NUMBER: &str = "+968 9000 0000";
const FAKE_EMAIL: &str = "Support@Example.org";

fn bearer(cfg: &maqraa::config::AppConfig, id: Uuid, role: &str) -> String {
    format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap())
}

async fn put(app: &axum::Router, body: Value, auth: &str) -> Reply {
    call(app, Method::PUT, "/api/admin/settings", Some(body), &[("authorization", auth)]).await
}

async fn public(app: &axum::Router) -> Reply {
    call(app, Method::GET, "/api/support-contact", None, &[]).await
}

async fn clear(pool: &PgPool) {
    sqlx::query("DELETE FROM app_settings WHERE key IN ('support_enabled', 'support_whatsapp', 'support_email')")
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn public_contact_is_empty_when_the_database_is_unreachable() {
    let app = app(state(unreachable_pool(), default_config()));
    let r = public(&app).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json, json!({"whatsapp": null, "email": null}));
}

#[tokio::test]
async fn admin_sets_the_contact_and_the_public_endpoint_shows_only_it() {
    let Some(pool) = test_pool().await else { return };
    let _guard = CONTACT.lock().await;
    clear(&pool).await;
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));

    // Nothing set: empty.
    let r = public(&app).await;
    assert_eq!(r.json, json!({"whatsapp": null, "email": null}));

    // Students and teachers may not write.
    for role in ["student", "teacher"] {
        let (id, _) = insert_password_user(&pool, role, "long-enough-password").await;
        let r = put(&app, json!({"support_enabled": true, "support_email": FAKE_EMAIL}), &bearer(&cfg, id, role)).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role}");
    }
    let r = public(&app).await;
    assert_eq!(r.json, json!({"whatsapp": null, "email": null}));

    let (admin_id, _) = insert_password_user(&pool, "admin", "long-enough-password").await;
    let admin = bearer(&cfg, admin_id, "admin");

    let r = put(&app, json!({"support_whatsapp": FAKE_NUMBER, "support_email": FAKE_EMAIL}), &admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["support_whatsapp"], "96890000000", "stored in wa.me format");
    assert_eq!(r.json["support_email"], "support@example.org");
    assert_eq!(r.json["support_enabled"], false);
    assert!(r.json.get("male_registration_open").is_some(), "{}", r.text);

    // Values set but the switch off: still nothing public.
    let r = public(&app).await;
    assert_eq!(r.json, json!({"whatsapp": null, "email": null}));

    let r = put(&app, json!({"support_enabled": true}), &admin).await;
    assert_eq!(r.json["support_enabled"], true, "{}", r.text);
    let r = public(&app).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json, json!({"whatsapp": "96890000000", "email": "support@example.org"}), "only the contact");

    // Clearing one value hides only that one.
    let r = put(&app, json!({"support_whatsapp": ""}), &admin).await;
    assert_eq!(r.json["support_whatsapp"], "", "{}", r.text);
    let r = public(&app).await;
    assert_eq!(r.json, json!({"whatsapp": null, "email": "support@example.org"}));
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_settings WHERE key = 'support_whatsapp'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "an empty value removes the row");

    // Switch off hides everything again.
    put(&app, json!({"support_enabled": false}), &admin).await;
    let r = public(&app).await;
    assert_eq!(r.json, json!({"whatsapp": null, "email": null}));

    clear(&pool).await;
}

#[tokio::test]
async fn invalid_values_are_refused_and_change_nothing() {
    let Some(pool) = test_pool().await else { return };
    let _guard = CONTACT.lock().await;
    clear(&pool).await;
    let cfg = default_config();
    let app = app(state(pool.clone(), cfg.clone()));
    let (admin_id, _) = insert_password_user(&pool, "admin", "long-enough-password").await;
    let admin = bearer(&cfg, admin_id, "admin");

    for bad in ["0912345678", "12345", "968-9000-abcd"] {
        let r = put(&app, json!({"support_enabled": true, "support_whatsapp": bad}), &admin).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(r.error(), "invalid_whatsapp");
    }
    for bad in ["not-an-email", "a@b", "x y@example.org"] {
        let r = put(&app, json!({"support_enabled": true, "support_email": bad}), &admin).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(r.error(), "invalid_email");
    }
    // A good number with a bad e-mail: nothing is stored, the switch included.
    let r = put(&app, json!({"support_enabled": true, "support_whatsapp": FAKE_NUMBER, "support_email": "bad"}), &admin).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_settings WHERE key LIKE 'support_%'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    clear(&pool).await;
}
