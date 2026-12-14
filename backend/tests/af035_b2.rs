// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 phase B2 (plan 5.4, 5.8; build notes 1.4 "Join link", 1.6): the
//! life of a Meet room Afifa made, against the in-process fake Google: the
//! check before a حلقة (every row and error class), the open at the start
//! with its retry, the close at every kind of end, `meet_rest_access =
//! none`, the automatic start, the join change (students wait, the account
//! hint), «رابط جديد» during a حلقة, `meet_create_offered`, and that nothing
//! calls Google while the feature is off.
//!
//! Every test holds one lock and starts by retiring every Meet room left in
//! the shared database, so the jobs (which look at every حلقة) only see this
//! test's rooms. Needs `TEST_DATABASE_URL`; without it the tests pass
//! without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::fake_google::{FakeGoogleApi, FakePerson, CAL_SCOPE, MEET_SCOPE};
use common::*;
use maqraa::api::AppState;
use maqraa::google::meet_life;
use maqraa::google::GoogleConfig;

const PW: &str = "long-enough-password";
const PASTED: &str = "https://meet.google.com/pst-mlnk-abc";
/// Google account IDs are compared as text: a 25-digit one.
const TEACHER_SUB: &str = "1000000000000000000012345";
const OTHER_SUB: &str = "2000000000000000000067890";

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

const KEYS: [&str; 10] = [
    "meet_auto_mode",
    "calendar_sync_mode",
    "google_testers",
    "google_verified",
    "google_cap_guard_lifted",
    "meet_rest_access",
    "meet_attendance_enabled",
    "meet_attendance_auto_close_hours",
    "meet_self_confirm_absent",
    "meet_delivery_enabled",
];

fn random_key() -> [u8; 32] {
    let mut k = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut k);
    k
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct Space {
    id: Uuid,
    state: String,
    space_name: String,
    meeting_uri: String,
    access_type: String,
    last_error: Option<String>,
    checked_at: Option<DateTime<Utc>>,
    rest_closed: bool,
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    state: AppState,
    app: axum::Router,
    fake: FakeGoogleApi,
    teacher: Uuid,
    student: Uuid,
    student_email: String,
    admin: Uuid,
}

impl Fx {
    /// Meet API configured against a fresh fake, `meet_auto_mode = on`, a
    /// teacher connected for Meet (Google account [`TEACHER_SUB`]), a student
    /// and a super admin.
    async fn new() -> Option<Fx> {
        Fx::with(true, true).await
    }

    async fn with(configured: bool, connect: bool) -> Option<Fx> {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let pool = test_pool().await?;
        // Only this test's rooms exist for the jobs.
        sqlx::query(
            "UPDATE meet_spaces SET state = 'retired', retired_at = now() WHERE state <> 'retired'",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM google_grants")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM app_settings WHERE key = ANY($1)")
            .bind(KEYS)
            .execute(&pool)
            .await
            .unwrap();
        let fake = FakeGoogleApi::start().await;
        let mut cfg = default_config();
        cfg.public_base_url = "https://afifa.test".into();
        cfg.app_base_url = "https://afifa.test".into();
        let mut g = GoogleConfig::disabled();
        g.client_id = Some("test-client-id".into());
        g.client_secret = Some("test-client-secret".into());
        g.token_key = Some(random_key());
        fake.configure(&mut g);
        cfg.google = g;
        let st = state(pool.clone(), cfg.clone());
        let ap = app(st.clone());
        let (teacher, _) = insert_password_user(&pool, "teacher", PW).await;
        let (student, student_email) = insert_password_user(&pool, "student", PW).await;
        let (admin, _) = insert_password_user(&pool, "admin", PW).await;
        sqlx::query("UPDATE users SET email_verified_at = now() WHERE id = ANY($1)")
            .bind(vec![teacher, student, admin])
            .execute(&pool)
            .await
            .unwrap();
        let mut f = Fx {
            pool,
            cfg,
            state: st,
            app: ap,
            fake,
            teacher,
            student,
            student_email,
            admin,
        };
        f.set("meet_auto_mode", json!("on")).await;
        if connect {
            f.fake
                .set_identity(TEACHER_SUB, "teacher.google@example.com");
            let r = f.connect(f.teacher, MEET_SCOPE).await;
            assert_eq!(r.status, StatusCode::OK, "connect: {}", r.text);
        }
        if !configured {
            // The feature shipped off: no Meet API configuration.
            let mut cfg = f.cfg.clone();
            cfg.google = GoogleConfig::disabled();
            f.state = state(f.pool.clone(), cfg.clone());
            f.app = app(f.state.clone());
            f.cfg = cfg;
        }
        Some(f)
    }

    fn token(&self, id: Uuid, role: &str) -> String {
        maqraa::auth::jwt::create_token(id, role, &self.cfg.jwt_secret).unwrap()
    }

    async fn req(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        id: Uuid,
        role: &str,
    ) -> Reply {
        let bearer = format!("Bearer {}", self.token(id, role));
        call(
            &self.app,
            method,
            uri,
            body,
            &[
                ("x-real-ip", "10.35.2.1"),
                ("x-requested-with", "XmlHttpRequest"),
                ("authorization", &bearer),
            ],
        )
        .await
    }

    async fn set(&self, key: &str, value: Value) {
        maqraa::app_settings::set_json(&self.pool, key, value, None)
            .await
            .unwrap();
    }

    /// Connects `id` (a teacher) with the scopes the fake will report.
    async fn connect(&self, id: Uuid, scope: &str) -> Reply {
        self.fake.set_scope(&format!("openid email {scope}"));
        self.req(
            Method::POST,
            "/api/google/connect",
            Some(json!({"code": "4/one-time", "purpose": if scope.contains("meetings") { "meet" } else { "calendar" }})),
            id,
            "teacher",
        )
        .await
    }

    /// An online series of the teacher with Meet chosen.
    async fn room_of(&self, teacher: Uuid) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, timezone, venue) VALUES ($1, $2, $3, 'Asia/Muscat', 'google_meet')",
        )
        .bind(id)
        .bind(format!("سلسلة {}", &id.simple().to_string()[..4]))
        .bind(teacher)
        .execute(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
        )
        .bind(id)
        .bind(self.student)
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    /// A series with a room made by Afifa (closed at rest).
    async fn google_room(&self) -> Uuid {
        let room = self.room_of(self.teacher).await;
        let r = self
            .req(
                Method::POST,
                &format!("/api/rooms/{room}/meet-space"),
                Some(json!({})),
                self.teacher,
                "teacher",
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "meet-space: {}", r.text);
        room
    }

    /// A series with a pasted link.
    async fn pasted_room(&self) -> Uuid {
        let room = self.room_of(self.teacher).await;
        sqlx::query("UPDATE rooms SET meet_link = $2, meet_link_source = 'pasted' WHERE id = $1")
            .bind(room)
            .bind(PASTED)
            .execute(&self.pool)
            .await
            .unwrap();
        room
    }

    /// A حلقة starting `minutes` from now (negative: in the past).
    async fn session(&self, room: Uuid, minutes: i64, status: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
             VALUES ($1, $2, 60, $3::session_status) RETURNING id",
        )
        .bind(room)
        .bind(Utc::now() + Duration::minutes(minutes))
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn code(&self, room: Uuid) -> String {
        sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn join(&self, room: Uuid, id: Uuid, role: &str, start: bool) -> Reply {
        let code = self.code(room).await;
        let body = if start {
            json!({"start": true})
        } else {
            json!({})
        };
        self.req(
            Method::POST,
            &format!("/api/join/{code}"),
            Some(body),
            id,
            role,
        )
        .await
    }

    async fn join_student(&self, room: Uuid) -> Reply {
        self.join(room, self.student, "student", false).await
    }

    async fn start(&self, room: Uuid) -> Reply {
        let r = self.join(room, self.teacher, "teacher", true).await;
        assert_eq!(r.status, StatusCode::OK, "start: {}", r.text);
        r
    }

    /// The series' rooms (and its حلقات'), oldest first.
    async fn spaces(&self, room: Uuid) -> Vec<Space> {
        sqlx::query_as(
            "SELECT id, state, space_name, meeting_uri, access_type, last_error, checked_at, rest_closed \
             FROM meet_spaces WHERE room_id = $1 ORDER BY created_at",
        )
        .bind(room)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn active(&self, room: Uuid) -> Space {
        self.spaces(room)
            .await
            .into_iter()
            .rev()
            .find(|s| s.state == "active")
            .expect("an active room")
    }

    async fn room_link(&self, room: Uuid) -> Option<String> {
        sqlx::query_scalar("SELECT meet_link FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn status_of(&self, session: Uuid) -> (String, Option<DateTime<Utc>>) {
        sqlx::query_as("SELECT status::text, started_at FROM sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn audit_count(&self, action: &str, target: Uuid) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM audit_log WHERE action = $1 AND target_id = $2",
        )
        .bind(action)
        .bind(target)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Everything Google was asked, excluding the token endpoint.
    fn meet_calls(&self) -> usize {
        self.fake
            .calls()
            .iter()
            .filter(|c| c.path.starts_with("/v2/"))
            .count()
    }

    /// Forget the cached access token and make every refresh `invalid_grant`.
    fn kill_credential(&self) {
        self.state.meet.forget_token(self.teacher);
        self.fake.kill_refresh();
    }

    /// Clears `checked_at` so the check is due again.
    async fn uncheck(&self, space: Uuid) {
        sqlx::query("UPDATE meet_spaces SET checked_at = NULL WHERE id = $1")
            .bind(space)
            .execute(&self.pool)
            .await
            .unwrap();
    }
}

fn now() -> DateTime<Utc> {
    Utc::now()
}

#[track_caller]
fn no_meet(label: &str, v: &Value) {
    let text = v.to_string();
    assert!(
        !text.contains("meet.google.com"),
        "{label}: Meet address leaked: {text}"
    );
}

fn expected_url(link: &str, email: &str) -> String {
    format!(
        "{link}?authuser={}",
        email.replace('@', "%40").replace('+', "%2B")
    )
}

// ───────────────────────── the check before a حلقة ─────────────────────────

#[tokio::test]
async fn t_check_alive_notes_the_time_and_leaves_a_closed_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    f.session(room, 20, "scheduled").await;
    let sp = f.active(room).await;
    assert_eq!(sp.access_type, "TRUSTED");
    f.uncheck(sp.id).await;
    let patches = f.fake.count("patch_access");
    let touched = meet_life::run_prechecks(&f.state, now()).await;
    assert_eq!(touched, vec![sp.space_name.clone()]);
    let after = f.active(room).await;
    assert!(after.checked_at.is_some(), "checked_at noted");
    assert_eq!(after.access_type, "TRUSTED");
    assert_eq!(
        f.fake.count("patch_access"),
        patches,
        "no patch for a closed room"
    );
    // Once per حلقة: the next run does not ask Google again.
    let gets = f.fake.count("get_space");
    assert!(meet_life::run_prechecks(&f.state, now()).await.is_empty());
    assert_eq!(f.fake.count("get_space"), gets);
}

#[tokio::test]
async fn t_check_finds_it_open_at_rest_and_closes_it() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    f.session(room, 25, "scheduled").await;
    let sp = f.active(room).await;
    f.uncheck(sp.id).await;
    // She opened it in Meet herself.
    f.fake.set_access(&sp.space_name, "OPEN");
    meet_life::run_prechecks(&f.state, now()).await;
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("TRUSTED"));
    let after = f.active(room).await;
    assert_eq!(after.access_type, "TRUSTED");
    assert!(after.rest_closed);
}

#[tokio::test]
async fn t_check_copies_a_changed_address() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    f.session(room, 10, "scheduled").await;
    let sp = f.active(room).await;
    f.uncheck(sp.id).await;
    f.fake
        .set_meeting_uri(&sp.space_name, "https://meet.google.com/new-addr-ess");
    meet_life::run_prechecks(&f.state, now()).await;
    let after = f.active(room).await;
    assert_eq!(after.id, sp.id, "same room");
    assert_eq!(after.meeting_uri, "https://meet.google.com/new-addr-ess");
    assert_eq!(
        f.room_link(room).await.as_deref(),
        Some("https://meet.google.com/new-addr-ess")
    );
}

async fn lost_case(f: &Fx, how: &str) {
    let room = f.google_room().await;
    let session = f.session(room, 15, "scheduled").await;
    let sp = f.active(room).await;
    f.uncheck(sp.id).await;
    match how {
        "not_found" => f.fake.delete_space(&sp.space_name),
        _ => f.fake.fail("get_space", 403, 1),
    }
    let creates = f.fake.count("create_space");
    meet_life::run_prechecks(&f.state, now()).await;
    assert_eq!(
        f.fake.count("create_space"),
        creates + 1,
        "{how}: a new room"
    );
    let rows = f.spaces(room).await;
    let old = rows.iter().find(|r| r.id == sp.id).unwrap();
    // Fix pass 1 (review 8): the lost room is retired by its replacement,
    // so the admin card counts only rooms that still need attention.
    assert_eq!(old.state, "retired", "{how}");
    assert_eq!(old.last_error.as_deref(), Some(how));
    assert_eq!(
        maqraa::google::meet_space::counts(&f.pool)
            .await
            .unwrap()
            .lost,
        0,
        "{how}: nothing left lost"
    );
    let new = f.active(room).await;
    assert_ne!(new.id, sp.id);
    // The new room is closed until the start, and the link leads to it.
    assert_eq!(
        f.fake.access_of(&new.space_name).as_deref(),
        Some("TRUSTED")
    );
    assert_eq!(
        f.room_link(room).await.as_deref(),
        Some(new.meeting_uri.as_str())
    );
    // An audit row by the server, without the address.
    let (details, actor_role): (Value, String) = sqlx::query_as(
        "SELECT details, actor_role FROM audit_log WHERE action = 'venue_changed' AND target_id = $1 \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(details["reason"], "lost", "{details}");
    assert_eq!(actor_role, "system");
    no_meet("audit", &details);
    // An in-app notice to the أميرة (no e-mail), without the address.
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM in_app_notifications WHERE user_id = $1 AND kind = 'meet_space_replaced'",
    )
    .bind(f.teacher)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(payload["room_id"], json!(room));
    assert_eq!(payload["session_id"], json!(session));
    assert_eq!(payload["reason"], how);
    no_meet("notice", &payload);
    // Students notice nothing: before the start they wait, no address.
    let r = f.join_student(room).await;
    assert_eq!(r.json["state"], "wait_start", "{}", r.text);
    no_meet("student", &r.json);
}

#[tokio::test]
async fn t_check_not_found_makes_a_new_room_with_audit_and_notice() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    lost_case(&f, "not_found").await;
}

#[tokio::test]
async fn t_check_no_permission_makes_a_new_room_with_audit_and_notice() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    lost_case(&f, "no_permission").await;
}

#[tokio::test]
async fn t_check_dead_credential_unmanages_and_keeps_the_link() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    f.session(room, 10, "scheduled").await;
    let sp = f.active(room).await;
    f.uncheck(sp.id).await;
    f.kill_credential();
    meet_life::run_prechecks(&f.state, now()).await;
    let rows = f.spaces(room).await;
    assert_eq!(rows.last().unwrap().state, "unmanaged");
    assert_eq!(
        rows.last().unwrap().last_error.as_deref(),
        Some("invalid_grant")
    );
    assert_eq!(
        f.room_link(room).await.as_deref(),
        Some(sp.meeting_uri.as_str()),
        "link kept"
    );
    let status: String =
        sqlx::query_scalar("SELECT status FROM google_credentials WHERE user_id = $1")
            .bind(f.teacher)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(status, "error", "her status says reconnect");
    // Unmanaged = a pasted link: students enter when the window opens.
    let r = f.join_student(room).await;
    assert_eq!(r.json["state"], "enter", "{}", r.text);
    assert_eq!(
        r.json["url"].as_str(),
        Some(expected_url(&sp.meeting_uri, &f.student_email).as_str())
    );
    // No more checks of an unmanaged room.
    let calls = f.meet_calls();
    meet_life::run_prechecks(&f.state, now()).await;
    assert_eq!(f.meet_calls(), calls);
}

#[tokio::test]
async fn t_check_rate_limited_keeps_the_room_and_tries_next_run() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    f.session(room, 10, "scheduled").await;
    let sp = f.active(room).await;
    f.uncheck(sp.id).await;
    for status in [429, 503] {
        f.fake.fail("get_space", status, 1);
        meet_life::run_prechecks(&f.state, now()).await;
        let after = f.active(room).await;
        assert_eq!(after.id, sp.id, "{status}: kept");
        assert!(after.checked_at.is_none(), "{status}: not checked");
        assert_eq!(
            after.last_error.as_deref(),
            Some(if status == 429 {
                "rate_limited"
            } else {
                "unavailable"
            })
        );
    }
    meet_life::run_prechecks(&f.state, now()).await;
    let after = f.active(room).await;
    assert!(after.checked_at.is_some(), "checked on the next run");
    assert_eq!(after.last_error, None);
}

#[tokio::test]
async fn t_check_only_within_30_minutes() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    f.session(room, 45, "scheduled").await;
    let sp = f.active(room).await;
    f.uncheck(sp.id).await;
    let calls = f.meet_calls();
    assert!(meet_life::run_prechecks(&f.state, now()).await.is_empty());
    assert_eq!(f.meet_calls(), calls, "45 minutes away: not yet");
    assert_eq!(
        meet_life::run_prechecks(&f.state, now() + Duration::minutes(16)).await,
        vec![sp.space_name]
    );
}

// ───────────────────────── the start ─────────────────────────

#[tokio::test]
async fn t_start_opens_the_room_and_lets_students_through_with_the_hint() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;

    // Before the start: the student waits, no address, her account named.
    let r = f.join_student(room).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["state"], "wait_start");
    assert_eq!(r.json["mode"], "google_meet");
    assert!(r.json["url"].is_null());
    assert_eq!(r.json["same_account_email"], f.student_email.as_str());
    no_meet("student before the start", &r.json);
    // Her opening is written as her arrival (AF-030 for wait_start).
    let clicks: i32 = sqlx::query_scalar(
        "SELECT join_clicks FROM session_attendance WHERE session_id = $1 AND student_id = $2",
    )
    .bind(session)
    .bind(f.student)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(clicks, 1);
    // The status call (polled by the waiting page) agrees.
    let code = f.code(room).await;
    let st = f
        .req(
            Method::GET,
            &format!("/api/join/{code}/status"),
            None,
            f.student,
            "student",
        )
        .await;
    assert_eq!(st.json["state"], "wait_start");
    no_meet("status", &st.json);

    // The أميرة keeps AF-030's answer: the start button.
    let t = f.join(room, f.teacher, "teacher", false).await;
    assert_eq!(t.json["state"], "enter", "{}", t.text);
    assert_eq!(t.json["needs_start"], true);
    assert!(t.json["url"].is_null());
    // An observer (the admin) follows AF-030 too.
    let a = f.join(room, f.admin, "admin", false).await;
    assert_eq!(a.json["state"], "enter", "{}", a.text);
    assert_eq!(a.json["relation"], "observer");

    // She starts: the room opens, the start is written.
    let s = f.start(room).await;
    assert_eq!(s.json["meet_open"], "ok", "{}", s.text);
    assert_eq!(s.json["session"]["status"], "in_progress");
    assert_eq!(s.json["url"].as_str(), Some(sp.meeting_uri.as_str()));
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
    let (status, started_at) = f.status_of(session).await;
    assert_eq!(status, "in_progress");
    assert!(started_at.is_some_and(|t| (Utc::now() - t).num_seconds().abs() < 60));
    assert_eq!(f.active(room).await.access_type, "OPEN");

    // After the start: enter, with Google's account hint.
    let r = f.join_student(room).await;
    assert_eq!(r.json["state"], "enter", "{}", r.text);
    assert_eq!(
        r.json["url"].as_str(),
        Some(expected_url(&sp.meeting_uri, &f.student_email).as_str())
    );
    assert_eq!(r.json["same_account_email"], f.student_email.as_str());
    // The status call never carries the address.
    let st = f
        .req(
            Method::GET,
            &format!("/api/join/{code}/status"),
            None,
            f.student,
            "student",
        )
        .await;
    assert_eq!(st.json["state"], "enter");
    no_meet("status after start", &st.json);
}

#[tokio::test]
async fn t_pasted_links_keep_afa030s_answer_and_unmanaged_rooms_enter_with_the_hint() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    // A pasted link: enter as soon as the window opens, exactly as AF-030
    // (fix pass 1, review 4: no account hint, no same-account line).
    let room = f.pasted_room().await;
    f.session(room, 5, "scheduled").await;
    let r = f.join_student(room).await;
    assert_eq!(r.json["state"], "enter", "{}", r.text);
    assert_eq!(r.json["url"].as_str(), Some(PASTED));
    assert!(r.json.get("same_account_email").is_none(), "{}", r.text);
    // After the start, the same (no Google call for a pasted link).
    let calls = f.meet_calls();
    let s = f.start(room).await;
    assert!(s.json["meet_open"].is_null(), "{}", s.text);
    assert_eq!(f.meet_calls(), calls);
    let r = f.join_student(room).await;
    assert_eq!(r.json["state"], "enter");
    assert_eq!(r.json["url"].as_str(), Some(PASTED));
    assert!(r.json.get("same_account_email").is_none(), "{}", r.text);
    // A حلقة's own pasted link over the series' Google-made one: pasted
    // is the link in effect, so no hint either.
    let groom = f.google_room().await;
    let own = f.session(groom, 5, "scheduled").await;
    sqlx::query("UPDATE sessions SET meet_link = $2, meet_link_source = 'pasted' WHERE id = $1")
        .bind(own)
        .bind(PASTED)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.join_student(groom).await;
    assert_eq!(r.json["state"], "enter", "{}", r.text);
    assert_eq!(r.json["url"].as_str(), Some(PASTED));
    assert!(r.json.get("same_account_email").is_none(), "{}", r.text);
    sqlx::query("UPDATE sessions SET status = 'cancelled' WHERE id = $1")
        .bind(own)
        .execute(&f.pool)
        .await
        .unwrap();

    // An unmanaged Google-made room (she disconnected): enter, like pasted.
    let room2 = f.google_room().await;
    sqlx::query("UPDATE meet_spaces SET state = 'unmanaged' WHERE room_id = $1")
        .bind(room2)
        .execute(&f.pool)
        .await
        .unwrap();
    let other_teacher_session = f.session(room2, 5, "scheduled").await;
    let link = f.room_link(room2).await.unwrap();
    let r = f.join_student(room2).await;
    assert_eq!(r.json["state"], "enter", "{}", r.text);
    assert_eq!(
        r.json["url"].as_str(),
        Some(expected_url(&link, &f.student_email).as_str())
    );
    let _ = other_teacher_session;
}

#[tokio::test]
async fn t_teacher_start_through_the_join_link_on_a_managed_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, -5, "scheduled").await;
    let t = f.join(room, f.teacher, "teacher", false).await;
    assert_eq!(t.json["needs_start"], true, "{}", t.text);
    assert!(t.json["meet_open"].is_null());
    let s = f.start(room).await;
    assert_eq!(s.json["needs_start"], false);
    assert_eq!(s.json["meet_open"], "ok");
    assert_eq!(f.status_of(session).await.0, "in_progress");
}

#[tokio::test]
async fn t_put_start_opens_and_writes_started_at() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{session}"),
            Some(json!({"status": "in_progress"})),
            f.teacher,
            "teacher",
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet_open"], "ok");
    assert!(r.json.get("ended_previous").is_some());
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
    assert!(f.status_of(session).await.1.is_some());

    // An Afifa-room حلقة: started_at written too, meet_open null, no call.
    let plain = f.room_of(f.teacher).await;
    sqlx::query("UPDATE rooms SET venue = 'livekit' WHERE id = $1")
        .bind(plain)
        .execute(&f.pool)
        .await
        .unwrap();
    // End the first so the second may start.
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{session}"),
            Some(json!({"status": "completed"})),
            f.teacher,
            "teacher",
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(r.json["meet_open"].is_null());
    let s2 = f.session(plain, 5, "scheduled").await;
    let calls = f.meet_calls();
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{s2}"),
            Some(json!({"status": "in_progress"})),
            f.teacher,
            "teacher",
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(r.json["meet_open"].is_null());
    assert!(
        f.status_of(s2).await.1.is_some(),
        "started_at for every start"
    );
    assert_eq!(f.meet_calls(), calls);
}

#[tokio::test]
async fn t_open_fails_then_opens_on_the_retry() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    f.fake.fail("patch_access", 503, 1);
    let s = f.start(room).await;
    assert_eq!(s.json["meet_open"], "failed", "{}", s.text);
    // The حلقة started anyway, students are let through.
    assert_eq!(f.status_of(session).await.0, "in_progress");
    let r = f.join_student(room).await;
    assert_eq!(r.json["state"], "enter");
    assert_eq!(
        f.active(room).await.last_error.as_deref(),
        Some(meet_life::OPEN_PENDING)
    );
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("TRUSTED"));
    // The 2nd try (30 s later) opens it.
    let opened = meet_life::run_open_retries(&f.state, now() + Duration::seconds(30)).await;
    assert_eq!(opened, vec![session]);
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
    let after = f.active(room).await;
    assert_eq!(after.last_error, None);
    assert_eq!(after.access_type, "OPEN");
    // Nothing left to retry.
    let patches = f.fake.count("patch_access");
    assert!(
        meet_life::run_open_retries(&f.state, now() + Duration::seconds(60))
            .await
            .is_empty()
    );
    assert_eq!(f.fake.count("patch_access"), patches);
}

#[tokio::test]
async fn t_open_retry_gives_up_after_5_minutes() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    f.fake.fail("patch_access", 503, -1);
    let s = f.start(room).await;
    assert_eq!(s.json["meet_open"], "failed");
    let p0 = f.fake.count("patch_access");
    assert!(
        meet_life::run_open_retries(&f.state, now() + Duration::seconds(30))
            .await
            .is_empty()
    );
    assert!(
        meet_life::run_open_retries(&f.state, now() + Duration::minutes(4))
            .await
            .is_empty()
    );
    assert_eq!(
        f.fake.count("patch_access"),
        p0 + 2,
        "tried twice inside the 5 minutes"
    );
    assert!(
        meet_life::run_open_retries(&f.state, now() + Duration::minutes(6))
            .await
            .is_empty()
    );
    assert_eq!(
        f.fake.count("patch_access"),
        p0 + 2,
        "no try after 5 minutes"
    );
    assert_eq!(
        f.active(room).await.last_error.as_deref(),
        Some(meet_life::OPEN_FAILED)
    );
    assert!(
        meet_life::run_open_retries(&f.state, now() + Duration::minutes(7))
            .await
            .is_empty()
    );
    assert_eq!(f.fake.count("patch_access"), p0 + 2);
    f.fake.clear_failures();
    let _ = sp;
}

#[tokio::test]
async fn t_a_restart_keeps_a_pending_open_retry() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    f.fake.fail("patch_access", 503, 1);
    assert_eq!(f.start(room).await.json["meet_open"], "failed");
    // A new server process: nothing in memory but the database.
    let restarted = state(f.pool.clone(), f.cfg.clone());
    let opened = meet_life::run_open_retries(&restarted, now() + Duration::seconds(30)).await;
    assert_eq!(opened, vec![session]);
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
}

#[tokio::test]
async fn t_dead_credential_at_start_starts_and_unmanages() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    f.kill_credential();
    let s = f.start(room).await;
    assert_eq!(s.json["meet_open"], "unmanaged", "{}", s.text);
    assert_eq!(f.status_of(session).await.0, "in_progress");
    assert_eq!(f.spaces(room).await.last().unwrap().state, "unmanaged");
    // Students are let through to the same address.
    let r = f.join_student(room).await;
    assert_eq!(r.json["state"], "enter");
    assert_eq!(
        r.json["url"].as_str(),
        Some(expected_url(&sp.meeting_uri, &f.student_email).as_str())
    );
    // No retry for an unmanaged room.
    let calls = f.meet_calls();
    meet_life::run_open_retries(&f.state, now() + Duration::seconds(30)).await;
    assert_eq!(f.meet_calls(), calls);
}

#[tokio::test]
async fn t_room_lost_at_start_is_made_again_and_opened() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    f.fake.delete_space(&sp.space_name);
    let s = f.start(room).await;
    assert_eq!(s.json["meet_open"], "ok", "{}", s.text);
    let new = f.active(room).await;
    assert_ne!(new.id, sp.id);
    assert_eq!(
        f.fake.access_of(&new.space_name).as_deref(),
        Some("OPEN"),
        "running: left open"
    );
    let r = f.join_student(room).await;
    assert_eq!(
        r.json["url"].as_str(),
        Some(expected_url(&new.meeting_uri, &f.student_email).as_str())
    );
}

// ───────────────────────── the end ─────────────────────────

#[tokio::test]
async fn t_page_end_closes_the_room_and_marks_the_reading() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    f.start(room).await;
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{session}"),
            Some(json!({"status": "completed"})),
            f.teacher,
            "teacher",
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("TRUSTED"));
    assert_eq!(f.fake.count("end_active_conference"), 0, "never at an end");
    let after = f.active(room).await;
    assert_eq!(after.access_type, "TRUSTED");
    assert!(after.rest_closed);
    // Ended before its scheduled end: B3 reads at once.
    let (st, next): (Option<String>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT meet_attendance_state, meet_attendance_next_at FROM sessions WHERE id = $1",
    )
    .bind(session)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(st.as_deref(), Some("pending"));
    assert!(next.is_some_and(|t| (Utc::now() - t).num_seconds().abs() < 60));
}

#[tokio::test]
async fn t_page_end_after_the_scheduled_end_leaves_the_reading_to_its_clock() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, -70, "in_progress").await;
    let sp = f.active(room).await;
    f.fake.set_access(&sp.space_name, "OPEN");
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{session}"),
            Some(json!({"status": "completed"})),
            f.teacher,
            "teacher",
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("TRUSTED"));
    let (st, next): (Option<String>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT meet_attendance_state, meet_attendance_next_at FROM sessions WHERE id = $1",
    )
    .bind(session)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!((st, next), (None, None));
}

#[tokio::test]
async fn t_stale_job_end_closes_the_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, -200, "in_progress").await;
    let sp = f.active(room).await;
    f.fake.set_access(&sp.space_name, "OPEN");
    let done = maqraa::google::handlers::complete_stale_sessions(&f.state, now()).await;
    assert!(done.contains(&session));
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("TRUSTED"));
}

#[tokio::test]
async fn t_af039_end_of_a_forgotten_google_halaqa_closes_its_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    // Room 1: a forgotten حلقة (past its end, still in progress) in its open room.
    let room1 = f.google_room().await;
    let forgotten = f.session(room1, -90, "in_progress").await;
    let sp1 = f.active(room1).await;
    f.fake.set_access(&sp1.space_name, "OPEN");
    // Room 2: she starts her next حلقة.
    let room2 = f.google_room().await;
    f.session(room2, 5, "scheduled").await;
    let sp2 = f.active(room2).await;
    let s = f.start(room2).await;
    assert_eq!(
        s.json["ended_previous"]["id"],
        json!(forgotten),
        "{}",
        s.text
    );
    assert_eq!(f.status_of(forgotten).await.0, "completed");
    assert_eq!(
        f.fake.access_of(&sp1.space_name).as_deref(),
        Some("TRUSTED")
    );
    assert_eq!(f.fake.access_of(&sp2.space_name).as_deref(), Some("OPEN"));
}

#[tokio::test]
async fn t_af039_end_in_the_same_room_leaves_the_new_halaqa_open() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let forgotten = f.session(room, -90, "in_progress").await;
    f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    let s = f.start(room).await;
    assert_eq!(
        s.json["ended_previous"]["id"],
        json!(forgotten),
        "{}",
        s.text
    );
    assert_eq!(f.status_of(forgotten).await.0, "completed");
    // The series' room serves the new حلقة: it stays open.
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
}

// ───────────────────────── meet_rest_access = none ─────────────────────────

#[tokio::test]
async fn t_rest_access_none_never_patches() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    f.set("meet_rest_access", json!("none")).await;
    let room = f.google_room().await;
    let session = f.session(room, 10, "scheduled").await;
    let sp = f.active(room).await;
    assert_eq!(f.fake.count("patch_access"), 0, "not closed after creation");
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
    // The check finds it open: nothing to do.
    f.uncheck(sp.id).await;
    meet_life::run_prechecks(&f.state, now()).await;
    assert!(f.fake.count("get_space") > 0, "the room was checked");
    // Start: already open.
    let s = f.start(room).await;
    assert_eq!(s.json["meet_open"], "ok");
    // End: never closed.
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{session}"),
            Some(json!({"status": "completed"})),
            f.teacher,
            "teacher",
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.fake.count("patch_access"), 0, "no patch at all");
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
}

// ───────────────────────── the automatic start ─────────────────────────

fn person(kind: &'static str, user: Option<&str>, name: &str, left: bool) -> FakePerson {
    let start = (Utc::now() - Duration::minutes(3)).to_rfc3339();
    let end = left.then(|| (Utc::now() - Duration::minutes(1)).to_rfc3339());
    FakePerson {
        kind,
        user: user.map(str::to_string),
        display_name: name.into(),
        sessions: vec![(start, end)],
    }
}

fn conf_start() -> String {
    (Utc::now() - Duration::minutes(3)).to_rfc3339()
}

#[tokio::test]
async fn t_auto_start_when_her_own_account_is_in_the_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    f.fake.add_conference(
        &sp.space_name,
        &conf_start(),
        None,
        &[
            person("signed_in", Some(OTHER_SUB), "طالبة", false),
            person("signed_in", Some(TEACHER_SUB), "الأميرة", false),
        ],
    );
    let started = meet_life::run_auto_starts(&f.state, now()).await;
    assert_eq!(started, vec![session]);
    let (status, started_at) = f.status_of(session).await;
    assert_eq!(status, "in_progress");
    assert!(started_at.is_some());
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
    let (details, role): (Value, String) = sqlx::query_as(
        "SELECT details, actor_role FROM audit_log WHERE action = 'session_auto_started' AND target_id = $1",
    )
    .bind(session)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(details["matched_by"], "owner");
    assert_eq!(details["teacher_id"], json!(f.teacher));
    assert_eq!(role, "system");
    // Waiting students move on.
    let r = f.join_student(room).await;
    assert_eq!(r.json["state"], "enter");
    // Not twice.
    let calls = f.meet_calls();
    assert!(meet_life::run_auto_starts(&f.state, now()).await.is_empty());
    assert_eq!(
        f.meet_calls(),
        calls,
        "a started حلقة is not looked at again"
    );
    assert_eq!(f.audit_count("session_auto_started", session).await, 1);
}

#[tokio::test]
async fn t_auto_start_with_her_this_is_me_account() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, -10, "scheduled").await;
    let sp = f.active(room).await;
    let mine = "3000000000000000000000000000001";
    sqlx::query(
        "INSERT INTO meet_identities (room_id, google_user_id, user_id, known_as, confirmed_by) \
         VALUES ($1, $2, $3, 'teacher', $3)",
    )
    .bind(room)
    .bind(mine)
    .bind(f.teacher)
    .execute(&f.pool)
    .await
    .unwrap();
    f.fake.add_conference(
        &sp.space_name,
        &conf_start(),
        None,
        &[person("signed_in", Some(mine), "حسابي الآخر", false)],
    );
    assert_eq!(
        meet_life::run_auto_starts(&f.state, now()).await,
        vec![session]
    );
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'session_auto_started' AND target_id = $1",
    )
    .bind(session)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(details["matched_by"], "identity");
}

#[tokio::test]
async fn t_no_auto_start_with_only_students_or_after_she_left() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    // A student account marked as a student's, a guest, a phone, and the
    // أميرة who already left.
    sqlx::query(
        "INSERT INTO meet_identities (room_id, google_user_id, user_id, known_as) VALUES ($1, $2, $3, 'student')",
    )
    .bind(room)
    .bind(OTHER_SUB)
    .bind(f.student)
    .execute(&f.pool)
    .await
    .unwrap();
    f.fake.add_conference(
        &sp.space_name,
        &conf_start(),
        None,
        &[
            person("signed_in", Some(OTHER_SUB), "طالبة", false),
            person("anonymous", None, "ضيفة", false),
            person("phone", None, "هاتف", false),
            person("signed_in", Some(TEACHER_SUB), "الأميرة", true),
        ],
    );
    assert!(meet_life::run_auto_starts(&f.state, now()).await.is_empty());
    assert_eq!(f.status_of(session).await.0, "scheduled");
    // No meeting at all: one read, no list.
    let room2 = f.google_room().await;
    f.session(room2, 5, "scheduled").await;
    let lists = f.fake.count("list_participants");
    assert!(meet_life::run_auto_starts(&f.state, now()).await.is_empty());
    assert_eq!(
        f.fake.count("list_participants"),
        lists + 1,
        "only the room with a meeting"
    );
}

#[tokio::test]
async fn t_no_auto_start_outside_the_window_or_when_not_scheduled() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let later = f.session(room, 40, "scheduled").await;
    let sp = f.active(room).await;
    f.fake.add_conference(
        &sp.space_name,
        &conf_start(),
        None,
        &[person("signed_in", Some(TEACHER_SUB), "الأميرة", false)],
    );
    let calls = f.meet_calls();
    assert!(
        meet_life::run_auto_starts(&f.state, now()).await.is_empty(),
        "40 minutes before: no"
    );
    assert_eq!(f.meet_calls(), calls, "nothing asked outside the window");
    // 31 minutes after its scheduled end: the window is closed.
    assert!(
        meet_life::run_auto_starts(&f.state, now() + Duration::minutes(40 + 60 + 31))
            .await
            .is_empty()
    );
    assert_eq!(f.status_of(later).await.0, "scheduled");
    // Cancelled and completed حلقات are never started.
    for status in ["cancelled", "completed"] {
        sqlx::query("UPDATE sessions SET status = $2::session_status WHERE id = $1")
            .bind(later)
            .bind(status)
            .execute(&f.pool)
            .await
            .unwrap();
        assert!(
            meet_life::run_auto_starts(&f.state, now() + Duration::minutes(40))
                .await
                .is_empty()
        );
        assert_eq!(f.status_of(later).await.0, status);
    }
    // Inside the window it starts (control).
    sqlx::query("UPDATE sessions SET status = 'scheduled' WHERE id = $1")
        .bind(later)
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(
        meet_life::run_auto_starts(&f.state, now() + Duration::minutes(30)).await,
        vec![later]
    );
}

// ───────────────────────── «رابط جديد» during a حلقة ─────────────────────────

#[tokio::test]
async fn t_new_link_during_a_halaqa_opens_the_new_room_and_the_join_link_follows() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    f.session(room, 5, "scheduled").await;
    let old = f.active(room).await;
    f.start(room).await;
    f.fake
        .add_conference(&old.space_name, &conf_start(), None, &[]);
    let r = f
        .req(
            Method::POST,
            &format!("/api/rooms/{room}/meet-space"),
            Some(json!({})),
            f.teacher,
            "teacher",
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let new = f.active(room).await;
    assert_ne!(new.id, old.id);
    assert_eq!(
        f.fake.access_of(&new.space_name).as_deref(),
        Some("OPEN"),
        "opened at once"
    );
    assert_eq!(
        f.fake.access_of(&old.space_name).as_deref(),
        Some("TRUSTED"),
        "old closed"
    );
    assert_eq!(
        f.fake.count("end_active_conference"),
        1,
        "old meeting ended"
    );
    let r = f.join_student(room).await;
    assert_eq!(r.json["state"], "enter");
    assert_eq!(
        r.json["url"].as_str(),
        Some(expected_url(&new.meeting_uri, &f.student_email).as_str()),
        "the same Afifa link leads to the new room at once"
    );
}

// ───────────────────────── meet_create_offered ─────────────────────────

#[tokio::test]
async fn t_meet_create_offered_four_cases() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room_of(f.teacher).await;
    let session = f.session(room, 60, "scheduled").await;
    let offered = |r: &Reply| r.json["meet_create_offered"].as_bool();
    let read = |uri: String| {
        let f = &f;
        async move { f.req(Method::GET, &uri, None, f.admin, "admin").await }
    };
    let room_uri = format!("/api/rooms/{room}/venue");
    let session_uri = format!("/api/sessions/{session}/venue");
    // 1. On, connected with the Meet permission: offered (to staff, here the admin).
    for uri in [&room_uri, &session_uri] {
        let r = read(uri.clone()).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(offered(&r), Some(true), "{uri}");
    }
    // 2. The switch leaves her out: off, or test accounts without her.
    f.set("meet_auto_mode", json!("off")).await;
    assert_eq!(offered(&read(room_uri.clone()).await), Some(false));
    f.set("meet_auto_mode", json!("testers")).await;
    assert_eq!(offered(&read(session_uri.clone()).await), Some(false));
    f.set("google_testers", json!([f.teacher])).await;
    assert_eq!(offered(&read(session_uri.clone()).await), Some(true));
    f.set("meet_auto_mode", json!("on")).await;
    // 3. Her credential is dead.
    sqlx::query("UPDATE google_credentials SET status = 'error' WHERE user_id = $1")
        .bind(f.teacher)
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(offered(&read(room_uri.clone()).await), Some(false));
    // 4. Connected for the calendar only (no Meet permission).
    sqlx::query("UPDATE google_credentials SET status = 'active', scopes = $2 WHERE user_id = $1")
        .bind(f.teacher)
        .bind(format!("openid email {CAL_SCOPE}"))
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(offered(&read(room_uri.clone()).await), Some(false));
    assert_eq!(offered(&read(session_uri.clone()).await), Some(false));
    // And without the Meet API configuration: never.
    let Some(off) = Fx::with(false, true).await else {
        return;
    };
    let room = off.room_of(off.teacher).await;
    let r = off
        .req(
            Method::GET,
            &format!("/api/rooms/{room}/venue"),
            None,
            off.admin,
            "admin",
        )
        .await;
    assert_eq!(r.json["meet_create_offered"], false, "{}", r.text);
}

// ───────────────────────── shipped off ─────────────────────────

#[tokio::test]
async fn t_shipped_off_no_job_calls_google() {
    let _g = lock().lock().await;
    // Configured, but no room anywhere: no call from any job.
    let Some(f) = Fx::new().await else { return };
    let room = f.pasted_room().await;
    f.session(room, 5, "scheduled").await;
    let s = f.session(room, -200, "in_progress").await;
    let calls = f.meet_calls();
    let t = now();
    meet_life::run_prechecks(&f.state, t).await;
    meet_life::run_auto_starts(&f.state, t).await;
    meet_life::run_open_retries(&f.state, t).await;
    maqraa::google::handlers::complete_stale_sessions(&f.state, t).await;
    assert_eq!(f.status_of(s).await.0, "completed");
    assert_eq!(f.meet_calls(), calls, "no room: no call");

    // Rooms exist (made earlier) but the configuration is gone: no call.
    let room = f.google_room().await;
    let s1 = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    f.uncheck(sp.id).await;
    f.fake.add_conference(
        &sp.space_name,
        &conf_start(),
        None,
        &[person("signed_in", Some(TEACHER_SUB), "الأميرة", false)],
    );
    let mut cfg = f.cfg.clone();
    cfg.google = GoogleConfig::disabled();
    let off = state(f.pool.clone(), cfg);
    let calls = f.meet_calls();
    assert!(meet_life::run_prechecks(&off, t).await.is_empty());
    assert!(meet_life::run_auto_starts(&off, t).await.is_empty());
    assert!(meet_life::run_open_retries(&off, t).await.is_empty());
    assert_eq!(f.meet_calls(), calls);
    assert_eq!(f.status_of(s1).await.0, "scheduled");
    // The fake is not even reachable from `off`'s client: its Meet base is Google's.
    assert_ne!(off.config.google.meet_api_base, f.cfg.google.meet_api_base);
}

// ───────────────────────── a new أميرة, a finished مقرر ─────────────────────────

#[tokio::test]
async fn t_new_teacher_gets_her_room_when_connected_and_is_told_either_way() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    // A second أميرة, connected for Meet with her own Google account.
    let (t2, _) = insert_password_user(&f.pool, "teacher", PW).await;
    f.fake.set_identity(OTHER_SUB, "second.google@example.com");
    assert_eq!(f.connect(t2, MEET_SCOPE).await.status, StatusCode::OK);
    let room = f.google_room().await;
    let old = f.active(room).await;
    sqlx::query("UPDATE rooms SET teacher_id = $2 WHERE id = $1")
        .bind(room)
        .bind(t2)
        .execute(&f.pool)
        .await
        .unwrap();
    let n = maqraa::google::meet_space::on_teacher_changed(&f.state, room, f.teacher)
        .await
        .unwrap();
    assert_eq!(n, 1);
    let rows = f.spaces(room).await;
    assert_eq!(
        rows.iter().find(|r| r.id == old.id).unwrap().state,
        "retired"
    );
    assert_eq!(
        f.fake.access_of(&old.space_name).as_deref(),
        Some("TRUSTED")
    );
    let new = f.active(room).await;
    let owner: Uuid = sqlx::query_scalar("SELECT owner_id FROM meet_spaces WHERE id = $1")
        .bind(new.id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(owner, t2, "made in the new أميرة's account");
    assert_eq!(new.access_type, "TRUSTED", "closed until her first حلقة");
    assert_eq!(
        f.room_link(room).await.as_deref(),
        Some(new.meeting_uri.as_str())
    );
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM in_app_notifications WHERE user_id = $1 AND kind = 'meet_space_replaced'",
    )
    .bind(t2)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(payload["reason"], "teacher_changed");
    assert_eq!(payload["made"], true);
    no_meet("notice", &payload);

    // A third أميرة, not connected: the series is Meet without a link, and
    // she is told.
    let (t3, _) = insert_password_user(&f.pool, "teacher", PW).await;
    sqlx::query("UPDATE rooms SET teacher_id = $2 WHERE id = $1")
        .bind(room)
        .bind(t3)
        .execute(&f.pool)
        .await
        .unwrap();
    let creates = f.fake.count("create_space");
    maqraa::google::meet_space::on_teacher_changed(&f.state, room, t2)
        .await
        .unwrap();
    assert_eq!(
        f.fake.count("create_space"),
        creates,
        "nothing made for her"
    );
    assert_eq!(f.room_link(room).await, None);
    assert!(f.spaces(room).await.iter().all(|r| r.state == "retired"));
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM in_app_notifications WHERE user_id = $1 AND kind = 'meet_space_replaced'",
    )
    .bind(t3)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(payload["made"], false);
}

#[tokio::test]
async fn t_rooms_of_a_finished_course_are_retired_and_closed() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let course: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on, published_at) \
         VALUES ('مقرر ينتهي', '2029/2030', 'Asia/Muscat', '2029-12-01T04:00:00Z', '2029-12-20T04:00:00Z', \
         '2030-01-05', '2030-06-27', NOW()) RETURNING id",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let room = f.google_room().await;
    sqlx::query(
        "UPDATE rooms SET course_id = $2, series_state = 'confirmed', series_weekday = 1, \
         series_start_minute = 960, series_duration_minutes = 60 WHERE id = $1",
    )
    .bind(room)
    .bind(course)
    .execute(&f.pool)
    .await
    .unwrap();
    let sp = f.active(room).await;
    f.fake.set_access(&sp.space_name, "OPEN");
    // 23:59 Muscat on the last day: still teaching.
    let last_minute = "2030-06-27T19:59:00Z".parse::<DateTime<Utc>>().unwrap();
    assert_eq!(
        meet_life::retire_finished_courses(&f.state, last_minute).await,
        0
    );
    assert_eq!(f.spaces(room).await[0].state, "active");
    // Midnight after it: retired and closed.
    let midnight = "2030-06-27T20:00:00Z".parse::<DateTime<Utc>>().unwrap();
    assert_eq!(
        meet_life::retire_finished_courses(&f.state, midnight).await,
        1
    );
    assert_eq!(f.spaces(room).await[0].state, "retired");
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("TRUSTED"));
    assert_eq!(
        meet_life::retire_finished_courses(&f.state, midnight).await,
        0,
        "once"
    );
}

// ───────────────────────── fix pass 1 ─────────────────────────

impl Fx {
    async fn put_venue(&self, session: Uuid, body: Value) -> Reply {
        self.req(
            Method::PUT,
            &format!("/api/sessions/{session}/venue"),
            Some(body),
            self.teacher,
            "teacher",
        )
        .await
    }

    async fn admin_settings(&self, body: Value) -> Reply {
        self.req(
            Method::PUT,
            "/api/admin/settings",
            Some(body),
            self.admin,
            "admin",
        )
        .await
    }
}

/// Review 1: a حلقة started in the Afifa room and switched midway to the
/// series' Google-made room (the saved link, no new room) opens that room;
/// the venue answer says so.
#[tokio::test]
async fn t_fix1_a_switch_to_a_google_made_room_opens_it() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    // This week the series is held in the Afifa room, the Google link kept.
    sqlx::query("UPDATE rooms SET venue = 'livekit' WHERE id = $1")
        .bind(room)
        .execute(&f.pool)
        .await
        .unwrap();
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{session}"),
            Some(json!({"status": "in_progress"})),
            f.teacher,
            "teacher",
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        r.json["meet_open"].is_null(),
        "an Afifa-room start opens nothing"
    );
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("TRUSTED"));
    // «انتقلي إلى Google Meet» with the saved link.
    let r = f.put_venue(session, json!({"venue": "google_meet"})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["switched"], true, "{}", r.text);
    assert_eq!(r.json["meet_open"], "ok", "{}", r.text);
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
    assert_eq!(f.active(room).await.access_type, "OPEN");
    // A switch back to the Afifa room opens nothing (null).
    let r = f.put_venue(session, json!({"venue": "livekit"})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["switched"], true);
    assert!(r.json["meet_open"].is_null(), "{}", r.text);
    // The GET answer has no `meet_open`.
    let g = f
        .req(
            Method::GET,
            &format!("/api/sessions/{session}/venue"),
            None,
            f.teacher,
            "teacher",
        )
        .await;
    assert!(g.json.get("meet_open").is_none(), "{}", g.text);
}

/// Review 1, L2: the admin's Meet switch turned on moves a running حلقة
/// with a Google-made link to its room, which is opened.
#[tokio::test]
async fn t_fix1_the_admin_switch_on_opens_the_google_made_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    let r = f
        .admin_settings(json!({"meet_delivery_enabled": false}))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let s = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{session}"),
            Some(json!({"status": "in_progress"})),
            f.teacher,
            "teacher",
        )
        .await;
    assert_eq!(s.status, StatusCode::OK, "{}", s.text);
    assert!(s.json["meet_open"].is_null(), "{}", s.text);
    assert_eq!(f.status_of(session).await.0, "in_progress");
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("TRUSTED"));
    let r = f
        .admin_settings(json!({"meet_delivery_enabled": true}))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
}

/// Review 2: `meet_rest_access = none` means "make sure it is OPEN". Rooms
/// closed while the setting was TRUSTED are opened at the start, by the
/// check, and by the retry, which counts a room only when Google said OPEN.
#[tokio::test]
async fn t_fix1_rest_access_none_opens_rooms_left_closed() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    // Made (and closed) while the setting was TRUSTED.
    let room = f.google_room().await;
    f.session(room, 10, "scheduled").await;
    let sp = f.active(room).await;
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("TRUSTED"));
    f.set("meet_rest_access", json!("none")).await;
    // The start opens it.
    let s = f.start(room).await;
    assert_eq!(s.json["meet_open"], "ok", "{}", s.text);
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
    assert_eq!(f.active(room).await.access_type, "OPEN");

    // The check: Google reports TRUSTED (stored OPEN): patched OPEN.
    let room2 = f.google_room().await;
    f.session(room2, 20, "scheduled").await;
    let sp2 = f.active(room2).await;
    assert_eq!(sp2.access_type, "OPEN", "made open, never closed");
    // She closed it in Meet herself.
    f.fake.set_access(&sp2.space_name, "TRUSTED");
    f.uncheck(sp2.id).await;
    assert_eq!(
        f.fake.access_of(&sp2.space_name).as_deref(),
        Some("TRUSTED")
    );
    meet_life::run_prechecks(&f.state, now()).await;
    assert_eq!(f.fake.access_of(&sp2.space_name).as_deref(), Some("OPEN"));
    let after = f.active(room2).await;
    assert_eq!(after.access_type, "OPEN");
    assert!(!after.rest_closed);
}

/// Review 2: the retry with `none` asks Google, and a room Google keeps
/// closed is not reported as opened.
#[tokio::test]
async fn t_fix1_rest_access_none_retry_counts_only_an_open_answer() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    f.set("meet_rest_access", json!("none")).await;
    f.fake.fail("patch_access", 503, 1);
    let s = f.start(room).await;
    assert_eq!(s.json["meet_open"], "failed", "{}", s.text);
    // Google answers but keeps it closed: not opened, still pending.
    f.fake.set_open_allowed(false);
    let opened = meet_life::run_open_retries(&f.state, now() + Duration::seconds(30)).await;
    assert!(opened.is_empty(), "TRUSTED is not open");
    assert_eq!(
        f.active(room).await.last_error.as_deref(),
        Some(meet_life::OPEN_PENDING)
    );
    f.fake.set_open_allowed(true);
    let opened = meet_life::run_open_retries(&f.state, now() + Duration::seconds(60)).await;
    assert_eq!(opened, vec![session]);
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
}

/// `(idle-in-transaction sessions holding an advisory lock, advisory locks
/// granted)` in the test database now.
async fn lock_probe(pool: &PgPool) -> (i64, i64) {
    let idle: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM pg_stat_activity a WHERE a.datname = current_database() \
         AND a.state = 'idle in transaction' AND EXISTS (SELECT 1 FROM pg_locks l \
           WHERE l.pid = a.pid AND l.locktype = 'advisory' AND l.granted)",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let held: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM pg_locks l JOIN pg_database d ON d.oid = l.database \
         WHERE l.locktype = 'advisory' AND l.granted AND d.datname = current_database()",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    (idle, held)
}

/// Review 5: while Google is asked to make a room (a press of «رابط جديد»,
/// and the server replacing a lost room) the target is locked, but no
/// transaction is held open; the lock is gone afterwards.
#[tokio::test]
async fn t_fix1_no_transaction_held_while_google_makes_a_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room_of(f.teacher).await;
    f.fake.set_create_delay(1500);
    let probe = async {
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        lock_probe(&f.pool).await
    };
    let uri = format!("/api/rooms/{room}/meet-space");
    let (r, (idle, held)) = tokio::join!(
        f.req(Method::POST, &uri, Some(json!({})), f.teacher, "teacher"),
        probe
    );
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(idle, 0, "a press holds no transaction across Google");
    assert!(held >= 1, "the target is locked meanwhile");
    assert_eq!(lock_probe(&f.pool).await.1, 0, "released");

    // The server replacing a lost room (the check before a حلقة).
    f.session(room, 15, "scheduled").await;
    let sp = f.active(room).await;
    f.uncheck(sp.id).await;
    f.fake.delete_space(&sp.space_name);
    let probe = async {
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        lock_probe(&f.pool).await
    };
    let (_, (idle, held)) = tokio::join!(meet_life::run_prechecks(&f.state, now()), probe);
    assert_eq!(idle, 0, "the server holds no transaction across Google");
    assert!(held >= 1, "the target is locked meanwhile");
    assert_eq!(lock_probe(&f.pool).await.1, 0, "released");
    assert_ne!(f.active(room).await.id, sp.id, "a new room");
    f.fake.set_create_delay(0);
}

/// Review 7: a disconnect makes her rooms `unmanaged`; when she connects
/// again with the Meet permission, each room Google still knows under it is
/// managed again and closed at rest (left alone while a حلقة runs in it); a
/// room Google no longer has stays unmanaged.
#[tokio::test]
async fn t_fix1_reconnecting_takes_her_unmanaged_rooms_back() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let idle = f.google_room().await;
    f.session(idle, 60, "scheduled").await;
    let busy = f.google_room().await;
    f.session(busy, -10, "in_progress").await;
    let gone = f.google_room().await;
    let (sp_idle, sp_busy, sp_gone) = (
        f.active(idle).await,
        f.active(busy).await,
        f.active(gone).await,
    );
    let r = f
        .req(Method::DELETE, "/api/google", None, f.teacher, "teacher")
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    for room in [idle, busy, gone] {
        assert_eq!(f.spaces(room).await[0].state, "unmanaged");
    }
    // Meanwhile: she opened one in Meet, one runs a حلقة, one was deleted.
    f.fake.set_access(&sp_idle.space_name, "OPEN");
    f.fake.set_access(&sp_busy.space_name, "OPEN");
    f.fake.delete_space(&sp_gone.space_name);
    let r = f.connect(f.teacher, MEET_SCOPE).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let back = f.spaces(idle).await;
    assert_eq!(back[0].state, "active", "managed again");
    assert_eq!(back[0].last_error, None);
    assert_eq!(
        f.fake.access_of(&sp_idle.space_name).as_deref(),
        Some("TRUSTED")
    );
    assert!(back[0].rest_closed);
    assert_eq!(f.spaces(busy).await[0].state, "active");
    assert_eq!(
        f.fake.access_of(&sp_busy.space_name).as_deref(),
        Some("OPEN"),
        "a running حلقة keeps it open"
    );
    assert_eq!(f.spaces(gone).await[0].state, "unmanaged");
    // Students of the idle series wait on Afifa's page again.
    sqlx::query(
        "UPDATE sessions SET scheduled_at = now() + interval '5 minutes' WHERE room_id = $1",
    )
    .bind(idle)
    .execute(&f.pool)
    .await
    .unwrap();
    let j = f.join_student(idle).await;
    assert_eq!(j.json["state"], "wait_start", "{}", j.text);
}

/// Review 9: a running حلقة cancelled on its page goes through the end path:
/// its Google-made room is closed (and no attendance reading is asked for a
/// cancelled حلقة).
#[tokio::test]
async fn t_fix1_cancelling_a_running_halaqa_closes_its_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.google_room().await;
    let session = f.session(room, 5, "scheduled").await;
    let sp = f.active(room).await;
    f.start(room).await;
    assert_eq!(f.fake.access_of(&sp.space_name).as_deref(), Some("OPEN"));
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{session}"),
            Some(json!({"status": "cancelled"})),
            f.teacher,
            "teacher",
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.status_of(session).await.0, "cancelled");
    assert_eq!(
        f.fake.access_of(&sp.space_name).as_deref(),
        Some("TRUSTED"),
        "closed as at any end"
    );
    assert_eq!(f.fake.count("end_active_conference"), 0);
    let st: Option<String> =
        sqlx::query_scalar("SELECT meet_attendance_state FROM sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(st, None);
    // No summary e-mails for a cancelled حلقة.
    let summaries: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM notifications WHERE template_key = 'session_summary' \
         AND recipient_user_id = $1",
    )
    .bind(f.student)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(summaries, 0);
}
