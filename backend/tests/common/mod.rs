// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared helpers for the HTTP-level tests.
//!
//! Tests that need PostgreSQL read `TEST_DATABASE_URL` (a throwaway database;
//! migrations run on it). Without it they print a note and pass, so a plain
//! `cargo test` works on a machine without a database.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::Router;
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tower::ServiceExt;

use maqraa::api::AppState;
use maqraa::config::AppConfig;
use maqraa::media::LivekitClient;
use maqraa::rooms::RoomManager;
use maqraa::services::storage::StorageService;

/// AF-035: the in-process fake Google (OAuth and the Meet API).
pub mod fake_google;

/// A pool that never connects: for requests that must be answered before
/// the handler touches the database.
pub fn unreachable_pool() -> PgPool {
    PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(300))
        .connect_lazy("postgres://nobody:nothing@127.0.0.1:1/none")
        .expect("lazy pool")
}

/// The test database, migrated, or None when `TEST_DATABASE_URL` is unset.
pub async fn test_pool() -> Option<PgPool> {
    let url = match std::env::var("TEST_DATABASE_URL") {
        Ok(url) if !url.trim().is_empty() => url,
        _ => {
            eprintln!("TEST_DATABASE_URL not set: skipping database part of this test");
            return None;
        }
    };
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&url)
        .await
        .expect("connect to TEST_DATABASE_URL");
    maqraa::run_migrations(&pool).await.expect("migrations");
    Some(pool)
}

/// Code defaults (password sign-in for admins only, no password sign-up),
/// with sign-up limits high enough not to get in the way.
pub fn default_config() -> AppConfig {
    let mut cfg = AppConfig::for_tests();
    cfg.registration_max_per_ip_per_hour = 1000;
    cfg.registration_global_max_per_10_min = 1_000_000;
    cfg
}

/// "Parity" settings: password sign-up on and password sign-in for every
/// role, which is how the production image behaves. The AF-006 Phase B
/// tests use this, like the contract test.
pub fn config() -> AppConfig {
    let mut cfg = default_config();
    cfg.password_registration_enabled = true;
    // AF-019 phase 4: "every role" includes the supervisor; AF-031 platform
    // staff.
    cfg.password_login_roles = vec![
        "admin".into(),
        "platform_staff".into(),
        "supervisor".into(),
        "teacher".into(),
        "student".into(),
    ];
    cfg
}

pub fn state(pool: PgPool, cfg: AppConfig) -> AppState {
    let dir = std::env::temp_dir().join("afifa-api-tests");
    let storage = StorageService::new(dir.to_str().unwrap());
    let livekit = Arc::new(LivekitClient::new(cfg.livekit.clone()).expect("livekit client"));
    AppState::new(pool, storage, cfg, Arc::new(RoomManager::new()), livekit)
}

/// Stands in for Google's token check. The credential is
/// `sub|email|name`; anything else is rejected like a bad token.
pub struct FakeGoogle;

#[async_trait::async_trait]
impl maqraa::auth::GoogleTokenVerifier for FakeGoogle {
    async fn verify_id_token(&self, credential: &str) -> anyhow::Result<maqraa::auth::GoogleIdentity> {
        let parts: Vec<&str> = credential.split('|').collect();
        match parts.as_slice() {
            [sub, email, name] => Ok(maqraa::auth::GoogleIdentity {
                sub: sub.to_string(),
                email: email.to_lowercase(),
                name: name.to_string(),
            }),
            _ => Err(anyhow::anyhow!("bad token")),
        }
    }
}

pub fn state_with_google(pool: PgPool, cfg: AppConfig) -> AppState {
    let mut st = state(pool, cfg);
    st.google = Some(Arc::new(FakeGoogle));
    st
}

/// A user inserted directly, with a password, as `create-admin` or an older
/// sign-up would have left it.
pub async fn insert_password_user(pool: &PgPool, role: &str, password: &str) -> (uuid::Uuid, String) {
    let id = uuid::Uuid::new_v4();
    let email = unique_email(role);
    let hash = maqraa::auth::password::hash_password(password).unwrap();
    sqlx::query("INSERT INTO users (id, name, email, password_hash, role) VALUES ($1, 'Pw User', $2, $3, $4::user_role)")
        .bind(id)
        .bind(&email)
        .bind(&hash)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    (id, email)
}

pub fn app(state: AppState) -> Router {
    maqraa::api::router::build_router(state)
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub json: Value,
    pub text: String,
}

impl Reply {
    pub fn error(&self) -> &str {
        self.json.get("error").and_then(Value::as_str).unwrap_or("")
    }
}

pub async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> Reply {
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let req = match body {
        Some(json) => req
            .header("content-type", "application/json")
            .body(Body::from(json.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let json = serde_json::from_str(&text).unwrap_or(Value::Null);
    Reply { status, headers, json, text }
}

pub async fn post(app: &Router, uri: &str, body: Value, ip: &str) -> Reply {
    call(app, Method::POST, uri, Some(body), &[("x-real-ip", ip)]).await
}

pub fn unique_email(tag: &str) -> String {
    format!("{tag}-{}@example.com", uuid::Uuid::new_v4().simple())
}

/// Serves `answer` as JSON on a random local port; returns the base URL.
pub async fn json_server(answer: Value) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = Router::new().fallback(move || {
        let answer = answer.clone();
        async move { axum::Json(answer) }
    });
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{addr}")
}
