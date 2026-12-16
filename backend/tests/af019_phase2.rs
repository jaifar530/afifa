// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019 phase 2: teacher control (study `plans/AF-019-rbac-supervisor.md`,
//! sections 5.1, 9.1-9.3 and the T-SW, T-ESC-1/2, T-INV and T-AUD rows of 11).
//!
//! - T-SW: each of the six teacher switches turns its actions off for the
//!   teacher (`403 permission_disabled`), never for the admin, and leaves the
//!   "still allowed" actions alone; `/api/auth/me` follows the switches.
//! - T-ESC-1/2: nobody raises a role, nobody becomes an admin through the API.
//! - T-INV-1/2: staff invitation and the Google link; the invitation caps.
//! - T-AUD: each audited action writes exactly one row, a refused one none.
//!
//! The switches are global (one `app_settings` table), so every test that
//! turns one or relies on a teacher action behind one holds [`switch_lock`]
//! and resets them to the defaults before and after, even when it fails.
//! Needs `TEST_DATABASE_URL`; without it the database part is skipped.

mod common;

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::OnceLock;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use futures_util::FutureExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

// ------------------------------------------------------------------ fixture

fn switch_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn reset_switches(pool: &PgPool) {
    sqlx::query("DELETE FROM app_settings WHERE key LIKE 'role.%'")
        .execute(pool)
        .await
        .unwrap();
}

/// Runs `f` holding the switch lock, with every switch at its default before
/// and after (also when `f` panics).
async fn with_switches<F, Fut>(pool: &PgPool, f: F)
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = ()>,
{
    let _guard = switch_lock().lock().await;
    reset_switches(pool).await;
    let outcome = AssertUnwindSafe(f()).catch_unwind().await;
    reset_switches(pool).await;
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    admin: Uuid,
}

impl Fx {
    async fn new() -> Option<Fx> {
        Fx::with_config(default_config()).await
    }

    async fn with_config(cfg: maqraa::config::AppConfig) -> Option<Fx> {
        let pool = test_pool().await?;
        let app = app(state_with_google(pool.clone(), cfg.clone()));
        let (admin, _) = insert_password_user(&pool, "admin", PW).await;
        Some(Fx {
            pool,
            cfg,
            app,
            admin,
        })
    }

    fn token(&self, id: Uuid) -> String {
        // The role in the token is never used for a decision (phase 0, S8).
        format!(
            "Bearer {}",
            maqraa::auth::jwt::create_token(id, "student", &self.cfg.jwt_secret).unwrap()
        )
    }

    async fn call(&self, who: Uuid, method: Method, uri: &str, body: Option<Value>) -> Reply {
        let auth = self.token(who);
        call(
            &self.app,
            method,
            uri,
            body,
            &[("authorization", &auth), ("x-real-ip", "10.20.30.40")],
        )
        .await
    }

    async fn get(&self, who: Uuid, uri: &str) -> Reply {
        self.call(who, Method::GET, uri, None).await
    }

    async fn post(&self, who: Uuid, uri: &str, body: Value) -> Reply {
        self.call(who, Method::POST, uri, Some(body)).await
    }

    async fn put(&self, who: Uuid, uri: &str, body: Value) -> Reply {
        self.call(who, Method::PUT, uri, Some(body)).await
    }

    async fn delete(&self, who: Uuid, uri: &str) -> Reply {
        self.call(who, Method::DELETE, uri, None).await
    }

    async fn user(&self, role: &str) -> Uuid {
        insert_password_user(&self.pool, role, PW).await.0
    }

    async fn switch(&self, key: &str, enabled: bool) {
        let r = self
            .put(
                self.admin,
                "/api/admin/role-settings",
                json!({ "key": key, "enabled": enabled }),
            )
            .await;
        assert_eq!(
            r.status,
            StatusCode::OK,
            "switch {key}={enabled}: {}",
            r.text
        );
    }

    async fn permissions(&self, who: Uuid) -> Vec<String> {
        let r = self.get(who, "/api/auth/me").await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    }

    async fn role_of(&self, id: Uuid) -> String {
        sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

async fn room(pool: &PgPool, teacher: Uuid, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO rooms (id, name, teacher_id, max_students) VALUES ($1, $2, $3, 20)")
        .bind(id)
        .bind(name)
        .bind(teacher)
        .execute(pool)
        .await
        .unwrap();
    id
}

async fn enrol(pool: &PgPool, room: Uuid, student: Uuid, status: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(room)
    .bind(student)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A planned session `hours` from now.
async fn planned(pool: &PgPool, room: Uuid, hours: i64, group: Option<Uuid>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status, recurrence_group_id) \
         VALUES ($1, now() + make_interval(hours => $2::int), 60, 'scheduled', $3) RETURNING id",
    )
    .bind(room)
    .bind(hours as i32)
    .bind(group)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn schedule(pool: &PgPool, room: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO schedules (room_id, day_of_week, start_time_minutes) VALUES ($1, 2, 540) RETURNING id",
    )
    .bind(room)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn share_link(
    pool: &PgPool,
    target_type: &str,
    room: Uuid,
    by: Uuid,
    email: Option<&str>,
) -> (Uuid, String) {
    let token = format!("p2{}", Uuid::new_v4().simple());
    let id = sqlx::query_scalar(
        "INSERT INTO share_links (token, target_type, target_id, created_by, email_bound, auto_approve) \
         VALUES ($1, $2, $3, $4, $5, true) RETURNING id",
    )
    .bind(&token)
    .bind(target_type)
    .bind(room)
    .bind(by)
    .bind(email)
    .fetch_one(pool)
    .await
    .unwrap();
    (id, token)
}

fn soon(hours: i64) -> String {
    (Utc::now() + Duration::hours(hours)).to_rfc3339()
}

/// The refusal code: `code`, or `error` for the bodies that only have that.
fn code(r: &Reply) -> String {
    r.json
        .get("code")
        .or_else(|| r.json.get("error"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

#[track_caller]
fn assert_disabled(r: &Reply, what: &str) {
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{what}: {}", r.text);
    assert_eq!(code(r), "permission_disabled", "{what}: {}", r.text);
}

#[track_caller]
fn assert_ok(r: &Reply, what: &str) {
    assert!(r.status.is_success(), "{what}: {} {}", r.status, r.text);
}

// ------------------------------------------------------------------ T-SW

/// The switch screen's API: nine switches with their defaults, admin only,
/// unknown keys refused. The AF-020 settings and `/api/config` never carry
/// a `role.*` key.
#[tokio::test]
async fn t_sw_role_settings_api() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, || async {
        let r = f.get(f.admin, "/api/admin/role-settings").await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let keys: Vec<(String, bool, bool)> = r.json["switches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| {
                (
                    s["key"].as_str().unwrap().to_string(),
                    s["enabled"].as_bool().unwrap(),
                    s["default"].as_bool().unwrap(),
                )
            })
            .collect();
        let want = [
            "teacher_create_rooms",
            "teacher_public_rooms",
            "teacher_invite_students",
            "teacher_manage_enrollments",
            "teacher_manage_sessions",
            "teacher_archive_rooms",
            "supervisor_manage",
            // AF-024 phase B.
            "teacher_change_series_time",
            "teacher_change_place",
            // AF-024 phase D.
            "supervisor_edit_attendance",
            // AF-047.
            "supervisor_issue_certificates",
            "teacher_issue_certificates",
        ];
        assert_eq!(
            keys.iter().map(|k| k.0.as_str()).collect::<Vec<_>>(),
            want.to_vec()
        );
        // Each at its default; AF-024's series-time switch and AF-047's
        // teacher issuing are the only ones off by default.
        let off = ["teacher_change_series_time", "teacher_issue_certificates"];
        assert!(
            keys.iter().all(|k| k.1 == k.2 && k.2 == !off.contains(&k.0.as_str())),
            "defaults: {keys:?}"
        );
        assert!(
            !r.text.contains("teacher_self_signup"),
            "no sign-up switch (AF-022)"
        );

        // Unknown key, missing field.
        let r = f
            .put(
                f.admin,
                "/api/admin/role-settings",
                json!({ "key": "teacher_self_signup", "enabled": true }),
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
        assert_eq!(code(&r), "unknown_key");
        let r = f
            .put(
                f.admin,
                "/api/admin/role-settings",
                json!({ "key": "role.teacher_create_rooms", "enabled": false }),
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);

        // Off, then the answer and the table say so.
        f.switch("teacher_archive_rooms", false).await;
        let r = f.get(f.admin, "/api/admin/role-settings").await;
        let s = r.json["switches"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["key"] == json!("teacher_archive_rooms"))
            .unwrap()
            .clone();
        assert_eq!(s["enabled"], json!(false));
        assert_eq!(s["default"], json!(true));
        let stored: Value = sqlx::query_scalar(
            "SELECT value FROM app_settings WHERE key = 'role.teacher_archive_rooms'",
        )
        .fetch_one(&f.pool)
        .await
        .unwrap();
        assert_eq!(stored, json!(false));

        // The AF-020 settings neither return nor accept role keys.
        let r = f.get(f.admin, "/api/admin/settings").await;
        assert_eq!(r.status, StatusCode::OK);
        assert!(
            !r.text.contains("teacher_") && !r.text.contains("role."),
            "{}",
            r.text
        );
        let r = f
            .put(
                f.admin,
                "/api/admin/settings",
                json!({ "teacher_archive_rooms": true, "role.teacher_archive_rooms": true }),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert!(
            !r.text.contains("teacher_") && !r.text.contains("role."),
            "{}",
            r.text
        );
        let stored: Value = sqlx::query_scalar(
            "SELECT value FROM app_settings WHERE key = 'role.teacher_archive_rooms'",
        )
        .fetch_one(&f.pool)
        .await
        .unwrap();
        assert_eq!(
            stored,
            json!(false),
            "the AF-020 endpoint must not write a role switch"
        );
        let r = call(&f.app, Method::GET, "/api/config", None, &[]).await;
        assert!(
            !r.text.contains("teacher_") && !r.text.contains("role."),
            "{}",
            r.text
        );
    })
    .await;
}

/// `teacher_create_rooms`: no halaqah, also not the one made behind "new
/// session" or an instant session when she has none.
#[tokio::test]
async fn t_sw_teacher_create_rooms() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, || async {
        let t = f.user("teacher").await;
        let empty = f.user("teacher").await; // no halaqah at all
        f.switch("teacher_create_rooms", false).await;

        assert_disabled(
            &f.post(t, "/api/rooms", json!({ "name": "Off" })).await,
            "create room",
        );
        assert_disabled(
            &f.post(t, "/api/sessions", json!({ "scheduled_at": soon(30) }))
                .await,
            "session without a halaqah",
        );
        assert_disabled(
            &f.post(empty, "/api/sessions/instant", json!({})).await,
            "instant, no halaqah",
        );
        assert_disabled(
            &f.post(t, "/api/sessions/instant", json!({ "create_new": true }))
                .await,
            "instant, new halaqah",
        );
        let rooms: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM rooms WHERE teacher_id IN ($1, $2)")
                .bind(t)
                .bind(empty)
                .fetch_one(&f.pool)
                .await
                .unwrap();
        assert_eq!(rooms, 0, "nothing was created");

        // The admin is never gated.
        assert_ok(
            &f.post(
                f.admin,
                "/api/rooms",
                json!({ "name": "By admin", "teacher_id": t }),
            )
            .await,
            "admin",
        );

        let perms = f.permissions(t).await;
        assert!(
            !perms.contains(&"room_create".into()) && !perms.contains(&"session_auto_room".into()),
            "{perms:?}"
        );
        assert!(perms.contains(&"room_edit".into()), "{perms:?}");
        // The sign-in answer carries the same list (Google, the teacher's way in).
        let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
            .bind(empty)
            .fetch_one(&f.pool)
            .await
            .unwrap();
        let cred = format!("sub-{}|{email}|Empty Teacher", Uuid::new_v4().simple());
        let r = post(
            &f.app,
            "/api/auth/google",
            json!({ "credential": cred }),
            "10.9.2.1",
        )
        .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let signed_in: Vec<&str> = r.json["user"]["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(!signed_in.contains(&"room_create"), "{signed_in:?}");

        f.switch("teacher_create_rooms", true).await;
        assert_ok(
            &f.post(t, "/api/rooms", json!({ "name": "On again" })).await,
            "create room, on",
        );
        assert_ok(
            &f.post(t, "/api/sessions", json!({ "scheduled_at": soon(30) }))
                .await,
            "session, on",
        );
        assert!(f.permissions(t).await.contains(&"room_create".into()));
    })
    .await;
}

/// `teacher_public_rooms`: no new public halaqah, no private one made public;
/// private halaqat and existing public ones are untouched.
#[tokio::test]
async fn t_sw_teacher_public_rooms() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, || async {
        let t = f.user("teacher").await;
        let private = room(&f.pool, t, "Private").await;
        let public = room(&f.pool, t, "Public").await;
        sqlx::query("UPDATE rooms SET is_public = true WHERE id = $1")
            .bind(public)
            .execute(&f.pool)
            .await
            .unwrap();
        f.switch("teacher_public_rooms", false).await;

        assert_disabled(
            &f.post(t, "/api/rooms", json!({ "name": "P", "is_public": true }))
                .await,
            "create public",
        );
        assert_disabled(
            &f.put(
                t,
                &format!("/api/rooms/{private}"),
                json!({ "is_public": true }),
            )
            .await,
            "make public",
        );
        // Still allowed: a private halaqah, editing, an existing public one.
        assert_ok(
            &f.post(
                t,
                "/api/rooms",
                json!({ "name": "Private two", "is_public": false }),
            )
            .await,
            "private",
        );
        assert_ok(
            &f.put(
                t,
                &format!("/api/rooms/{private}"),
                json!({ "name": "Renamed" }),
            )
            .await,
            "edit private",
        );
        assert_ok(
            &f.put(
                t,
                &format!("/api/rooms/{public}"),
                json!({ "name": "Still public", "is_public": true }),
            )
            .await,
            "edit an existing public halaqah",
        );
        // The admin is never gated.
        assert_ok(
            &f.post(
                f.admin,
                "/api/rooms",
                json!({ "name": "Admin public", "teacher_id": t, "is_public": true }),
            )
            .await,
            "admin create public",
        );
        assert!(!f.permissions(t).await.contains(&"room_make_public".into()));

        f.switch("teacher_public_rooms", true).await;
        assert_ok(
            &f.put(
                t,
                &format!("/api/rooms/{private}"),
                json!({ "is_public": true }),
            )
            .await,
            "make public, on",
        );
        assert!(f.permissions(t).await.contains(&"room_make_public".into()));
    })
    .await;
}

/// `teacher_invite_students`: no links, no token, no invitation e-mails or
/// resends. A link already handed out still lets a student in; the admin may
/// still create and revoke links.
#[tokio::test]
async fn t_sw_teacher_invite_students() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, || async {
        let t = f.user("teacher").await;
        let other = f.user("teacher").await;
        let r = room(&f.pool, t, "Invites").await;
        // Joining by link needs a public, open halaqah (unchanged rule).
        sqlx::query("UPDATE rooms SET is_public = true WHERE id = $1")
            .bind(r)
            .execute(&f.pool)
            .await
            .unwrap();
        let (link_id, token) = share_link(&f.pool, "halaqah", r, t, None).await;
        let (invite_id, _) = share_link(&f.pool, "invite", r, t, Some("someone@example.com")).await;
        f.switch("teacher_invite_students", false).await;

        let halaqah_link = json!({ "target_type": "halaqah", "target_id": r });
        assert_disabled(
            &f.post(t, "/api/share-links", halaqah_link.clone()).await,
            "create link",
        );
        assert_disabled(&f.get(t, "/api/share-links").await, "list links (tokens)");
        assert_disabled(
            &f.delete(t, &format!("/api/share-links/{link_id}")).await,
            "revoke own link",
        );
        assert_disabled(
            &f.post(
                t,
                &format!("/api/rooms/{r}/invites"),
                json!({ "emails": ["new@example.com"] }),
            )
            .await,
            "invitation e-mails",
        );
        assert_disabled(
            &f.post(
                t,
                &format!("/api/share-links/{invite_id}/resend"),
                json!({}),
            )
            .await,
            "resend",
        );
        // Another teacher learns nothing about the switch.
        let r2 = f
            .post(
                other,
                &format!("/api/rooms/{r}/invites"),
                json!({ "emails": ["x@example.com"] }),
            )
            .await;
        assert_eq!(r2.status, StatusCode::FORBIDDEN);
        assert_ne!(code(&r2), "permission_disabled", "{}", r2.text);

        // The halaqah page no longer gives her the token; the admin still sees it.
        let page = f.get(t, &format!("/api/rooms/{r}")).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.text);
        assert_eq!(page.json["share_token"], Value::Null, "{}", page.text);
        assert!(!page.text.contains(&token));
        let page = f.get(f.admin, &format!("/api/rooms/{r}")).await;
        assert_eq!(page.json["share_token"], json!(token));

        // An instant session in her halaqah still starts, without a token.
        let inst = f
            .post(t, "/api/sessions/instant", json!({ "room_id": r }))
            .await;
        assert_ok(&inst, "instant session");
        assert_eq!(inst.json["share_token"], Value::Null, "{}", inst.text);

        // A link already handed out keeps working for a student.
        let st = f.user("student").await;
        let joined = f
            .post(st, &format!("/api/share-links/{token}/accept"), json!({}))
            .await;
        assert_ok(&joined, "student joins by an existing link");
        let status: String = sqlx::query_scalar(
            "SELECT status FROM enrollments WHERE room_id = $1 AND student_id = $2",
        )
        .bind(r)
        .bind(st)
        .fetch_one(&f.pool)
        .await
        .unwrap();
        assert_eq!(status, "pending", "the halaqah asks for approval");

        // The admin is never gated.
        assert_ok(
            &f.post(f.admin, "/api/share-links", halaqah_link.clone())
                .await,
            "admin creates a link",
        );
        assert_ok(
            &f.delete(f.admin, &format!("/api/share-links/{link_id}"))
                .await,
            "admin revokes",
        );
        assert_ok(
            &f.post(
                f.admin,
                &format!("/api/rooms/{r}/invites"),
                json!({ "emails": ["adm@example.com"] }),
            )
            .await,
            "admin invites",
        );
        assert!(!f.permissions(t).await.contains(&"invite".into()));

        f.switch("teacher_invite_students", true).await;
        assert_ok(
            &f.post(t, "/api/share-links", halaqah_link).await,
            "create link, on",
        );
        assert_ok(&f.get(t, "/api/share-links").await, "list, on");
        assert!(f.permissions(t).await.contains(&"invite".into()));
    })
    .await;
}

/// `teacher_manage_enrollments`: she still sees the requests and the list,
/// but cannot approve, reject or remove.
#[tokio::test]
async fn t_sw_teacher_manage_enrollments() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, || async {
        let t = f.user("teacher").await;
        let other = f.user("teacher").await;
        let r = room(&f.pool, t, "Requests").await;
        let p1 = enrol(&f.pool, r, f.user("student").await, "pending").await;
        let p2 = enrol(&f.pool, r, f.user("student").await, "pending").await;
        let a1 = enrol(&f.pool, r, f.user("student").await, "approved").await;
        f.switch("teacher_manage_enrollments", false).await;

        assert_disabled(
            &f.put(
                t,
                &format!("/api/rooms/{r}/enrollments/{p1}/approve"),
                json!({}),
            )
            .await,
            "approve",
        );
        assert_disabled(
            &f.put(
                t,
                &format!("/api/rooms/{r}/enrollments/{p1}/reject"),
                json!({}),
            )
            .await,
            "reject",
        );
        assert_disabled(
            &f.delete(t, &format!("/api/rooms/{r}/enrollments/{a1}"))
                .await,
            "remove",
        );
        let r2 = f
            .put(
                other,
                &format!("/api/rooms/{r}/enrollments/{p1}/approve"),
                json!({}),
            )
            .await;
        assert_eq!(r2.status, StatusCode::FORBIDDEN);
        assert_ne!(code(&r2), "permission_disabled");

        // Still readable.
        let pending = f
            .get(t, &format!("/api/rooms/{r}/enrollments/pending"))
            .await;
        assert_eq!(pending.status, StatusCode::OK, "{}", pending.text);
        assert_eq!(
            pending.json.as_array().unwrap().len(),
            2,
            "{}",
            pending.text
        );
        assert_eq!(
            f.get(t, &format!("/api/rooms/{r}/enrollments"))
                .await
                .status,
            StatusCode::OK
        );

        assert_ok(
            &f.put(
                f.admin,
                &format!("/api/rooms/{r}/enrollments/{p1}/approve"),
                json!({}),
            )
            .await,
            "admin approves",
        );
        assert!(!f
            .permissions(t)
            .await
            .contains(&"enrollments_manage".into()));
        assert!(f.permissions(t).await.contains(&"enrollments_view".into()));

        f.switch("teacher_manage_enrollments", true).await;
        assert_ok(
            &f.put(
                t,
                &format!("/api/rooms/{r}/enrollments/{p2}/reject"),
                json!({}),
            )
            .await,
            "reject, on",
        );
        assert!(f
            .permissions(t)
            .await
            .contains(&"enrollments_manage".into()));
    })
    .await;
}

/// `teacher_manage_sessions`: no creating, moving or deleting sessions and
/// schedules; she still starts and ends a planned session and starts an
/// instant session in an existing halaqah.
#[tokio::test]
async fn t_sw_teacher_manage_sessions() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, || async {
        let t = f.user("teacher").await;
        let r = room(&f.pool, t, "Sessions").await;
        let s1 = planned(&f.pool, r, 48, None).await;
        let s2 = planned(&f.pool, r, 72, None).await;
        let group = Uuid::new_v4();
        planned(&f.pool, r, 96, Some(group)).await;
        planned(&f.pool, r, 120, Some(group)).await;
        let sc = schedule(&f.pool, r).await;
        f.switch("teacher_manage_sessions", false).await;

        assert_disabled(
            &f.post(
                t,
                "/api/sessions",
                json!({ "room_id": r, "scheduled_at": soon(200) }),
            )
            .await,
            "create",
        );
        assert_disabled(
            &f.post(t, "/api/sessions", json!({ "scheduled_at": soon(200) }))
                .await,
            "create, no halaqah",
        );
        assert_disabled(
            &f.put(
                t,
                &format!("/api/sessions/{s1}"),
                json!({ "scheduled_at": soon(50) }),
            )
            .await,
            "move",
        );
        assert_disabled(
            &f.put(
                t,
                &format!("/api/sessions/{s1}"),
                json!({ "title": "New title" }),
            )
            .await,
            "edit",
        );
        assert_disabled(
            &f.put(
                t,
                &format!("/api/sessions/{s1}"),
                json!({ "status": "cancelled" }),
            )
            .await,
            "cancel",
        );
        assert_disabled(&f.delete(t, &format!("/api/sessions/{s2}")).await, "delete");
        assert_disabled(
            &f.delete(t, &format!("/api/sessions/group/{group}")).await,
            "delete series",
        );
        assert_disabled(
            &f.put(
                t,
                &format!("/api/sessions/{s1}/venue"),
                json!({ "venue": null }),
            )
            .await,
            "venue",
        );
        let new_schedule = json!({ "room_id": r, "day_of_week": 1, "start_time_minutes": 600 });
        assert_disabled(
            &f.post(t, "/api/schedules", new_schedule.clone()).await,
            "schedule",
        );
        assert_disabled(
            &f.post(
                t,
                "/api/schedules/batch",
                json!({ "room_id": r, "slots": [{ "day_of_week": 3, "start_time_minutes": 600 }] }),
            )
            .await,
            "schedule batch",
        );
        assert_disabled(
            &f.put(t, &format!("/api/schedules/{sc}"), json!({ "title": "x" }))
                .await,
            "edit schedule",
        );
        assert_disabled(
            &f.post(
                t,
                "/api/schedules/generate",
                json!({ "room_id": r, "weeks": 1 }),
            )
            .await,
            "generate",
        );
        assert_disabled(
            &f.delete(t, &format!("/api/schedules/{sc}")).await,
            "delete schedule",
        );
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE room_id = $1")
            .bind(r)
            .fetch_one(&f.pool)
            .await
            .unwrap();
        assert_eq!(left, 4, "nothing created or deleted");

        // Still allowed: start and end the planned session, an instant
        // session in her existing halaqah.
        let started = f
            .put(
                t,
                &format!("/api/sessions/{s1}"),
                json!({ "status": "in_progress" }),
            )
            .await;
        assert_eq!(started.status, StatusCode::OK, "start: {}", started.text);
        let ended = f
            .put(
                t,
                &format!("/api/sessions/{s1}"),
                json!({ "status": "completed" }),
            )
            .await;
        assert_eq!(ended.status, StatusCode::OK, "end: {}", ended.text);
        assert_ok(
            &f.post(t, "/api/sessions/instant", json!({ "room_id": r }))
                .await,
            "instant in her halaqah",
        );

        // The admin is never gated.
        assert_ok(
            &f.put(
                f.admin,
                &format!("/api/sessions/{s2}"),
                json!({ "scheduled_at": soon(80) }),
            )
            .await,
            "admin moves",
        );
        assert_ok(
            &f.post(f.admin, "/api/schedules", new_schedule.clone())
                .await,
            "admin schedules",
        );
        assert_ok(
            &f.delete(f.admin, &format!("/api/sessions/group/{group}"))
                .await,
            "admin deletes series",
        );
        let perms = f.permissions(t).await;
        assert!(
            !perms.contains(&"sessions_manage".into())
                && !perms.contains(&"session_auto_room".into()),
            "{perms:?}"
        );
        assert!(
            perms.contains(&"session_run".into()) && perms.contains(&"session_instant".into()),
            "{perms:?}"
        );

        f.switch("teacher_manage_sessions", true).await;
        assert_ok(
            &f.post(
                t,
                "/api/sessions",
                json!({ "room_id": r, "scheduled_at": soon(300) }),
            )
            .await,
            "create, on",
        );
        assert_ok(
            &f.delete(t, &format!("/api/schedules/{sc}")).await,
            "delete schedule, on",
        );
        assert!(f.permissions(t).await.contains(&"sessions_manage".into()));
    })
    .await;
}

/// `teacher_archive_rooms`: archive and restore are refused.
#[tokio::test]
async fn t_sw_teacher_archive_rooms() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, || async {
        let t = f.user("teacher").await;
        let active = room(&f.pool, t, "Active").await;
        let archived = room(&f.pool, t, "Archived").await;
        sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1")
            .bind(archived)
            .execute(&f.pool)
            .await
            .unwrap();
        f.switch("teacher_archive_rooms", false).await;

        assert_disabled(
            &f.delete(t, &format!("/api/rooms/{active}")).await,
            "archive",
        );
        assert_disabled(
            &f.put(
                t,
                &format!("/api/rooms/{archived}"),
                json!({ "is_active": true }),
            )
            .await,
            "restore",
        );
        // Editing is not archiving.
        assert_ok(
            &f.put(
                t,
                &format!("/api/rooms/{active}"),
                json!({ "name": "Kept" }),
            )
            .await,
            "edit",
        );
        let still: bool = sqlx::query_scalar("SELECT is_active FROM rooms WHERE id = $1")
            .bind(active)
            .fetch_one(&f.pool)
            .await
            .unwrap();
        assert!(still);

        assert_ok(
            &f.put(
                f.admin,
                &format!("/api/rooms/{archived}"),
                json!({ "is_active": true }),
            )
            .await,
            "admin restores",
        );
        assert!(!f.permissions(t).await.contains(&"room_archive".into()));

        f.switch("teacher_archive_rooms", true).await;
        assert_ok(
            &f.delete(t, &format!("/api/rooms/{active}")).await,
            "archive, on",
        );
        assert!(f.permissions(t).await.contains(&"room_archive".into()));
    })
    .await;
}

// ------------------------------------------------------------------ T-ESC-1

/// Nobody changes her own role or anyone's but the admin, and the admin not
/// her own; `role` in profile bodies is ignored; `PUT /api/users/{id}` no
/// longer changes roles.
#[tokio::test]
async fn t_esc_1_no_self_promotion() {
    let Some(f) = Fx::new().await else { return };
    let t = f.user("teacher").await;
    let st = f.user("student").await;
    let st2 = f.user("student").await;

    for (who, target) in [(t, t), (t, st), (st, st), (st, t)] {
        for role in ["teacher", "student", "admin"] {
            let r = f
                .put(
                    who,
                    &format!("/api/admin/users/{target}/role"),
                    json!({ "role": role }),
                )
                .await;
            assert_eq!(
                r.status,
                StatusCode::FORBIDDEN,
                "{who} -> {target} as {role}: {}",
                r.text
            );
        }
    }
    let r = f
        .put(
            f.admin,
            &format!("/api/admin/users/{}/role", f.admin),
            json!({ "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "own_role");
    assert_eq!(f.role_of(t).await, "teacher");
    assert_eq!(f.role_of(st).await, "student");
    assert_eq!(f.role_of(f.admin).await, "admin");

    // `role` in the body of the profile endpoints is ignored.
    let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(st)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f
        .put(
            st,
            "/api/auth/me",
            json!({ "name": "Student Name", "email": email, "role": "admin" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["role"], json!("student"));
    let r = f
        .put(
            st,
            "/api/auth/profile",
            json!({ "name": "Student Name", "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let _ = f
        .put(st, "/api/profile", json!({ "gender": "female", "country": "OM", "phone": "+96891234567", "role": "admin" }))
        .await;
    let _ = f
        .put(
            st,
            "/api/profile/name",
            json!({ "first_name": "فاطمة", "second_name": "محمد", "third_name": "علي", "tribe_name": "البلوشي", "role": "admin" }),
        )
        .await;
    let r = f
        .put(
            t,
            "/api/auth/profile",
            json!({ "name": "Teacher Name", "role": "admin" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.role_of(st).await, "student");
    assert_eq!(f.role_of(t).await, "teacher");

    // `PUT /api/users/{id}`: the same role is ignored (old forms send the
    // whole object), a different one is refused.
    let r = f
        .put(
            f.admin,
            &format!("/api/users/{st2}"),
            json!({ "name": "Kept Role", "role": "student" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f
        .put(
            f.admin,
            &format!("/api/users/{st2}"),
            json!({ "name": "Changed Role", "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(code(&r), "use_role_endpoint");
    let r = f
        .put(
            f.admin,
            &format!("/api/users/{st2}"),
            json!({ "role": "admin" }),
        )
        .await;
    // "Nobody becomes an admin through the API" keeps its AF-012 answer.
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(f.role_of(st2).await, "student");
    let name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(st2)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(name, "Kept Role", "a refused edit changes nothing");

    // The role endpoint: the only writer, with the phase-0 guards.
    let r = f
        .put(
            f.admin,
            &format!("/api/admin/users/{st2}/role"),
            json!({ "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["role"], json!("teacher"));
    assert_eq!(f.role_of(st2).await, "teacher");
    let r = f
        .put(
            f.admin,
            &format!("/api/admin/users/{st2}/role"),
            json!({ "role": "teacher" }),
        )
        .await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "the same role is not a change: {}",
        r.text
    );
    let r = f
        .put(
            f.admin,
            &format!("/api/admin/users/{st2}/role"),
            // An unknown role. (It was "supervisor" until phase 4 made it a
            // real role; af019_phase4.rs covers changes to and from it.)
            json!({ "role": "moderator" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(code(&r), "invalid_role");
    let r = f
        .put(
            f.admin,
            &format!("/api/admin/users/{}/role", Uuid::new_v4()),
            json!({ "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
}

// ------------------------------------------------------------------ T-ESC-2

/// Nobody becomes an admin through the API; the new admin endpoints refuse
/// everyone else.
#[tokio::test]
async fn t_esc_2_no_admin_through_the_api() {
    let Some(f) = Fx::new().await else { return };
    let t = f.user("teacher").await;
    let st = f.user("student").await;

    let r = f
        .post(
            f.admin,
            "/api/admin/staff",
            json!({ "email": unique_email("would-be-admin"), "name": "Would Be", "role": "admin" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    // Phase 4 made "supervisor" a staff role (af019_phase4.rs invites one);
    // "moderator" stands in for an unknown role.
    for role in ["student", "moderator", "owner", ""] {
        let r = f
            .post(
                f.admin,
                "/api/admin/staff",
                json!({ "email": unique_email("staff"), "name": "Staff Name", "role": role }),
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{role}: {}", r.text);
        assert_eq!(code(&r), "invalid_role");
    }
    for target in [t, st] {
        let r = f
            .put(
                f.admin,
                &format!("/api/admin/users/{target}/role"),
                json!({ "role": "admin" }),
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
        assert_eq!(code(&r), "admin_role_locked");
        assert_ne!(f.role_of(target).await, "admin");
    }
    let (a2, _) = insert_password_user(&f.pool, "admin", PW).await;
    let r = f
        .put(
            f.admin,
            &format!("/api/admin/users/{a2}/role"),
            json!({ "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "admin_role_locked");
    let admins_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'admin'")
        .fetch_one(&f.pool)
        .await
        .unwrap();

    for who in [t, st] {
        let r = f
            .post(
                who,
                "/api/admin/staff",
                json!({ "email": unique_email("x"), "name": "Staff Name", "role": "teacher" }),
            )
            .await;
        assert_eq!(
            r.status,
            StatusCode::FORBIDDEN,
            "staff as {who}: {}",
            r.text
        );
        assert_eq!(
            f.get(who, "/api/admin/role-settings").await.status,
            StatusCode::FORBIDDEN
        );
        let r = f
            .put(
                who,
                "/api/admin/role-settings",
                json!({ "key": "teacher_create_rooms", "enabled": false }),
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
        assert_eq!(
            f.get(who, "/api/admin/audit-log").await.status,
            StatusCode::FORBIDDEN
        );
    }
    let stored: Option<Value> =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'role.teacher_create_rooms' AND updated_by IN ($1, $2)")
            .bind(t)
            .bind(st)
            .fetch_optional(&f.pool)
            .await
            .unwrap();
    assert_eq!(stored, None, "a refused switch change writes nothing");
    let admins_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'admin'")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(admins_before, admins_after);
}

// ------------------------------------------------------------------ T-INV

/// The staff invitation creates a teacher with no password; only a Google
/// sign-in with the same (verified) e-mail links it, once.
#[tokio::test]
async fn t_inv_1_invited_account_is_linked_only_by_its_own_google_address() {
    let Some(f) = Fx::new().await else { return };
    let email = unique_email("invited");
    let r = f
        .post(
            f.admin,
            "/api/admin/staff",
            json!({ "email": email.to_uppercase(), "name": "Invited Teacher", "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(
        r.json["email_sent"],
        json!(false),
        "mail is off in the test config: {}",
        r.text
    );
    assert_eq!(
        r.json["sign_in_url"],
        json!(format!(
            "{}/login",
            f.cfg.app_base_url.trim_end_matches('/')
        ))
    );
    assert_eq!(r.json["user"]["role"], json!("teacher"));
    assert_eq!(
        r.json["user"]["email"],
        json!(email),
        "stored in lower case"
    );
    assert_eq!(r.json["user"]["never_signed_in"], json!(true));
    let id: Uuid = r.json["user"]["id"].as_str().unwrap().parse().unwrap();
    let (has_pw, sub): (bool, Option<String>) =
        sqlx::query_as("SELECT password_hash IS NOT NULL, google_sub FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert!(!has_pw && sub.is_none());

    // The users list marks her until she signs in.
    let list = f
        .get(f.admin, &format!("/api/users?search={}", email))
        .await;
    assert_eq!(
        list.json["items"][0]["never_signed_in"],
        json!(true),
        "{}",
        list.text
    );

    // Inviting the same address again: 409 with who she is.
    let r = f
        .post(
            f.admin,
            "/api/admin/staff",
            json!({ "email": email, "name": "Again", "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "email_exists");
    assert_eq!(r.json["id"], json!(id.to_string()));
    assert_eq!(r.json["role"], json!("teacher"));
    let st = f.user("student").await;
    let st_email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(st)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f
        .post(
            f.admin,
            "/api/admin/staff",
            json!({ "email": st_email, "name": "Promote Me", "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.json["id"], json!(st.to_string()));
    assert_eq!(r.json["role"], json!("student"));
    assert_eq!(
        f.role_of(st).await,
        "student",
        "an existing account is not changed by an invitation"
    );

    // A different Google address does not link: without a role it is asked
    // for; as a student it is a separate account.
    let other = unique_email("other");
    let r = post(
        &f.app,
        "/api/auth/google",
        json!({ "credential": format!("sub-o-{}|{other}|Other", Uuid::new_v4().simple()) }),
        "10.9.3.1",
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.error(), "role_required");
    let r = post(
        &f.app,
        "/api/auth/google",
        json!({ "credential": format!("sub-o2-{}|{other}|Other", Uuid::new_v4().simple()), "role": "student" }),
        "10.9.3.1",
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_ne!(r.json["user"]["id"], json!(id.to_string()));
    let sub: Option<String> = sqlx::query_scalar("SELECT google_sub FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert!(sub.is_none(), "the invited account is still unlinked");

    // Her own address links it and she is a teacher.
    let sub1 = format!("sub-inv-{}", Uuid::new_v4().simple());
    let r = post(
        &f.app,
        "/api/auth/google",
        json!({ "credential": format!("{sub1}|{email}|Invited Teacher") }),
        "10.9.3.2",
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["id"], json!(id.to_string()));
    assert_eq!(r.json["user"]["role"], json!("teacher"));
    let list = f
        .get(f.admin, &format!("/api/users?search={}", email))
        .await;
    assert_eq!(
        list.json["items"][0]["never_signed_in"],
        json!(false),
        "{}",
        list.text
    );

    // A second Google account with the same address cannot relink it.
    let r = post(
        &f.app,
        "/api/auth/google",
        json!({ "credential": format!("sub-inv2-{}|{email}|Someone Else", Uuid::new_v4().simple()) }),
        "10.9.3.3",
    )
    .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "account_linked_elsewhere");
    let sub: Option<String> = sqlx::query_scalar("SELECT google_sub FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(sub.as_deref(), Some(sub1.as_str()));
}

/// With mail configured, the invitation e-mail is queued (security class:
/// always sent) and the answer says so.
#[tokio::test]
async fn t_inv_1_invitation_email_when_mail_is_on() {
    let mut cfg = default_config();
    cfg.notifications_enabled = true;
    let Some(f) = Fx::with_config(cfg).await else {
        return;
    };
    let email = unique_email("mailed");
    let r = f
        .post(
            f.admin,
            "/api/admin/staff",
            json!({ "email": email, "name": "Mailed Teacher", "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["email_sent"], json!(true));
    let (subject, body): (String, String) = sqlx::query_as(
        "SELECT subject, body_text FROM notifications WHERE template_key = 'staff_invite' AND recipient_email = $1",
    )
    .bind(&email)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(!subject.is_empty());
    assert!(body.contains("/login"), "{body}");
}

/// The phase-0 invitation caps still hold (S6), at the e-mail addendum's
/// numbers. Mail is configured: only e-mails actually sent count.
#[tokio::test]
async fn t_inv_2_invitation_caps_still_hold() {
    let Some(f) = Fx::with_config(mail_on()).await else { return };
    with_switches(&f.pool, || async {
        let t = f.user("teacher").await;
        let r = room(&f.pool, t, "Caps").await;
        let uri = format!("/api/rooms/{r}/invites");
        let many: Vec<String> = (0..31).map(|i| format!("p2cap{i}-{}@example.com", Uuid::new_v4().simple())).collect();
        let res = f.post(t, &uri, json!({ "emails": many })).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
        assert_eq!(code(&res), "too_many_invites");
        sqlx::query(
            "INSERT INTO share_links (token, target_type, target_id, created_by, email_bound, max_uses) \
             SELECT 'p2q' || md5(random()::text || g::text), 'invite', $1, $2, 'old' || g || '@example.com', 1 \
             FROM generate_series(1, 40) g",
        )
        .bind(r)
        .bind(t)
        .execute(&f.pool)
        .await
        .unwrap();
        let res = f.post(t, &uri, json!({ "emails": [unique_email("over")] })).await;
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.text);
        assert_eq!(code(&res), "invite_quota");
    })
    .await;
}

// ------------------------------------------------- T-INV-3 (e-mail addendum)
//
// Production sends e-mail through Resend: 100 a day for the whole account.
// Invitation e-mails (room invitations, re-sends, staff invitations) are
// capped at 40 per sender and 60 for the whole platform per 24 hours, so at
// least 40 a day stay free for verification, password reset and
// notifications. Only e-mails actually sent count.

fn mail_on() -> maqraa::config::AppConfig {
    let mut cfg = default_config();
    cfg.notifications_enabled = true;
    cfg
}

fn addresses(tag: &str, n: usize) -> Vec<String> {
    (0..n)
        .map(|i| format!("{tag}{i}-{}@example.com", Uuid::new_v4().simple()))
        .collect()
}

async fn invite_rows(pool: &PgPool, sender: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM share_links WHERE created_by = $1 AND target_type = 'invite'",
    )
    .bind(sender)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Invitation e-mails queued to these addresses (any template).
async fn mails_to(pool: &PgPool, to: &[String]) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE recipient_email = ANY($1)")
        .bind(to)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn users_with_email(pool: &PgPool, email: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE lower(email) = lower($1)")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Sends `n` room invitations from `who` and expects them through.
async fn send_ok(f: &Fx, who: Uuid, room: Uuid, tag: &str, n: usize) -> Vec<Value> {
    let to = addresses(tag, n);
    let r = f
        .post(who, &format!("/api/rooms/{room}/invites"), json!({ "emails": to }))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{tag}: {}", r.text);
    assert_eq!(mails_to(&f.pool, &to).await, n as i64, "{tag}: one e-mail each");
    r.json.as_array().unwrap().clone()
}

/// Sends `n` room invitations from `who`, expects `429 <code>` and checks
/// that nothing was sent: no link, no e-mail.
async fn send_refused(f: &Fx, who: Uuid, room: Uuid, tag: &str, n: usize, want: &str) {
    let to = addresses(tag, n);
    let before = invite_rows(&f.pool, who).await;
    let r = f
        .post(who, &format!("/api/rooms/{room}/invites"), json!({ "emails": to }))
        .await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{tag}: {}", r.text);
    assert_eq!(code(&r), want, "{tag}");
    assert!(
        r.json["message"].as_str().is_some_and(|m| !m.is_empty()),
        "{tag}: a message comes with the code: {}",
        r.text
    );
    assert_eq!(invite_rows(&f.pool, who).await, before, "{tag}: no link created");
    assert_eq!(mails_to(&f.pool, &to).await, 0, "{tag}: nothing sent");
}

async fn invite_staff(f: &Fx, email: &str) -> Reply {
    f.post(
        f.admin,
        "/api/admin/staff",
        json!({ "email": email, "name": "Staff Cap", "role": "teacher" }),
    )
    .await
}

async fn staff_refused(f: &Fx, tag: &str, want: &str) {
    let email = unique_email(tag);
    let r = invite_staff(f, &email).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{tag}: {}", r.text);
    assert_eq!(code(&r), want, "{tag}");
    assert_eq!(users_with_email(&f.pool, &email).await, 0, "{tag}: no account created");
    assert_eq!(mails_to(&f.pool, &[email]).await, 0, "{tag}: nothing sent");
}

/// Per sender: 40 invitation e-mails in 24 hours. A request that would pass
/// 40 is refused whole; the 41st e-mail is refused; a re-send counts.
#[tokio::test]
async fn t_inv_3_sender_cap_is_40() {
    let Some(f) = Fx::with_config(mail_on()).await else { return };
    with_switches(&f.pool, || async {
        let t = f.user("teacher").await;
        let r = room(&f.pool, t, "Sender cap").await;
        send_ok(&f, t, r, "a", 30).await;
        let sent = send_ok(&f, t, r, "b", 9).await;
        assert_eq!(invite_rows(&f.pool, t).await, 39);

        // Two more would make 41: refused whole, nothing half-sent.
        send_refused(&f, t, r, "c", 2, "invite_quota").await;
        // The 40th goes through; the 41st is refused.
        send_ok(&f, t, r, "d", 1).await;
        send_refused(&f, t, r, "e", 1, "invite_quota").await;

        // A re-send is an e-mail too: refused, and nothing queued.
        let link = sent[0]["id"].as_str().unwrap();
        let to = sent[0]["email"].as_str().unwrap().to_string();
        let res = f.post(t, &format!("/api/share-links/{link}/resend"), json!({})).await;
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.text);
        assert_eq!(code(&res), "invite_quota");
        assert_eq!(mails_to(&f.pool, &[to]).await, 1, "only the first e-mail");
    })
    .await;
}

/// Platform-wide: 60 invitation e-mails in 24 hours across all senders.
/// Over it: `429 invite_quota_site`, nothing sent, for room invitations,
/// re-sends and staff invitations alike.
#[tokio::test]
async fn t_inv_3_site_cap_is_60_across_senders() {
    let Some(f) = Fx::with_config(mail_on()).await else { return };
    with_switches(&f.pool, || async {
        let a = f.user("teacher").await;
        let b = f.user("teacher").await;
        let c = f.user("teacher").await;
        let (ra, rb, rc) = (
            room(&f.pool, a, "Site A").await,
            room(&f.pool, b, "Site B").await,
            room(&f.pool, c, "Site C").await,
        );
        send_ok(&f, a, ra, "sa", 30).await;
        send_ok(&f, a, ra, "sb", 10).await;
        let from_b = send_ok(&f, b, rb, "sc", 19).await;

        // 59 sent on the platform: C (nothing sent yet) cannot send 2.
        send_refused(&f, c, rc, "sd", 2, "invite_quota_site").await;
        send_ok(&f, c, rc, "se", 1).await;

        // 60: B still has 21 of her own, but the platform has none left.
        send_refused(&f, b, rb, "sf", 1, "invite_quota_site").await;
        let link = from_b[0]["id"].as_str().unwrap();
        let res = f.post(b, &format!("/api/share-links/{link}/resend"), json!({})).await;
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.text);
        assert_eq!(code(&res), "invite_quota_site");
        staff_refused(&f, "site-staff", "invite_quota_site").await;
    })
    .await;
}

/// A staff invitation e-mail counts against the admin's own cap and the
/// platform's. The per-sender count is read from the database (links and
/// the audit log), so it holds after a restart; the platform count is kept
/// in memory and starts again from zero.
#[tokio::test]
async fn t_inv_3_staff_invitation_counts_against_both() {
    let Some(f) = Fx::with_config(mail_on()).await else { return };
    with_switches(&f.pool, || async {
        let t = f.user("teacher").await;
        let r = room(&f.pool, t, "Staff counts").await;

        // The admin sends 39 room invitations and one staff invitation: 40.
        send_ok(&f, f.admin, r, "ad", 30).await;
        send_ok(&f, f.admin, r, "ae", 9).await;
        let email = unique_email("staff-40th");
        let res = invite_staff(&f, &email).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.text);
        assert_eq!(res.json["email_sent"], json!(true));
        assert_eq!(mails_to(&f.pool, &[email.clone()]).await, 1);

        // Her own cap is used up, for both kinds.
        staff_refused(&f, "staff-41st", "invite_quota").await;
        send_refused(&f, f.admin, r, "af", 1, "invite_quota").await;
        // An address that already has an account still gets 409 (the screen
        // offers a role change, which sends no e-mail).
        let res = invite_staff(&f, &email).await;
        assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.text);
        assert_eq!(code(&res), "email_exists");

        // The platform: 40 so far. The teacher sends 20 (60), then nobody can.
        send_ok(&f, t, r, "ag", 20).await;
        send_refused(&f, t, r, "ah", 1, "invite_quota_site").await;

        // After a restart (a new process state on the same database) the
        // admin's own count still holds; the platform count is back to zero.
        let restarted = app(state_with_google(f.pool.clone(), f.cfg.clone()));
        let email = unique_email("after-restart");
        let res = call(
            &restarted,
            Method::POST,
            "/api/admin/staff",
            Some(json!({ "email": email, "name": "After Restart", "role": "teacher" })),
            &[("authorization", &f.token(f.admin))],
        )
        .await;
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.text);
        assert_eq!(code(&res), "invite_quota");
        let to = addresses("ai", 1);
        let res = call(
            &restarted,
            Method::POST,
            &format!("/api/rooms/{r}/invites"),
            Some(json!({ "emails": to })),
            &[("authorization", &f.token(t))],
        )
        .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    })
    .await;
}

/// With mail not configured nothing counts: no cap refuses, and the staff
/// invitation still answers with the sign-in link to share by hand. The
/// 30-addresses-per-request cap stays.
#[tokio::test]
async fn t_inv_3_mail_off_nothing_counts() {
    let Some(f) = Fx::new().await else { return };
    assert!(!f.cfg.notifications_enabled);
    with_switches(&f.pool, || async {
        let t = f.user("teacher").await;
        let r = room(&f.pool, t, "Mail off").await;
        let uri = format!("/api/rooms/{r}/invites");
        let mut all = Vec::new();
        let mut first = None;
        // 120 links: past 40, past 60 and past the old 100.
        for batch in 0..4 {
            let to = addresses(&format!("off{batch}-"), 30);
            let res = f.post(t, &uri, json!({ "emails": to })).await;
            assert_eq!(res.status, StatusCode::OK, "batch {batch}: {}", res.text);
            first.get_or_insert_with(|| res.json[0]["id"].as_str().unwrap().to_string());
            all.extend(to);
        }
        assert_eq!(invite_rows(&f.pool, t).await, 120, "links are still made");
        let link = first.unwrap();
        let res = f.post(t, &format!("/api/share-links/{link}/resend"), json!({})).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
        let res = f.post(t, &uri, json!({ "emails": addresses("off-many", 31) })).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
        assert_eq!(code(&res), "too_many_invites");

        for i in 0..3 {
            let email = unique_email(&format!("off-staff{i}"));
            let res = invite_staff(&f, &email).await;
            assert_eq!(res.status, StatusCode::CREATED, "{}", res.text);
            assert_eq!(res.json["email_sent"], json!(false));
            assert_eq!(
                res.json["sign_in_url"],
                json!(format!("{}/login", f.cfg.app_base_url.trim_end_matches('/')))
            );
            all.push(email);
        }
        assert_eq!(mails_to(&f.pool, &all).await, 0, "no e-mail with mail off");
    })
    .await;
}

// ------------------------------------------------------------------ T-AUD

#[derive(Debug, sqlx::FromRow)]
struct AuditRow {
    actor_id: Option<Uuid>,
    actor_email: String,
    actor_role: String,
    target_type: Option<String>,
    target_id: Option<Uuid>,
    target_label: Option<String>,
    details: Value,
    ip: Option<String>,
}

async fn audit_for(pool: &PgPool, action: &str, target: Uuid) -> Vec<AuditRow> {
    sqlx::query_as(
        "SELECT actor_id, actor_email, actor_role, target_type, target_id, target_label, details, host(ip) AS ip \
         FROM audit_log WHERE action = $1 AND target_id = $2 ORDER BY id",
    )
    .bind(action)
    .bind(target)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn audit_by_actor(pool: &PgPool, action: &str, actor: Uuid) -> Vec<AuditRow> {
    sqlx::query_as(
        "SELECT actor_id, actor_email, actor_role, target_type, target_id, target_label, details, host(ip) AS ip \
         FROM audit_log WHERE action = $1 AND actor_id = $2 ORDER BY id",
    )
    .bind(action)
    .bind(actor)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn email_of(pool: &PgPool, id: Uuid) -> String {
    sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Role changes and staff invitations: one row each, with actor, target,
/// details and address; refused attempts write nothing.
#[tokio::test]
async fn t_aud_roles_and_staff() {
    let Some(f) = Fx::new().await else { return };
    let admin_email = email_of(&f.pool, f.admin).await;

    // role_changed, with the dropped enrolments.
    let t = f.user("teacher").await;
    let st = f.user("student").await;
    let r1 = room(&f.pool, t, "Aud").await;
    enrol(&f.pool, r1, st, "approved").await;
    let refused = f
        .put(
            f.admin,
            &format!("/api/admin/users/{st}/role"),
            json!({ "role": "teacher" }),
        )
        .await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(code(&refused), "has_enrollments");
    let refused = f
        .put(
            f.admin,
            &format!("/api/admin/users/{t}/role"),
            json!({ "role": "student" }),
        )
        .await;
    assert_eq!(code(&refused), "teacher_has_rooms");
    assert!(
        audit_for(&f.pool, "role_changed", st).await.is_empty(),
        "a refused change writes no row"
    );
    assert!(audit_for(&f.pool, "role_changed", t).await.is_empty());
    let ok = f
        .put(
            f.admin,
            &format!("/api/admin/users/{st}/role"),
            json!({ "role": "teacher", "drop_enrollments": true }),
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.text);
    // The same role again is not a change.
    f.put(
        f.admin,
        &format!("/api/admin/users/{st}/role"),
        json!({ "role": "teacher" }),
    )
    .await;
    let rows = audit_for(&f.pool, "role_changed", st).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    let row = &rows[0];
    assert_eq!(row.actor_id, Some(f.admin));
    assert_eq!(row.actor_email, admin_email);
    assert_eq!(row.actor_role, "admin");
    assert_eq!(row.target_type.as_deref(), Some("user"));
    assert_eq!(
        row.target_label.as_deref(),
        Some(email_of(&f.pool, st).await.as_str())
    );
    assert_eq!(row.details["from"], json!("student"));
    assert_eq!(row.details["to"], json!("teacher"));
    assert_eq!(row.details["dropped_enrollments"], json!(1));
    assert_eq!(row.ip.as_deref(), Some("10.20.30.40"));

    // staff_invited.
    let email = unique_email("aud-staff");
    let r = f
        .post(
            f.admin,
            "/api/admin/staff",
            json!({ "email": email, "name": "Audited Staff", "role": "teacher" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let id: Uuid = r.json["user"]["id"].as_str().unwrap().parse().unwrap();
    let again = f
        .post(
            f.admin,
            "/api/admin/staff",
            json!({ "email": email, "name": "Again", "role": "teacher" }),
        )
        .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    let rows = audit_for(&f.pool, "staff_invited", id).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].actor_id, Some(f.admin));
    assert_eq!(rows[0].target_label.as_deref(), Some(email.as_str()));
    assert_eq!(rows[0].details["role"], json!("teacher"));
    assert_eq!(rows[0].details["email_sent"], json!(false));
    let invited_total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'staff_invited' AND target_label = $1",
    )
    .bind(&email)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        invited_total, 1,
        "the refused second invitation wrote nothing"
    );
}

/// Deleting a user, changing an e-mail (by the admin, and her own), purging
/// a halaqah.
#[tokio::test]
async fn t_aud_users_and_rooms() {
    let Some(f) = Fx::new().await else { return };

    // user_deleted (a teacher with halaqat is refused first).
    let t = f.user("teacher").await;
    let r1 = room(&f.pool, t, "Keep").await;
    assert_eq!(
        f.delete(f.admin, &format!("/api/users/{t}")).await.status,
        StatusCode::CONFLICT
    );
    assert!(audit_for(&f.pool, "user_deleted", t).await.is_empty());
    let st = f.user("student").await;
    let st_email = email_of(&f.pool, st).await;
    assert_eq!(
        f.delete(f.admin, &format!("/api/users/{st}")).await.status,
        StatusCode::NO_CONTENT
    );
    let rows = audit_for(&f.pool, "user_deleted", st).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].actor_id, Some(f.admin));
    assert_eq!(rows[0].target_label.as_deref(), Some(st_email.as_str()));
    assert_eq!(rows[0].details["role"], json!("student"));

    // user_email_changed by the admin; a taken address is refused.
    let st2 = f.user("student").await;
    let old = email_of(&f.pool, st2).await;
    let taken = email_of(&f.pool, t).await;
    assert_eq!(
        f.put(
            f.admin,
            &format!("/api/users/{st2}"),
            json!({ "email": taken })
        )
        .await
        .status,
        StatusCode::CONFLICT
    );
    assert!(audit_for(&f.pool, "user_email_changed", st2)
        .await
        .is_empty());
    let new = unique_email("changed");
    let r = f
        .put(
            f.admin,
            &format!("/api/users/{st2}"),
            json!({ "email": new }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // A name-only edit is not an e-mail change.
    f.put(
        f.admin,
        &format!("/api/users/{st2}"),
        json!({ "name": "Only Name" }),
    )
    .await;
    let rows = audit_for(&f.pool, "user_email_changed", st2).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].details["from"], json!(old));
    assert_eq!(rows[0].details["to"], json!(new));
    assert_eq!(rows[0].actor_id, Some(f.admin));

    // The admin's own e-mail (PUT /api/auth/me).
    let a_old = email_of(&f.pool, f.admin).await;
    let a_new = unique_email("admin-new");
    let r = f
        .put(
            f.admin,
            "/api/auth/me",
            json!({ "name": "Admin Name", "email": a_new }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let rows = audit_for(&f.pool, "user_email_changed", f.admin).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].actor_id, Some(f.admin));
    assert_eq!(rows[0].details["from"], json!(a_old));
    assert_eq!(rows[0].details["to"], json!(a_new));

    // room_purged (an active halaqah is refused first).
    assert_eq!(
        f.delete(f.admin, &format!("/api/rooms/{r1}/permanent"))
            .await
            .status,
        StatusCode::CONFLICT
    );
    assert!(audit_for(&f.pool, "room_purged", r1).await.is_empty());
    sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1")
        .bind(r1)
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(
        f.delete(f.admin, &format!("/api/rooms/{r1}/permanent"))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let rows = audit_for(&f.pool, "room_purged", r1).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].target_type.as_deref(), Some("room"));
    assert_eq!(rows[0].target_label.as_deref(), Some("Keep"));
    assert_eq!(rows[0].details["name"], json!("Keep"));
    assert_eq!(rows[0].details["teacher_id"], json!(t.to_string()));
}

/// Settings: a role switch and an AF-020 setting, one row per real change.
#[tokio::test]
async fn t_aud_settings() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, || async {
        f.switch("teacher_public_rooms", false).await;
        f.switch("teacher_public_rooms", false).await; // no change: no row
        f.switch("teacher_public_rooms", true).await;
        let bad = f
            .put(
                f.admin,
                "/api/admin/role-settings",
                json!({ "key": "nope", "enabled": false }),
            )
            .await;
        assert_eq!(bad.status, StatusCode::BAD_REQUEST);
        let rows = audit_by_actor(&f.pool, "setting_changed", f.admin).await;
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0].target_type.as_deref(), Some("setting"));
        assert_eq!(rows[0].target_id, None);
        assert_eq!(
            rows[0].details,
            json!({ "key": "teacher_public_rooms", "from": true, "to": false })
        );
        assert_eq!(
            rows[1].details,
            json!({ "key": "teacher_public_rooms", "from": false, "to": true })
        );

        // The AF-020 switch (restored afterwards).
        let before: bool = maqraa::app_settings::male_registration_open(&f.pool)
            .await
            .unwrap();
        let r = f
            .put(
                f.admin,
                "/api/admin/settings",
                json!({ "male_registration_open": !before }),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let r = f
            .put(
                f.admin,
                "/api/admin/settings",
                json!({ "male_registration_open": before }),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let rows = audit_by_actor(&f.pool, "setting_changed", f.admin).await;
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert_eq!(
            rows[2].details,
            json!({ "key": "male_registration_open", "from": before, "to": !before })
        );
        assert_eq!(
            rows[3].details,
            json!({ "key": "male_registration_open", "from": !before, "to": before })
        );
    })
    .await;
}

/// The `create-admin` command writes `admin_created` with actor `cli`.
#[tokio::test]
async fn t_aud_admin_created_by_the_cli() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let url = std::env::var("TEST_DATABASE_URL").unwrap();
    let email = unique_email("cli-admin");
    let run = {
        let (url, email) = (url.clone(), email.clone());
        move || {
            std::process::Command::new(env!("CARGO_BIN_EXE_maqraa-backend"))
                .args([
                    "create-admin",
                    "--name",
                    "Cli Admin",
                    "--email",
                    &email,
                    "--password",
                    PW,
                ])
                .env("DATABASE_URL", &url)
                .env(
                    "JWT_SECRET",
                    "phase-two-test-secret-that-is-long-enough-0123456789",
                )
                .current_dir(std::env::temp_dir())
                .output()
                .unwrap()
        }
    };
    let out = tokio::task::spawn_blocking(run.clone()).await.unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(&email)
        .fetch_one(&pool)
        .await
        .unwrap();
    let rows = audit_for(&pool, "admin_created", id).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].actor_id, None);
    assert_eq!(rows[0].actor_email, "cli");
    assert_eq!(rows[0].target_label.as_deref(), Some(email.as_str()));
    assert_eq!(rows[0].ip, None);

    // The same address again is refused and writes nothing.
    let out = tokio::task::spawn_blocking(run).await.unwrap();
    assert!(!out.status.success());
    assert_eq!(audit_for(&pool, "admin_created", id).await.len(), 1);
}

/// `GET /api/admin/audit-log`: admin only, newest first, filters, 50 a page;
/// no route writes, updates or deletes rows.
#[tokio::test]
async fn t_aud_log_endpoint_is_read_only() {
    let Some(f) = Fx::new().await else { return };
    let st = f.user("student").await;
    for i in 0..3 {
        let r = f
            .put(
                f.admin,
                &format!("/api/users/{st}"),
                json!({ "email": unique_email(&format!("log{i}")) }),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }
    let r = f
        .get(f.admin, &format!("/api/admin/audit-log?target_id={st}"))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["total"], json!(3));
    assert_eq!(r.json["page"], json!(1));
    assert_eq!(r.json["per_page"], json!(50));
    let items = r.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    let ids: Vec<i64> = items.iter().map(|i| i["id"].as_i64().unwrap()).collect();
    assert!(ids.windows(2).all(|w| w[0] > w[1]), "newest first: {ids:?}");
    assert_eq!(items[0]["action"], json!("user_email_changed"));
    assert_eq!(
        items[0]["actor_email"],
        json!(email_of(&f.pool, f.admin).await)
    );
    assert_eq!(items[0]["target_id"], json!(st.to_string()));
    assert_eq!(items[0]["ip"], json!("10.20.30.40"));
    assert!(items[0]["at"].is_string());

    let r = f
        .get(
            f.admin,
            &format!("/api/admin/audit-log?target_id={st}&action=role_changed"),
        )
        .await;
    assert_eq!(r.json["total"], json!(0), "{}", r.text);
    let r = f
        .get(
            f.admin,
            &format!("/api/admin/audit-log?target_id={st}&action=user_email_changed&page=2"),
        )
        .await;
    assert_eq!(r.json["items"].as_array().unwrap().len(), 0, "{}", r.text);
    assert_eq!(r.json["page"], json!(2));
    let r = f
        .get(f.admin, "/api/admin/audit-log?action=dropped_tables")
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    let r = f.get(f.admin, "/api/admin/audit-log").await;
    assert!(r.json["items"].as_array().unwrap().len() <= 50);

    // No write path through the API.
    for m in [Method::POST, Method::PUT, Method::DELETE, Method::PATCH] {
        let r = f
            .call(f.admin, m.clone(), "/api/admin/audit-log", Some(json!({})))
            .await;
        assert_eq!(r.status, StatusCode::METHOD_NOT_ALLOWED, "{m}");
    }
    let one = items[0]["id"].as_i64().unwrap();
    for m in [Method::GET, Method::PUT, Method::DELETE] {
        let r = f
            .call(
                f.admin,
                m.clone(),
                &format!("/api/admin/audit-log/{one}"),
                Some(json!({})),
            )
            .await;
        assert!(
            matches!(
                r.status,
                StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
            ),
            "{m}: {}",
            r.status
        );
    }
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE target_id = $1")
        .bind(st)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(left, 3);
}

/// No code updates or deletes audit rows (the table is append-only).
#[test]
fn t_aud_no_update_or_delete_in_the_source() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs" || x == "sql") {
                out.push(p);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    walk(&root.join("src"), &mut files);
    walk(&root.join("migrations"), &mut files);
    let mut writers = Vec::new();
    for p in &files {
        let text = std::fs::read_to_string(p).unwrap().to_lowercase();
        let squashed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for bad in [
            "update audit_log",
            "delete from audit_log",
            "truncate audit_log",
            "drop table audit_log",
        ] {
            if squashed.contains(bad) {
                writers.push(format!("{}: {bad}", p.display()));
            }
        }
    }
    assert!(writers.is_empty(), "{writers:?}");
    let inserts = files
        .iter()
        .filter(|p| {
            std::fs::read_to_string(p)
                .unwrap()
                .contains("INSERT INTO audit_log")
        })
        .count();
    assert_eq!(inserts, 1, "one writer: audit::record");
}
