// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTTP-level tests for the public halaqat feed and the admin website-listing
//! switch (AF-006 Phase B). They need `TEST_DATABASE_URL`, except the CORS and
//! query checks that answer before the database is used.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const SITE: &str = "https://site.example";

fn config_with_site() -> maqraa::config::AppConfig {
    let mut cfg = config();
    cfg.website_origins = vec![SITE.to_string()];
    cfg.public_base_url = "https://share.example".into();
    cfg.app_base_url = "https://app.example".into();
    cfg
}

async fn insert_user(pool: &PgPool, role: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, name, email, password_hash, role) VALUES ($1, 'Feed User', $2, 'x', $3::user_role)")
        .bind(id)
        .bind(unique_email(role))
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    id
}

async fn insert_room(pool: &PgPool, teacher: Uuid, public: bool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO rooms (id, name, teacher_id, is_public, setup_completed_at) VALUES ($1, 'Feed Room', $2, $3, NOW())",
    )
    .bind(id)
    .bind(teacher)
    .bind(public)
    .execute(pool)
    .await
    .unwrap();
    id
}

fn bearer(cfg: &maqraa::config::AppConfig, id: Uuid, role: &str) -> String {
    format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap())
}

fn ids(items: &Value) -> Vec<String> {
    items["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn feed_rejects_unknown_halaqah_type_with_empty_400() {
    let app = app(state(unreachable_pool(), config_with_site()));
    let r = call(&app, Method::GET, "/api/public/halaqat?halaqah_type=bogus", None, &[]).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.text, "");
}

#[tokio::test]
async fn feed_preflight_allows_listed_origins_only() {
    let app = app(state(unreachable_pool(), config_with_site()));
    let preflight = |origin: &'static str| {
        let app = app.clone();
        async move {
            call(
                &app,
                Method::OPTIONS,
                "/api/public/halaqat",
                None,
                &[("origin", origin), ("access-control-request-method", "GET")],
            )
            .await
        }
    };
    let ok = preflight(SITE).await;
    assert_eq!(ok.headers.get("access-control-allow-origin").unwrap(), SITE);
    let bad = preflight("https://evil.example").await;
    assert!(bad.headers.get("access-control-allow-origin").is_none());
}

#[tokio::test]
async fn website_listing_switch_and_feed_with_database() {
    let Some(pool) = test_pool().await else { return };
    let cfg = config_with_site();
    let app = app(state(pool.clone(), cfg.clone()));

    let teacher = insert_user(&pool, "teacher").await;
    let admin = insert_user(&pool, "admin").await;
    let room = insert_room(&pool, teacher, true).await;
    let private_room = insert_room(&pool, teacher, false).await;
    let path = format!("/api/admin/rooms/{room}/website-listing");

    // Only admins may switch it.
    let r = call(&app, Method::PUT, &path, Some(json!({"website_listed": true})), &[]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let t = bearer(&cfg, teacher, "teacher");
    let r = call(&app, Method::PUT, &path, Some(json!({"website_listed": true})), &[("authorization", &t)]).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let a = bearer(&cfg, admin, "admin");
    let unknown = format!("/api/admin/rooms/{}/website-listing", Uuid::new_v4());
    let r = call(&app, Method::PUT, &unknown, Some(json!({"website_listed": true})), &[("authorization", &a)]).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // New rooms are listed by default (migration 036); switch this one off.
    let r = call(&app, Method::GET, "/api/public/halaqat?limit=100", None, &[]).await;
    assert!(r.status.is_success());
    let r = call(&app, Method::PUT, &path, Some(json!({"website_listed": false})), &[("authorization", &a)]).await;
    assert_eq!(r.json, json!({"id": room.to_string(), "website_listed": false}));

    // Not listed: absent from the feed, detail is 404.
    let r = call(&app, Method::GET, "/api/public/halaqat?limit=100", None, &[]).await;
    assert!(!ids(&r.json).contains(&room.to_string()));
    let detail = format!("/api/public/halaqat/{room}");
    let r = call(&app, Method::GET, &detail, None, &[]).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.text, "");

    let r = call(&app, Method::PUT, &path, Some(json!({"website_listed": true})), &[("authorization", &a)]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json, json!({"id": room.to_string(), "website_listed": true}));

    // A private room can be switched too, but the feed leaves it out.
    let private_path = format!("/api/admin/rooms/{private_room}/website-listing");
    let r = call(&app, Method::PUT, &private_path, Some(json!({"website_listed": true})), &[("authorization", &a)]).await;
    assert_eq!(r.status, StatusCode::OK);

    let r = call(&app, Method::GET, "/api/public/halaqat?limit=1000", None, &[("origin", SITE)]).await;
    assert_eq!(r.status, StatusCode::OK);
    let listed = ids(&r.json);
    assert!(listed.contains(&room.to_string()));
    assert!(!listed.contains(&private_room.to_string()));
    assert!(r.json["total"].is_number() && r.json["generated_at"].is_string());
    assert_eq!(r.headers.get("access-control-allow-origin").unwrap(), SITE);
    assert_eq!(r.headers.get("cache-control").unwrap(), "public, max-age=120, s-maxage=300");

    let item = r.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == room.to_string())
        .unwrap()
        .clone();
    let mut keys: Vec<&str> = item.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "can_enroll", "card_image_url", "description", "enrolled_count", "enrollment_deadline_at",
            "halaqah_type", "id", "is_live", "join_url", "max_students", "name", "next_session",
            "requires_approval", "riwaya", "seats_left", "share_url", "teacher_languages",
            "teacher_name", "timezone",
        ]
    );
    assert_eq!(item["join_url"], format!("https://app.example/register?next=%2Frooms%2F{room}"));

    let r = call(&app, Method::GET, &detail, None, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.json["upcoming_sessions"].is_array());

    // Other API routes keep the open CORS answer.
    let r = call(&app, Method::GET, "/api/config", None, &[("origin", "https://evil.example")]).await;
    assert_eq!(r.headers.get("access-control-allow-origin").unwrap(), "*");

    // The room endpoints report the flag.
    let r = call(&app, Method::GET, &format!("/api/rooms/{room}"), None, &[("authorization", &a)]).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["website_listed"], true);

    // Switching it off removes it again.
    let r = call(&app, Method::PUT, &path, Some(json!({"website_listed": false})), &[("authorization", &a)]).await;
    assert_eq!(r.json, json!({"id": room.to_string(), "website_listed": false}));
    let r = call(&app, Method::GET, &detail, None, &[]).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}
