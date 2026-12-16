// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared fixture of the AF-018 certificate tests (`af018_phase2..5.rs`).
//!
//! Admin A; supervisors S1 (T1 and T2 assigned to her, and her own halaqah RS) and S2 (T3);
//! teachers T1, T2, T3, T4 (T4 has no supervisor). Halaqat R1 (T1), R2 (T2), R3 (T3), R4 (T4),
//! RS (S1). Approved: St1 and St2 in R1 (St2 has not given her four-part name), St3 in R2,
//! St4 in R3, St5 in RS, St6 in R4; StP is pending in R1; StX has no halaqah. Every student
//! but St2 has a four-part name.
//!
//! Each fixture makes its own users and halaqat, so tests run in parallel on one database.
#![allow(dead_code)]

use std::future::Future;
use std::io::Cursor;
use std::panic::AssertUnwindSafe;
use std::sync::OnceLock;

use axum::http::{Method, StatusCode};
use futures_util::FutureExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::common::*;

pub const PW: &str = "long-enough-password";

/// AF-047: the role switches are rows of `app_settings`, one set for the whole database, while
/// the tests of a binary run in parallel. A test that needs a switch away from its default
/// holds this lock (see [`with_switches`]).
pub fn switch_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Every role switch back to its default.
pub async fn reset_switches(pool: &PgPool) {
    sqlx::query("DELETE FROM app_settings WHERE key LIKE 'role.%'")
        .execute(pool)
        .await
        .unwrap();
}

/// One role switch (its key without `role.`).
pub async fn set_switch(pool: &PgPool, key: &str, on: bool) {
    sqlx::query(
        "INSERT INTO app_settings (key, value) VALUES ($1, $2) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(format!("role.{key}"))
    .bind(Value::Bool(on))
    .execute(pool)
    .await
    .unwrap();
}

/// Runs `body` holding [`switch_lock`] with the given switches set and every other one at its
/// default; all of them are back at their defaults after, also when `body` panics.
pub async fn with_switches<T>(
    pool: &PgPool,
    switches: &[(&str, bool)],
    body: impl Future<Output = T>,
) -> T {
    let _guard = switch_lock().lock().await;
    reset_switches(pool).await;
    for (key, on) in switches {
        set_switch(pool, key, *on).await;
    }
    let outcome = AssertUnwindSafe(body).catch_unwind().await;
    reset_switches(pool).await;
    match outcome {
        Ok(v) => v,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

/// Runs `body` with «الأميرات يُصدرن الشهادات» on: since AF-047 a teacher issues only then.
pub async fn teachers_issue<T>(pool: &PgPool, body: impl Future<Output = T>) -> T {
    with_switches(pool, &[("teacher_issue_certificates", true)], body).await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    A,
    S1,
    S2,
    T1,
    T2,
    T3,
    T4,
    St1,
    St2,
    St3,
    St4,
    St5,
    St6,
    StP,
    StX,
}
pub use Who::*;

pub struct Fx {
    pub pool: PgPool,
    pub cfg: maqraa::config::AppConfig,
    pub st: maqraa::api::AppState,
    pub app: axum::Router,
    pub ids: std::collections::HashMap<&'static str, Uuid>,
    pub r1: Uuid,
    pub r2: Uuid,
    pub r3: Uuid,
    pub r4: Uuid,
    pub rs: Uuid,
    /// Last name part, unique per fixture (to find the students again).
    pub tag: String,
}

fn key(who: Who) -> &'static str {
    match who {
        A => "A",
        S1 => "S1",
        S2 => "S2",
        T1 => "T1",
        T2 => "T2",
        T3 => "T3",
        T4 => "T4",
        St1 => "St1",
        St2 => "St2",
        St3 => "St3",
        St4 => "St4",
        St5 => "St5",
        St6 => "St6",
        StP => "StP",
        StX => "StX",
    }
}

fn role(who: Who) -> &'static str {
    match who {
        A => "admin",
        S1 | S2 => "supervisor",
        T1 | T2 | T3 | T4 => "teacher",
        St1 | St2 | St3 | St4 | St5 | St6 | StP | StX => "student",
    }
}

pub const ALL: [Who; 15] = [
    A, S1, S2, T1, T2, T3, T4, St1, St2, St3, St4, St5, St6, StP, StX,
];

impl Fx {
    pub async fn new() -> Option<Fx> {
        Self::with_config(default_config()).await
    }

    pub async fn with_config(cfg: maqraa::config::AppConfig) -> Option<Fx> {
        let pool = test_pool().await?;
        let st = state(pool.clone(), cfg.clone());
        let app = app(st.clone());
        let tag = format!("ت{}", &Uuid::new_v4().simple().to_string()[..6]);
        let mut ids = std::collections::HashMap::new();
        for who in ALL {
            let (id, _) = insert_password_user(&pool, role(who), PW).await;
            ids.insert(key(who), id);
        }
        let id = |w: Who| ids[key(w)];
        for (t, s) in [(T1, S1), (T2, S1), (T3, S2)] {
            sqlx::query(
                "INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)",
            )
            .bind(id(t))
            .bind(id(s))
            .execute(&pool)
            .await
            .unwrap();
        }
        let r1 = room(&pool, id(T1), "حلقة النور").await;
        let r2 = room(&pool, id(T2), "حلقة الهدى").await;
        let r3 = room(&pool, id(T3), "حلقة الفرقان").await;
        let r4 = room(&pool, id(T4), "حلقة البيان").await;
        let rs = room(&pool, id(S1), "حلقة المشرفة").await;
        for (r, s, status) in [
            (r1, St1, "approved"),
            (r1, St2, "approved"),
            (r2, St3, "approved"),
            (r3, St4, "approved"),
            (rs, St5, "approved"),
            (r4, St6, "approved"),
            (r1, StP, "pending"),
        ] {
            sqlx::query(
                "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, $3)",
            )
            .bind(r)
            .bind(id(s))
            .bind(status)
            .execute(&pool)
            .await
            .unwrap();
        }
        // Four-part names (AF-017) for everyone but St2 and the admin.
        for (i, who) in ALL.iter().enumerate() {
            if matches!(who, A | St2) {
                continue;
            }
            set_name(&pool, id(*who), &format!("اسم{i}"), &tag).await;
        }
        Some(Fx {
            pool,
            cfg,
            st,
            app,
            ids,
            r1,
            r2,
            r3,
            r4,
            rs,
            tag,
        })
    }

    pub fn id(&self, who: Who) -> Uuid {
        self.ids[key(who)]
    }

    pub fn token(&self, who: Who) -> String {
        maqraa::auth::jwt::create_token(self.id(who), role(who), &self.cfg.jwt_secret).unwrap()
    }

    /// A JSON request as `who` (answers up to 64 MB: previews carry a PNG).
    pub async fn req(&self, method: Method, uri: &str, body: Option<Value>, who: Who) -> Reply {
        let bytes = body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
        let ct = if bytes.is_empty() {
            ""
        } else {
            "application/json"
        };
        let (status, headers, out) = self.raw(method, uri, bytes, ct, Some(who), &[]).await;
        let text = String::from_utf8_lossy(&out).into_owned();
        let json = serde_json::from_str(&text).unwrap_or(Value::Null);
        Reply {
            status,
            headers,
            json,
            text,
        }
    }

    pub async fn get(&self, uri: &str, who: Who) -> Reply {
        self.req(Method::GET, uri, None, who).await
    }

    pub async fn post(&self, uri: &str, body: Value, who: Who) -> Reply {
        self.req(Method::POST, uri, Some(body), who).await
    }

    pub async fn put(&self, uri: &str, body: Value, who: Who) -> Reply {
        self.req(Method::PUT, uri, Some(body), who).await
    }

    pub async fn delete(&self, uri: &str, who: Who) -> Reply {
        self.req(Method::DELETE, uri, None, who).await
    }

    /// A raw (binary) request; the answer's bytes are returned as well.
    pub async fn raw(
        &self,
        method: Method,
        uri: &str,
        body: Vec<u8>,
        content_type: &str,
        who: Option<Who>,
        extra: &[(&str, &str)],
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        use tower::ServiceExt;
        let mut req = axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("x-real-ip", "10.18.0.2");
        if !content_type.is_empty() {
            req = req.header("content-type", content_type);
        }
        if let Some(w) = who {
            req = req.header("authorization", format!("Bearer {}", self.token(w)));
        }
        for (k, v) in extra {
            req = req.header(*k, *v);
        }
        let res = self
            .app
            .clone()
            .oneshot(req.body(axum::body::Body::from(body)).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = axum::body::to_bytes(res.into_body(), 64 << 20)
            .await
            .unwrap();
        (status, headers, bytes.to_vec())
    }

    /// Uploads an image as the admin; returns the answer.
    pub async fn upload(&self, bytes: Vec<u8>, use_: &str, who: Who) -> (StatusCode, Value) {
        let (status, _, body) = self
            .raw(
                Method::POST,
                &format!("/api/certificate-assets?use={use_}&name=test.png"),
                bytes,
                "image/png",
                Some(who),
                &[],
            )
            .await;
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    /// A published template made from the classic starter.
    pub async fn published_template(&self, teachers_can_issue: bool) -> Uuid {
        let r = self
            .post(
                "/api/certificate-templates/from-starter",
                json!({ "starter": "classic", "name": format!("قالب {}", self.tag), "kind": "completion" }),
                A,
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        let id: Uuid = r.json["id"].as_str().unwrap().parse().unwrap();
        if teachers_can_issue {
            let mut body = r.json.clone();
            body["teachers_can_issue"] = json!(true);
            let s = self
                .put(&format!("/api/certificate-templates/{id}"), body, A)
                .await;
            assert_eq!(s.status, StatusCode::OK, "{}", s.text);
        }
        let p = self
            .post(
                &format!("/api/certificate-templates/{id}/publish"),
                json!({}),
                A,
            )
            .await;
        assert_eq!(p.status, StatusCode::OK, "{}", p.text);
        id
    }

    /// A template whose document is `doc`, created and (optionally) published.
    pub async fn template_with_doc(
        &self,
        doc: Value,
        publish: bool,
        teachers_can_issue: bool,
    ) -> Uuid {
        let r = self
            .post(
                "/api/certificate-templates",
                json!({ "name": format!("قالب {}", self.tag), "kind": "memorization", "doc": doc, "teachers_can_issue": teachers_can_issue }),
                A,
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        let id: Uuid = r.json["id"].as_str().unwrap().parse().unwrap();
        if publish {
            let p = self
                .post(
                    &format!("/api/certificate-templates/{id}/publish"),
                    json!({}),
                    A,
                )
                .await;
            assert_eq!(p.status, StatusCode::OK, "{}", p.text);
        }
        id
    }
}

pub async fn room(pool: &PgPool, teacher: Uuid, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO rooms (id, name, teacher_id, max_students) VALUES ($1, $2, $3, 40)")
        .bind(id)
        .bind(name)
        .bind(teacher)
        .execute(pool)
        .await
        .unwrap();
    id
}

pub async fn set_name(pool: &PgPool, user: Uuid, first: &str, tribe: &str) {
    sqlx::query(
        "UPDATE users SET first_name = $2, second_name = 'سالم', third_name = 'حمد', tribe_name = $3, \
         name = $2 || ' ' || $3 WHERE id = $1",
    )
    .bind(user)
    .bind(first)
    .bind(tribe)
    .execute(pool)
    .await
    .unwrap();
}

/// A minimal valid document: a name block, an achievement block and a QR code.
pub fn simple_doc() -> Value {
    json!({
        "v": 1,
        "page": { "width_mm": 297, "height_mm": 210 },
        "elements": [
            { "id": "name", "type": "text", "x": 20, "y": 60, "w": 257, "h": 30,
              "text": "{{student_full_name}}", "size_pt": 30, "max_lines": 2 },
            { "id": "ach", "type": "text", "x": 20, "y": 100, "w": 257, "h": 20,
              "text": "{{achievement}}", "size_pt": 18 },
            { "id": "qr", "type": "qr", "x": 20, "y": 150, "size": 26 }
        ]
    })
}

/// A flat PNG (deterministic bytes for a given size and colour).
pub fn png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb(rgb));
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// A PNG of noise, different on every call (so it is never deduplicated).
pub fn noise_png(w: u32, h: u32) -> Vec<u8> {
    let seed = Uuid::new_v4().as_u128();
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let v = (seed ^ ((x as u128) << 20 | y as u128)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        image::Rgb([(v >> 8) as u8, (v >> 24) as u8, (v >> 40) as u8])
    });
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// A photographic-like JPEG (smooth gradients and some noise).
pub fn photo_jpeg(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let n = (x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ seed) % 23;
        image::Rgb([
            ((x * 255 / w.max(1)) as u8).wrapping_add(n as u8),
            ((y * 255 / h.max(1)) as u8).wrapping_add(n as u8),
            (((x + y) * 127 / (w + h).max(1)) as u8).wrapping_add(seed as u8),
        ])
    });
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
        .encode_image(&img)
        .unwrap();
    out
}

pub fn uuid(v: &Value) -> Uuid {
    v.as_str()
        .unwrap_or_else(|| panic!("not a uuid: {v}"))
        .parse()
        .unwrap()
}
