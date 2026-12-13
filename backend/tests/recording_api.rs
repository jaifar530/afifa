// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTTP-level tests for AF-007/008: session recordings.
//!
//! LiveKit Egress and the S3 bucket are replaced by fakes (`state.recording`),
//! so these tests need only PostgreSQL (`TEST_DATABASE_URL`).
//!
//! The limits are server-wide (count of running recordings, total bytes), so
//! every database test holds `GLOBAL` and starts from an empty
//! `session_recordings` table.

mod common;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use maqraa::api::AppState;
use maqraa::config::AppConfig;
use maqraa::recording::{
    jobs, EgressSnapshot, Recorder, RecorderError, RecordingStatus, StartRequest,
};
use maqraa::storage::{RecordingStore, StoreError};

use common::*;

static GLOBAL: Mutex<()> = Mutex::const_new(());

// ---------------------------------------------------------------- fakes

#[derive(Default)]
struct FakeRecorder {
    started: StdMutex<Vec<StartRequest>>,
    stopped: StdMutex<Vec<String>>,
    refuse_start: AtomicBool,
    next: AtomicUsize,
    /// What `get` answers per egress id; absent = LiveKit does not know it.
    known: StdMutex<HashMap<String, EgressSnapshot>>,
}

fn snap(egress_id: &str, status: RecordingStatus) -> EgressSnapshot {
    EgressSnapshot {
        egress_id: egress_id.into(),
        status: Some(status),
        error: String::new(),
        size_bytes: 0,
        duration_ms: None,
        ended_at: None,
    }
}

#[async_trait]
impl Recorder for FakeRecorder {
    async fn start(&self, req: &StartRequest) -> Result<EgressSnapshot, RecorderError> {
        if self.refuse_start.load(Ordering::SeqCst) {
            return Err(RecorderError::Unavailable("no egress worker".into()));
        }
        self.started.lock().unwrap().push(req.clone());
        let id = format!("EG_fake_{}", self.next.fetch_add(1, Ordering::SeqCst));
        let s = snap(&id, RecordingStatus::Starting);
        self.known.lock().unwrap().insert(id, s.clone());
        Ok(s)
    }

    async fn stop(&self, egress_id: &str) -> Result<EgressSnapshot, RecorderError> {
        self.stopped.lock().unwrap().push(egress_id.to_string());
        Ok(snap(egress_id, RecordingStatus::Ending))
    }

    async fn get(&self, egress_id: &str) -> Result<Option<EgressSnapshot>, RecorderError> {
        Ok(self.known.lock().unwrap().get(egress_id).cloned())
    }
}

#[derive(Default)]
struct FakeStore {
    objects: StdMutex<HashMap<String, u64>>,
    deleted: StdMutex<Vec<String>>,
    fail_delete: StdMutex<HashSet<String>>,
}

#[async_trait]
impl RecordingStore for FakeStore {
    fn presign_get(&self, key: &str, ttl: Duration, attachment_name: Option<&str>) -> String {
        let mut url = format!(
            "http://files.test/afifa-recordings/{key}?X-Amz-Expires={}&X-Amz-Signature=fake",
            ttl.as_secs()
        );
        if let Some(name) = attachment_name {
            url.push_str(&format!("&response-content-disposition=attachment:{name}"));
        }
        url
    }

    async fn head(&self, key: &str) -> Result<Option<u64>, StoreError> {
        Ok(self.objects.lock().unwrap().get(key).copied())
    }

    async fn delete(&self, key: &str) -> Result<(), StoreError> {
        if self.fail_delete.lock().unwrap().contains(key) {
            return Err(StoreError::Status(500));
        }
        self.objects.lock().unwrap().remove(key);
        self.deleted.lock().unwrap().push(key.to_string());
        Ok(())
    }

    async fn check_bucket(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

// ---------------------------------------------------------------- world

fn recording_config() -> AppConfig {
    let mut cfg = default_config();
    let r = &mut cfg.recording;
    r.enabled = true;
    r.s3.endpoint = "http://garage.test:3900".into();
    r.s3.egress_endpoint = "http://127.0.0.1:3900".into();
    r.s3.public_endpoint = "http://files.test".into();
    r.s3.access_key_id = "GK000000000000000000000000".into();
    r.s3.secret_access_key = "0".repeat(64);
    cfg
}

fn bearer(cfg: &AppConfig, id: Uuid, role: &str) -> String {
    format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap())
}

struct World {
    pool: PgPool,
    state: AppState,
    app: axum::Router,
    recorder: Arc<FakeRecorder>,
    store: Arc<FakeStore>,
    admin: String,
    teacher: String,
    teacher_id: Uuid,
    other_teacher: String,
    student: String,
    pending_student: String,
    outsider: String,
    room_id: Uuid,
    session_id: Uuid,
}

async fn insert_room(pool: &PgPool, teacher_id: Uuid) -> Uuid {
    let room_id = Uuid::new_v4();
    sqlx::query("INSERT INTO rooms (id, name, teacher_id) VALUES ($1, 'Recording Room', $2)")
        .bind(room_id)
        .bind(teacher_id)
        .execute(pool)
        .await
        .unwrap();
    room_id
}

async fn insert_session(pool: &PgPool, room_id: Uuid, status: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO sessions (id, room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, $2, NOW(), 60, $3::session_status)",
    )
    .bind(id)
    .bind(room_id)
    .bind(status)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn enroll(pool: &PgPool, room_id: Uuid, student_id: Uuid, status: &str) {
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, $3)")
        .bind(room_id)
        .bind(student_id)
        .bind(status)
        .execute(pool)
        .await
        .unwrap();
}

/// A world with recording available and fakes in place. `None` without a database.
async fn world_with(edit: impl FnOnce(&mut AppConfig)) -> Option<World> {
    let pool = test_pool().await?;
    sqlx::query("DELETE FROM session_recordings").execute(&pool).await.unwrap();
    let mut cfg = recording_config();
    edit(&mut cfg);
    let recorder = Arc::new(FakeRecorder::default());
    let store = Arc::new(FakeStore::default());
    let mut st = state(pool.clone(), cfg.clone());
    st.recording.recorder = recorder.clone();
    st.recording.store = Some(store.clone());

    let pw = "long-enough-password";
    let (admin_id, _) = insert_password_user(&pool, "admin", pw).await;
    let (teacher_id, _) = insert_password_user(&pool, "teacher", pw).await;
    let (other_teacher_id, _) = insert_password_user(&pool, "teacher", pw).await;
    let (student_id, _) = insert_password_user(&pool, "student", pw).await;
    let (pending_id, _) = insert_password_user(&pool, "student", pw).await;
    let (outsider_id, _) = insert_password_user(&pool, "student", pw).await;
    let room_id = insert_room(&pool, teacher_id).await;
    enroll(&pool, room_id, student_id, "approved").await;
    enroll(&pool, room_id, pending_id, "pending").await;
    let session_id = insert_session(&pool, room_id, "in_progress").await;

    Some(World {
        app: app(st.clone()),
        state: st,
        recorder,
        store,
        admin: bearer(&cfg, admin_id, "admin"),
        teacher: bearer(&cfg, teacher_id, "teacher"),
        teacher_id,
        other_teacher: bearer(&cfg, other_teacher_id, "teacher"),
        student: bearer(&cfg, student_id, "student"),
        pending_student: bearer(&cfg, pending_id, "student"),
        outsider: bearer(&cfg, outsider_id, "student"),
        room_id,
        session_id,
        pool,
    })
}

async fn world() -> Option<World> {
    world_with(|_| {}).await
}

/// Seeds a recording row directly. `age_days` moves `created_at` back;
/// `started_min_ago` moves `started_at` back.
#[allow(clippy::too_many_arguments)]
async fn seed(
    w: &World,
    session_id: Uuid,
    status: &str,
    bytes: i64,
    keep: bool,
    age_days: i64,
    started_min_ago: i64,
    egress_id: Option<&str>,
) -> (Uuid, String) {
    let id = Uuid::new_v4();
    let key = format!("recordings/2026/01/{session_id}/{id}.mp4");
    sqlx::query(
        "INSERT INTO session_recordings \
           (id, session_id, room_id, started_by, egress_id, mode, status, object_key, bytes, keep, \
            started_at, created_at, ended_at) \
         VALUES ($1, $2, $3, $4, $5, 'video', $6, $7, $8, $9, \
                 NOW() - make_interval(mins => $10::int), \
                 NOW() - make_interval(days => $11::int), \
                 CASE WHEN $6 IN ('ready', 'failed') THEN NOW() ELSE NULL END)",
    )
    .bind(id)
    .bind(session_id)
    .bind(w.room_id)
    .bind(w.teacher_id)
    .bind(egress_id)
    .bind(status)
    .bind(&key)
    .bind(bytes)
    .bind(keep)
    .bind(started_min_ago as i32)
    .bind(age_days as i32)
    .execute(&w.pool)
    .await
    .unwrap();
    if status == "ready" {
        w.store.objects.lock().unwrap().insert(key.clone(), bytes.max(1) as u64);
    }
    (id, key)
}

async fn req(w: &World, method: Method, uri: &str, body: Option<Value>, auth: &str) -> Reply {
    call(&w.app, method, uri, body, &[("authorization", auth)]).await
}

async fn status_of(pool: &PgPool, id: Uuid) -> Option<String> {
    sqlx::query_scalar("SELECT status FROM session_recordings WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
        .unwrap()
}

// ---------------------------------------------------------------- tests

#[tokio::test]
async fn every_endpoint_needs_a_signed_in_user() {
    let app = app(state(unreachable_pool(), recording_config()));
    let s = Uuid::new_v4();
    let r = Uuid::new_v4();
    for (method, uri) in [
        (Method::POST, format!("/api/sessions/{s}/recording/start")),
        (Method::POST, format!("/api/sessions/{s}/recording/stop")),
        (Method::GET, format!("/api/sessions/{s}/recording")),
        (Method::GET, format!("/api/sessions/{s}/recordings")),
        (Method::GET, format!("/api/recordings/{r}/link")),
        (Method::PATCH, format!("/api/recordings/{r}")),
        (Method::DELETE, format!("/api/recordings/{r}")),
        (Method::GET, "/api/admin/recordings/usage".to_string()),
    ] {
        let body = (method == Method::PATCH).then(|| json!({"keep": true}));
        let reply = call(&app, method.clone(), &uri, body, &[]).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{method} {uri}");
    }
}

#[tokio::test]
async fn config_reports_whether_recording_is_available() {
    let off = app(state(unreachable_pool(), default_config()));
    let r = call(&off, Method::GET, "/api/config", None, &[]).await;
    assert_eq!(r.json["recording_enabled"], false, "{}", r.text);

    // Switch on but no bucket: still off.
    let mut half = default_config();
    half.recording.enabled = true;
    let r = call(&app(state(unreachable_pool(), half)), Method::GET, "/api/config", None, &[]).await;
    assert_eq!(r.json["recording_enabled"], false, "{}", r.text);

    let on = app(state(unreachable_pool(), recording_config()));
    let r = call(&on, Method::GET, "/api/config", None, &[]).await;
    assert_eq!(r.json["recording_enabled"], true, "{}", r.text);
}

#[tokio::test]
async fn migration_creates_the_table_and_one_unfinished_per_session() {
    let _g = GLOBAL.lock().await;
    let Some(w) = world().await else { return };
    let ver: Option<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE version = 60")
        .fetch_optional(&w.pool)
        .await
        .unwrap();
    assert_eq!(ver, Some(60));
    seed(&w, w.session_id, "active", 0, false, 0, 1, Some("EG_a")).await;
    let second = sqlx::query(
        "INSERT INTO session_recordings (session_id, room_id, status, object_key) \
         VALUES ($1, $2, 'starting', 'k')",
    )
    .bind(w.session_id)
    .bind(w.room_id)
    .execute(&w.pool)
    .await;
    assert!(second.is_err(), "a second unfinished recording must be refused");
    // Finished ones may be many.
    seed(&w, w.session_id, "ready", 10, false, 0, 5, None).await;
    seed(&w, w.session_id, "failed", 0, false, 0, 5, None).await;
    let bad_status = sqlx::query(
        "INSERT INTO session_recordings (session_id, room_id, status, object_key) \
         VALUES ($1, $2, 'paused', 'k')",
    )
    .bind(w.session_id)
    .bind(w.room_id)
    .execute(&w.pool)
    .await;
    assert!(bad_status.is_err(), "status is checked");
}

#[tokio::test]
async fn permissions_matrix() {
    let _g = GLOBAL.lock().await;
    let Some(w) = world().await else { return };
    let (rec, key) = seed(&w, w.session_id, "ready", 5_000, false, 0, 30, Some("EG_r")).await;
    // A failed one: managers see it in the list, viewers do not.
    seed(&w, w.session_id, "failed", 0, false, 0, 40, None).await;
    let s = w.session_id;

    let list = format!("/api/sessions/{s}/recordings");
    let current = format!("/api/sessions/{s}/recording");
    let play = format!("/api/recordings/{rec}/link");
    let download = format!("/api/recordings/{rec}/link?download=1");
    let patch = format!("/api/recordings/{rec}");

    // No access: 404 everywhere (never 403), so ids are not confirmed.
    for who in [&w.other_teacher, &w.pending_student, &w.outsider] {
        for uri in [&list, &current, &play, &download] {
            let r = req(&w, Method::GET, uri, None, who).await;
            assert_eq!(r.status, StatusCode::NOT_FOUND, "{uri}: {}", r.text);
            assert_eq!(r.error(), "not_found");
        }
        let r = req(&w, Method::PATCH, &patch, Some(json!({"keep": true})), who).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND);
        let r = req(&w, Method::DELETE, &patch, None, who).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND);
        for action in ["start", "stop"] {
            let r = req(&w, Method::POST, &format!("/api/sessions/{s}/recording/{action}"), None, who).await;
            assert_eq!(r.status, StatusCode::NOT_FOUND, "{action}");
        }
    }

    // Unknown ids: 404 as well.
    let r = req(&w, Method::GET, &format!("/api/sessions/{}/recordings", Uuid::new_v4()), None, &w.admin).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let r = req(&w, Method::GET, &format!("/api/recordings/{}/link", Uuid::new_v4()), None, &w.admin).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // Approved student: plays ready recordings only, no download, no changes.
    let r = req(&w, Method::GET, &list, None, &w.student).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let rows = r.json.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{}", r.text);
    assert_eq!(rows[0]["id"], rec.to_string());
    assert_eq!(rows[0]["can_manage"], false);
    assert_eq!(rows[0]["status"], "ready");
    let r = req(&w, Method::GET, &current, None, &w.student).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["can_manage"], false);
    let r = req(&w, Method::GET, &play, None, &w.student).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let url = r.json["url"].as_str().unwrap();
    assert!(url.contains(&key) && url.contains("X-Amz-Signature"), "{url}");
    assert!(!url.contains("response-content-disposition"), "{url}");
    assert!(r.json["expires_at"].is_string());
    let r = req(&w, Method::GET, &download, None, &w.student).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.error(), "download_not_allowed");
    let r = req(&w, Method::PATCH, &patch, Some(json!({"keep": true})), &w.student).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = req(&w, Method::DELETE, &patch, None, &w.student).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    for action in ["start", "stop"] {
        let r = req(&w, Method::POST, &format!("/api/sessions/{s}/recording/{action}"), None, &w.student).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{action}");
    }

    // Room teacher and admin: everything.
    for who in [&w.teacher, &w.admin] {
        let r = req(&w, Method::GET, &list, None, who).await;
        assert_eq!(r.status, StatusCode::OK);
        let rows = r.json.as_array().unwrap();
        assert_eq!(rows.len(), 2, "managers also see failed ones: {}", r.text);
        assert!(rows.iter().all(|x| x["can_manage"] == true));
        let r = req(&w, Method::GET, &download, None, who).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let url = r.json["url"].as_str().unwrap();
        assert!(url.contains("response-content-disposition=attachment:afifa-"), "{url}");
        assert!(url.ends_with(".mp4"), "{url}");
    }
    let r = req(&w, Method::PATCH, &patch, Some(json!({"keep": true})), &w.teacher).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["keep"], true);
    assert!(r.json["delete_after"].is_null(), "{}", r.text);
    let r = req(&w, Method::PATCH, &patch, Some(json!({"keep": false})), &w.admin).await;
    assert_eq!(r.json["keep"], false);
    assert!(r.json["delete_after"].is_string(), "{}", r.text);
    let r = req(&w, Method::GET, &list, None, &w.teacher).await;
    let row = r.json.as_array().unwrap().iter().find(|x| x["id"] == rec.to_string()).unwrap().clone();
    for field in ["id", "status", "mode", "started_at", "ended_at", "duration_ms", "bytes", "keep", "delete_after", "started_by_name", "can_manage"] {
        assert!(row.get(field).is_some(), "{field} missing: {row}");
    }
    assert_eq!(row["bytes"], 5000);
    assert_eq!(row["started_by_name"], "Pw User");

    // Delete: the file, then the row.
    let r = req(&w, Method::DELETE, &patch, None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert!(w.store.deleted.lock().unwrap().contains(&key));
    assert_eq!(status_of(&w.pool, rec).await, None);
    let r = req(&w, Method::GET, &play, None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn start_stop_and_reconcile_to_ready() {
    let _g = GLOBAL.lock().await;
    let Some(w) = world().await else { return };
    let s = w.session_id;
    let start = format!("/api/sessions/{s}/recording/start");
    let stop = format!("/api/sessions/{s}/recording/stop");
    let current = format!("/api/sessions/{s}/recording");

    let r = req(&w, Method::GET, &current, None, &w.teacher).await;
    assert_eq!(r.json, json!({"enabled": true, "can_manage": true, "current": null}));

    let r = req(&w, Method::POST, &stop, None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "not_recording");

    let r = req(&w, Method::POST, &start, None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["status"], "starting");
    assert_eq!(r.json["mode"], "video");
    let rec: Uuid = r.json["id"].as_str().unwrap().parse().unwrap();
    {
        let started = w.recorder.started.lock().unwrap();
        assert_eq!(started.len(), 1);
        let sr = &started[0];
        assert_eq!(sr.room_name, format!("session-{s}"));
        assert!(sr.object_key.starts_with("recordings/"), "{}", sr.object_key);
        assert!(sr.object_key.ends_with(&format!("/{s}/{rec}.mp4")), "{}", sr.object_key);
        assert_eq!(sr.s3.egress_endpoint, "http://127.0.0.1:3900");
    }
    let egress_id: String = sqlx::query_scalar("SELECT egress_id FROM session_recordings WHERE id = $1")
        .bind(rec)
        .fetch_one(&w.pool)
        .await
        .unwrap();
    assert_eq!(egress_id, "EG_fake_0");

    // Everyone with access sees it running.
    let r = req(&w, Method::GET, &current, None, &w.student).await;
    assert_eq!(r.json["current"]["id"], rec.to_string(), "{}", r.text);
    // Not ready: no link, no delete.
    let r = req(&w, Method::GET, &format!("/api/recordings/{rec}/link"), None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "recording_not_ready");
    let r = req(&w, Method::DELETE, &format!("/api/recordings/{rec}"), None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "recording_in_progress");

    // LiveKit says active.
    w.recorder.known.lock().unwrap().insert(egress_id.clone(), snap(&egress_id, RecordingStatus::Active));
    jobs::reconcile_once(&w.state).await.unwrap();
    assert_eq!(status_of(&w.pool, rec).await.as_deref(), Some("active"));

    // A second start is refused.
    let r = req(&w, Method::POST, &start, None, &w.admin).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "already_recording");

    // Stop (admin may too).
    let r = req(&w, Method::POST, &stop, None, &w.admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["status"], "ending");
    assert_eq!(*w.recorder.stopped.lock().unwrap(), vec![egress_id.clone()]);

    // Egress finishes without a size: the bucket is asked.
    let key: String = sqlx::query_scalar("SELECT object_key FROM session_recordings WHERE id = $1")
        .bind(rec)
        .fetch_one(&w.pool)
        .await
        .unwrap();
    w.store.objects.lock().unwrap().insert(key, 777_000);
    let mut done = snap(&egress_id, RecordingStatus::Ready);
    done.duration_ms = Some(61_000);
    w.recorder.known.lock().unwrap().insert(egress_id.clone(), done);
    jobs::reconcile_once(&w.state).await.unwrap();
    let r = req(&w, Method::GET, &format!("/api/sessions/{s}/recordings"), None, &w.teacher).await;
    let row = &r.json[0];
    assert_eq!(row["status"], "ready", "{}", r.text);
    assert_eq!(row["bytes"], 777_000);
    assert_eq!(row["duration_ms"], 61_000);
    assert!(row["ended_at"].is_string());
    let r = req(&w, Method::GET, &current, None, &w.teacher).await;
    assert!(r.json["current"].is_null(), "{}", r.text);

    // Stopping and starting again makes a second recording.
    let r = req(&w, Method::POST, &start, None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_ne!(r.json["id"], rec.to_string());
}

#[tokio::test]
async fn start_refusals() {
    let _g = GLOBAL.lock().await;

    // Switched off (bucket configured): 409 recording_disabled.
    let Some(w) = world_with(|c| c.recording.enabled = false).await else { return };
    let r = req(&w, Method::POST, &format!("/api/sessions/{}/recording/start", w.session_id), None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "recording_disabled");
    // Lists keep working while S3 is configured.
    let r = req(&w, Method::GET, &format!("/api/sessions/{}/recordings", w.session_id), None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::OK);
    let r = req(&w, Method::GET, &format!("/api/sessions/{}/recording", w.session_id), None, &w.teacher).await;
    assert_eq!(r.json["enabled"], false);

    let Some(w) = world_with(|c| {
        c.recording.max_concurrent = 1;
        c.recording.max_total_gb = 1;
    })
    .await
    else {
        return;
    };
    let start = |sid: Uuid| format!("/api/sessions/{sid}/recording/start");

    // Not live.
    let scheduled = insert_session(&w.pool, w.room_id, "scheduled").await;
    let r = req(&w, Method::POST, &start(scheduled), None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "session_not_live");

    // Already recording (an unfinished row for this session).
    let (busy, _) = seed(&w, w.session_id, "active", 0, false, 0, 1, Some("EG_busy")).await;
    let r = req(&w, Method::POST, &start(w.session_id), None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "already_recording");

    // Too many on the server (limit 1, one running elsewhere).
    let other = insert_session(&w.pool, w.room_id, "in_progress").await;
    let r = req(&w, Method::POST, &start(other), None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "too_many_recordings");
    sqlx::query("DELETE FROM session_recordings WHERE id = $1").bind(busy).execute(&w.pool).await.unwrap();

    // Storage full: 1 GiB limit, 1 GiB already stored.
    let (big, _) = seed(&w, w.session_id, "ready", 1024 * 1024 * 1024, true, 0, 90, None).await;
    let r = req(&w, Method::POST, &start(other), None, &w.teacher).await;
    assert_eq!(r.status.as_u16(), 507, "{}", r.text);
    assert_eq!(r.error(), "recording_storage_full");
    // The admin sees the same numbers.
    let r = req(&w, Method::GET, "/api/admin/recordings/usage", None, &w.admin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        r.json,
        json!({"used_bytes": 1024 * 1024 * 1024_i64, "limit_bytes": 1024 * 1024 * 1024_i64, "count": 1, "running": 0})
    );
    let r = req(&w, Method::GET, "/api/admin/recordings/usage", None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    sqlx::query("DELETE FROM session_recordings WHERE id = $1").bind(big).execute(&w.pool).await.unwrap();

    // The recorder refuses: 502 and no row is left behind.
    w.recorder.refuse_start.store(true, Ordering::SeqCst);
    let r = req(&w, Method::POST, &start(other), None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY, "{}", r.text);
    assert_eq!(r.error(), "recorder_unavailable");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_recordings")
        .fetch_one(&w.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);

    // And with everything fine it starts.
    w.recorder.refuse_start.store(false, Ordering::SeqCst);
    let r = req(&w, Method::POST, &start(other), None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    // The running one counts towards usage with an estimate.
    let r = req(&w, Method::GET, "/api/admin/recordings/usage", None, &w.admin).await;
    assert_eq!(r.json["running"], 1);
    assert_eq!(r.json["count"], 1);
}

#[tokio::test]
async fn reconcile_rules() {
    let _g = GLOBAL.lock().await;
    let Some(w) = world().await else { return };
    let mk = |pool: PgPool, room: Uuid| async move { insert_session(&pool, room, "in_progress").await };

    // Starting with no egress for over 2 minutes: failed. A young one waits.
    let (never, _) = seed(&w, mk(w.pool.clone(), w.room_id).await, "starting", 0, false, 0, 3, None).await;
    let (young, _) = seed(&w, mk(w.pool.clone(), w.room_id).await, "starting", 0, false, 0, 0, None).await;
    // Egress unknown to LiveKit: the file decides.
    let (lost_with_file, key) = seed(&w, mk(w.pool.clone(), w.room_id).await, "active", 0, false, 0, 10, Some("EG_lost1")).await;
    w.store.objects.lock().unwrap().insert(key, 4096);
    let (lost_no_file, _) = seed(&w, mk(w.pool.clone(), w.room_id).await, "ending", 0, false, 0, 10, Some("EG_lost2")).await;
    // Egress reports a failure.
    let (failed, _) = seed(&w, mk(w.pool.clone(), w.room_id).await, "active", 0, false, 0, 10, Some("EG_fail")).await;
    let mut f = snap("EG_fail", RecordingStatus::Failed);
    f.error = "upload refused".into();
    w.recorder.known.lock().unwrap().insert("EG_fail".into(), f);
    // Running for longer than RECORDING_MAX_MINUTES (150): stopped.
    let (long, _) = seed(&w, mk(w.pool.clone(), w.room_id).await, "active", 0, false, 0, 151, Some("EG_long")).await;
    w.recorder.known.lock().unwrap().insert("EG_long".into(), snap("EG_long", RecordingStatus::Active));

    let report = jobs::reconcile_once(&w.state).await.unwrap();
    assert_eq!(report.checked, 6);
    assert_eq!(status_of(&w.pool, never).await.as_deref(), Some("failed"));
    assert_eq!(status_of(&w.pool, young).await.as_deref(), Some("starting"));
    assert_eq!(status_of(&w.pool, lost_with_file).await.as_deref(), Some("ready"));
    let bytes: i64 = sqlx::query_scalar("SELECT bytes FROM session_recordings WHERE id = $1")
        .bind(lost_with_file)
        .fetch_one(&w.pool)
        .await
        .unwrap();
    assert_eq!(bytes, 4096);
    assert_eq!(status_of(&w.pool, lost_no_file).await.as_deref(), Some("failed"));
    assert_eq!(status_of(&w.pool, failed).await.as_deref(), Some("failed"));
    let err: Option<String> = sqlx::query_scalar("SELECT error FROM session_recordings WHERE id = $1")
        .bind(failed)
        .fetch_one(&w.pool)
        .await
        .unwrap();
    assert_eq!(err.as_deref(), Some("upload refused"));
    assert_eq!(status_of(&w.pool, long).await.as_deref(), Some("ending"));
    assert_eq!(*w.recorder.stopped.lock().unwrap(), vec!["EG_long".to_string()]);
    assert_eq!(report.stopped_too_long, 1);
}

#[tokio::test]
async fn session_end_stops_the_recording() {
    let _g = GLOBAL.lock().await;
    let Some(w) = world().await else { return };
    // A session without a recording: no recorder call.
    maqraa::api::ws::signaling::on_session_ended(&w.state, w.session_id).await;
    assert!(w.recorder.stopped.lock().unwrap().is_empty());

    let (rec, _) = seed(&w, w.session_id, "active", 0, false, 0, 5, Some("EG_end")).await;
    sqlx::query("UPDATE sessions SET status = 'completed'::session_status WHERE id = $1")
        .bind(w.session_id)
        .execute(&w.pool)
        .await
        .unwrap();
    maqraa::api::ws::signaling::on_session_ended(&w.state, w.session_id).await;
    assert_eq!(*w.recorder.stopped.lock().unwrap(), vec!["EG_end".to_string()]);
    assert_eq!(status_of(&w.pool, rec).await.as_deref(), Some("ending"));
}

#[tokio::test]
async fn retention_deletes_old_unkept_recordings() {
    let _g = GLOBAL.lock().await;
    let Some(w) = world().await else { return };
    let s = w.session_id;
    let (old, old_key) = seed(&w, s, "ready", 100, false, 91, 60, None).await;
    let (kept, kept_key) = seed(&w, s, "ready", 100, true, 200, 60, None).await;
    let (young, _) = seed(&w, s, "ready", 100, false, 89, 60, None).await;
    let (old_failed, _) = seed(&w, s, "failed", 0, false, 91, 60, None).await;
    let (stuck, stuck_key) = seed(&w, s, "ready", 100, false, 120, 60, None).await;
    w.store.fail_delete.lock().unwrap().insert(stuck_key.clone());
    // Unfinished rows are never touched by retention.
    let (running, _) = seed(&w, s, "active", 0, false, 300, 1, Some("EG_run")).await;

    let report = jobs::run_retention(&w.pool, w.store.as_ref(), 90).await.unwrap();
    assert_eq!(report.deleted, 2, "{report:?}");
    assert_eq!(report.retry_later, 1, "{report:?}");
    assert_eq!(status_of(&w.pool, old).await, None);
    assert!(w.store.deleted.lock().unwrap().contains(&old_key));
    assert!(!w.store.objects.lock().unwrap().contains_key(&old_key));
    assert_eq!(status_of(&w.pool, old_failed).await, None);
    assert_eq!(status_of(&w.pool, kept).await.as_deref(), Some("ready"));
    assert!(w.store.objects.lock().unwrap().contains_key(&kept_key));
    assert_eq!(status_of(&w.pool, young).await.as_deref(), Some("ready"));
    assert_eq!(status_of(&w.pool, stuck).await.as_deref(), Some("ready"), "kept for the next run");
    assert_eq!(status_of(&w.pool, running).await.as_deref(), Some("active"));

    // Once the bucket answers again, the next run removes it.
    w.store.fail_delete.lock().unwrap().clear();
    let report = jobs::run_retention(&w.pool, w.store.as_ref(), 90).await.unwrap();
    assert_eq!(report.deleted, 1);
    assert_eq!(status_of(&w.pool, stuck).await, None);
}

/// Found in the live test (2026-12-13): a teacher who stops and starts again
/// within ~20 s was refused with `already_recording`, because the stopped row
/// stays `ending` until the reconcile loop runs. A start now settles that row
/// with LiveKit first; if the file is still being saved the answer says so.
#[tokio::test]
async fn start_right_after_stop() {
    let _g = GLOBAL.lock().await;
    let Some(w) = world().await else { return };
    let start = format!("/api/sessions/{}/recording/start", w.session_id);

    // The previous recording is still being saved: 409 recording_finishing.
    let (prev, _) = seed(&w, w.session_id, "ending", 0, false, 0, 1, Some("EG_prev")).await;
    w.recorder
        .known
        .lock()
        .unwrap()
        .insert("EG_prev".into(), snap("EG_prev", RecordingStatus::Ending));
    let r = req(&w, Method::POST, &start, None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "recording_finishing");
    assert_eq!(status_of(&w.pool, prev).await.as_deref(), Some("ending"));

    // LiveKit now reports it complete: the start settles it and goes ahead.
    let mut done = snap("EG_prev", RecordingStatus::Ready);
    done.size_bytes = 1234;
    w.recorder.known.lock().unwrap().insert("EG_prev".into(), done);
    let r = req(&w, Method::POST, &start, None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json);
    assert_eq!(status_of(&w.pool, prev).await.as_deref(), Some("ready"));
    assert_eq!(w.recorder.started.lock().unwrap().len(), 1);

    // A running (not ending) recording still answers already_recording.
    let r = req(&w, Method::POST, &start, None, &w.teacher).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.error(), "already_recording");
}
