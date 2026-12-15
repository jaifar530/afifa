// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 phase B3 (plan 5.9, 9 step 5; build notes 1.4 "Attendance from
//! Meet", 1.6): attendance read from Google Meet, against the in-process fake
//! Google. Every case of the plan's "Automated tests, attendance" paragraph,
//! plus the additions of the B3 brief (W2's contract).
//!
//! Fixture: the super admin A, platform staff P, the مشرفة S1 of T1, a مشرفة
//! S2 of nobody, the أميرات T1 (connected to the fake with the Meet
//! permission; her Google account for Meet differs from her sign-in account,
//! both are hers) and T2, another Afifa user O (a student of no series here).
//! Each test makes its own series: a confirmed series of T1 in a published
//! مقرر (or a free halaqa), its room made by Afifa (`POST …/meet-space`), one
//! حلقة on Sunday 2030-01-06 16:00 UTC, 60 minutes, with seated students who
//! each have a Google account ID of 21 digits or more. The clock is moved
//! through the `now` given to the jobs.
//!
//! The settings are global, so every test holds one lock. Needs
//! `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Timelike, Utc};
use rand::{Rng, RngCore};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::fake_google::{FakeGoogleApi, FakePerson};
use common::*;
use maqraa::api::AppState;
use maqraa::attendance::meet::{self as m, ReadMode, ReadOutcome};
use maqraa::google::GoogleConfig;

const PW: &str = "long-enough-password";

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Settings this suite touches, reset at the start of each test.
const KEYS: [&str; 7] = [
    "meet_auto_mode",
    "meet_attendance_enabled",
    "meet_attendance_auto_close_hours",
    "meet_self_confirm_absent",
    "meet_delivery_enabled",
    "meet_rest_access",
    "google_testers",
];

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

/// 2030-01-06 at `hh:mm` UTC, as Google writes it.
fn t(hm: &str) -> String {
    format!("2030-01-06T{hm}:00Z")
}

fn at(hm: &str) -> DateTime<Utc> {
    utc(&t(hm))
}

const START: &str = "2030-01-06T16:00:00Z";

/// A Google account ID of 21 digits (never 0-led).
fn sub21() -> String {
    let mut r = rand::thread_rng();
    format!("1{:020}", r.gen_range(0..10_000_000_000_000_000_000u64))
}

/// A longer one (25 digits).
fn sub25() -> String {
    let mut r = rand::thread_rng();
    format!(
        "2{:012}{:012}",
        r.gen::<u64>() % 1_000_000_000_000,
        r.gen::<u64>() % 1_000_000_000_000
    )
}

fn random_key() -> [u8; 32] {
    let mut k = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut k);
    k
}

fn signed(sub: &str, name: &str, sessions: &[(&str, Option<&str>)]) -> FakePerson {
    FakePerson {
        kind: "signed_in",
        user: Some(sub.to_string()),
        display_name: name.to_string(),
        sessions: sessions.iter().map(|(s, e)| (t(s), e.map(t))).collect(),
    }
}

fn guest(name: &str, sessions: &[(&str, Option<&str>)]) -> FakePerson {
    FakePerson {
        kind: "anonymous",
        user: None,
        display_name: name.to_string(),
        sessions: sessions.iter().map(|(s, e)| (t(s), e.map(t))).collect(),
    }
}

fn phone(name: &str, sessions: &[(&str, Option<&str>)]) -> FakePerson {
    FakePerson {
        kind: "phone",
        ..guest(name, sessions)
    }
}

#[derive(Clone, Debug)]
struct Stu {
    id: Uuid,
    sub: String,
    name: String,
}

#[derive(Clone, Debug)]
struct Series {
    room: Uuid,
    session: Uuid,
    space: String,
    students: Vec<Stu>,
    start: DateTime<Utc>,
}

impl Series {
    fn st(&self, i: usize) -> &Stu {
        &self.students[i]
    }

    fn end(&self) -> DateTime<Utc> {
        self.start + Duration::minutes(60)
    }

    /// The first reading: end + 5 minutes.
    fn r1(&self) -> DateTime<Utc> {
        self.end() + Duration::minutes(5)
    }

    /// The last reading: end + 35 minutes.
    fn r2(&self) -> DateTime<Utc> {
        self.end() + Duration::minutes(35)
    }
}

#[derive(Clone)]
struct Opts {
    n: usize,
    course: bool,
    late_after: i32,
    min_pct: i16,
    start: DateTime<Utc>,
    names: Vec<String>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            n: 3,
            course: true,
            late_after: 10,
            min_pct: 50,
            start: utc(START),
            names: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    A,
    P,
    S1,
    S2,
    T1,
    T2,
    O,
}
use Who::*;

fn role(w: Who) -> &'static str {
    match w {
        A => "admin",
        P => "platform_staff",
        S1 | S2 => "supervisor",
        T1 | T2 => "teacher",
        O => "student",
    }
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    state: AppState,
    app: axum::Router,
    fake: FakeGoogleApi,
    ids: HashMap<Who, Uuid>,
    subs: HashMap<Who, String>,
    /// T1's Google account for Meet (the credential's `google_sub`).
    t1_meet_sub: String,
}

impl Fx {
    async fn new() -> Option<Fx> {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let pool = test_pool().await?;
        sqlx::query("DELETE FROM app_settings WHERE key = ANY($1)")
            .bind(KEYS)
            .execute(&pool)
            .await
            .unwrap();
        // Each test connects a new أميرة: keep Google's 100-user guard (80) out
        // of the way, as B1's suite does.
        sqlx::query("DELETE FROM google_grants")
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
        let mut state = state(pool.clone(), cfg.clone());
        state.venue_switch_grace = std::time::Duration::from_secs(3600);
        let app = app(state.clone());
        let mut ids = HashMap::new();
        let mut subs = HashMap::new();
        for w in [A, P, S1, S2, T1, T2, O] {
            let (id, _) = insert_password_user(&pool, role(w), PW).await;
            let sub = sub21();
            sqlx::query("UPDATE users SET email_verified_at = NOW(), name = $2, google_sub = $3 WHERE id = $1")
                .bind(id)
                .bind(format!("{w:?} الاسم"))
                .bind(&sub)
                .execute(&pool)
                .await
                .unwrap();
            ids.insert(w, id);
            subs.insert(w, sub);
        }
        sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
            .bind(ids[&T1])
            .bind(ids[&S1])
            .execute(&pool)
            .await
            .unwrap();
        let t1_meet_sub = sub21();
        // The jobs are global: earlier tests' حلقات (same database, other
        // fakes) are left out, and their remembered accounts removed.
        sqlx::query(
            "UPDATE sessions SET meet_attendance_state = 'none', meet_attendance_next_at = NULL \
             WHERE meet_attendance_state IS DISTINCT FROM 'none' AND (meet_attendance_state IS NOT NULL \
               OR EXISTS (SELECT 1 FROM meet_spaces ms WHERE ms.session_id = sessions.id \
                 OR (ms.session_id IS NULL AND ms.room_id = sessions.room_id)))",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM meet_identities")
            .execute(&pool)
            .await
            .unwrap();
        let f = Fx {
            pool,
            cfg,
            state,
            app,
            fake,
            ids,
            subs,
            t1_meet_sub,
        };
        f.set("meet_auto_mode", json!("on")).await;
        f.fake.set_identity(&f.t1_meet_sub, "t1.meet@example.com");
        let r = f
            .req(
                Method::POST,
                "/api/google/connect",
                Some(json!({"code": "4/one-time", "purpose": "meet"})),
                T1,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "connect: {}", r.text);
        Some(f)
    }

    fn id(&self, w: Who) -> Uuid {
        self.ids[&w]
    }

    fn sub(&self, w: Who) -> String {
        self.subs[&w].clone()
    }

    async fn req_as(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        id: Uuid,
        role: &str,
    ) -> Reply {
        let token = maqraa::auth::jwt::create_token(id, role, &self.cfg.jwt_secret).unwrap();
        let bearer = format!("Bearer {token}");
        call(
            &self.app,
            method,
            uri,
            body,
            &[
                ("authorization", &bearer),
                ("x-real-ip", "10.35.3.1"),
                ("x-requested-with", "XmlHttpRequest"),
            ],
        )
        .await
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, w: Who) -> Reply {
        self.req_as(method, uri, body, self.id(w), role(w)).await
    }

    async fn set(&self, key: &str, value: Value) {
        maqraa::app_settings::set_json(&self.pool, key, value, None)
            .await
            .unwrap();
    }

    async fn new_student(&self, name: &str, sub: &str) -> Uuid {
        let (id, _) = insert_password_user(&self.pool, "student", PW).await;
        sqlx::query(
            "UPDATE users SET email_verified_at = NOW(), name = $2, google_sub = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(name)
        .bind(sub)
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    async fn series(&self, n: usize) -> Series {
        self.series_with(Opts {
            n,
            ..Opts::default()
        })
        .await
    }

    /// A series of T1 with its room made by Afifa and one حلقة at `o.start`.
    async fn series_with(&self, o: Opts) -> Series {
        let course: Option<Uuid> = if o.course {
            Some(
                sqlx::query_scalar(
                    "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
                     teaching_starts_on, teaching_ends_on, published_at, late_after_minutes, meet_min_presence_percent) \
                     VALUES ('مقرر Meet', '2029/2030', 'Asia/Muscat', '2025-12-01T04:00:00Z', '2025-12-20T04:00:00Z', \
                     '2026-01-05', '2030-06-27', NOW(), $1, $2) RETURNING id",
                )
                .bind(o.late_after)
                .bind(o.min_pct)
                .fetch_one(&self.pool)
                .await
                .unwrap(),
            )
        } else {
            None
        };
        let room = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, course_id, delivery_mode, venue, series_state, \
             series_weekday, series_start_minute, series_duration_minutes, requires_approval, is_public, \
             website_listed, timezone, max_students) \
             VALUES ($1, $2, $3, $4, 'online', 'google_meet', $5, 0, 1200, 60, false, false, false, 'Asia/Muscat', 30)",
        )
        .bind(room)
        .bind(format!("سلسلة Meet {}", &room.simple().to_string()[..4]))
        .bind(self.id(T1))
        .bind(course)
        .bind(course.map(|_| "confirmed"))
        .execute(&self.pool)
        .await
        .unwrap();
        let r = self
            .req(
                Method::POST,
                &format!("/api/rooms/{room}/meet-space"),
                Some(json!({})),
                T1,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "meet-space: {}", r.text);
        let space: String = sqlx::query_scalar(
            "SELECT space_name FROM meet_spaces WHERE room_id = $1 AND state = 'active'",
        )
        .bind(room)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        // The room existed well before the حلقة.
        sqlx::query("UPDATE meet_spaces SET created_at = $2 WHERE room_id = $1")
            .bind(room)
            .bind(o.start - Duration::days(1))
            .execute(&self.pool)
            .await
            .unwrap();
        let mut students = Vec::new();
        for i in 0..o.n {
            let name = o
                .names
                .get(i)
                .cloned()
                .unwrap_or_else(|| format!("طالبة{i} سالم الهنائية"));
            let sub = if i % 2 == 0 { sub21() } else { sub25() };
            let id = self.new_student(&name, &sub).await;
            sqlx::query(
                "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
            )
            .bind(room)
            .bind(id)
            .execute(&self.pool)
            .await
            .unwrap();
            students.push(Stu { id, sub, name });
        }
        let session = self.session_in(room, &students, o.start).await;
        Series {
            room,
            session,
            space,
            students,
            start: o.start,
        }
    }

    /// A حلقة of `room` at `start` with rows for `students` (inserted while
    /// the حلقة is in the future: migration 077 skips empty rows of a past
    /// course حلقة, then moved).
    async fn session_in(&self, room: Uuid, students: &[Stu], start: DateTime<Utc>) -> Uuid {
        let session: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
             VALUES ($1, '2035-01-01T00:00:00Z', 60, 'scheduled') RETURNING id",
        )
        .bind(room)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        for s in students {
            sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended) VALUES ($1, $2, false)")
                .bind(session)
                .bind(s.id)
                .execute(&self.pool)
                .await
                .unwrap();
        }
        sqlx::query("UPDATE sessions SET scheduled_at = $2 WHERE id = $1")
            .bind(session)
            .bind(start)
            .execute(&self.pool)
            .await
            .unwrap();
        session
    }

    fn teacher(&self, sessions: &[(&str, Option<&str>)]) -> FakePerson {
        signed(&self.t1_meet_sub, "T1 Meet", sessions)
    }

    fn conf(&self, s: &Series, start: &str, end: Option<&str>, people: &[FakePerson]) -> String {
        self.fake
            .add_conference(&s.space, &t(start), end.map(t).as_deref(), people)
    }

    async fn read(&self, session: Uuid, now: DateTime<Utc>) -> ReadOutcome {
        m::read_session(&self.state, session, ReadMode::Scheduled, now)
            .await
            .unwrap()
    }

    async fn sheet(&self, session: Uuid, w: Who) -> Value {
        let r = self
            .req(
                Method::GET,
                &format!("/api/sessions/{session}/attendance-sheet"),
                None,
                w,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "sheet: {}", r.text);
        r.json
    }

    async fn meet(&self, session: Uuid) -> Value {
        self.sheet(session, T1).await["meet"].clone()
    }

    async fn act(&self, session: Uuid, action: &str, body: Value, w: Who) -> Reply {
        self.req(
            Method::POST,
            &format!("/api/sessions/{session}/meet-attendance/{action}"),
            Some(body),
            w,
        )
        .await
    }

    /// `(status, source, marked_by, present_seconds, matched_by)` of a row.
    async fn row(
        &self,
        session: Uuid,
        student: Uuid,
    ) -> (
        Option<String>,
        Option<String>,
        Option<Uuid>,
        Option<i32>,
        Option<String>,
    ) {
        sqlx::query_as(
            "SELECT status, attendance_source, marked_by, present_seconds, matched_by FROM session_attendance \
             WHERE session_id = $1 AND student_id = $2",
        )
        .bind(session)
        .bind(student)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn status(&self, session: Uuid, student: Uuid) -> Option<String> {
        self.row(session, student).await.0
    }

    /// `(state, next_at, tries, confirmed_how, confirmed_at)` of a حلقة.
    async fn reading(
        &self,
        session: Uuid,
    ) -> (
        Option<String>,
        Option<DateTime<Utc>>,
        i16,
        Option<String>,
        Option<DateTime<Utc>>,
    ) {
        sqlx::query_as(
            "SELECT meet_attendance_state, meet_attendance_next_at, meet_attendance_tries, attendance_confirmed_how, \
             attendance_confirmed_at FROM sessions WHERE id = $1",
        )
        .bind(session)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn notices(&self, w: Who, kind: &str, session: Uuid) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT payload FROM in_app_notifications WHERE user_id = $1 AND kind = $2 \
             AND payload->>'session_id' = $3::text",
        )
        .bind(self.id(w))
        .bind(kind)
        .bind(session)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// The participant card (P) of the sheet whose display name is `name`.
    fn card<'a>(meet: &'a Value, name: &str) -> &'a Value {
        meet["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["display_name"] == name)
            .unwrap_or_else(|| panic!("no card {name}: {meet}"))
    }

    async fn put_status(&self, session: Uuid, rows: Value, confirm: bool, w: Who) -> Reply {
        self.req(
            Method::PUT,
            &format!("/api/sessions/{session}/attendance-sheet"),
            Some(json!({ "rows": rows, "confirm": confirm })),
            w,
        )
        .await
    }
}

fn ids_of(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

// ───────────────────────── migration ─────────────────────────

#[tokio::test]
async fn t_migration_094_runs_twice_and_accepts_waiting() {
    let _g = lock().lock().await;
    let Some(pool) = test_pool().await else {
        return;
    };
    let sql = include_str!("../migrations/094_meet_attendance_waiting.sql");
    sqlx::raw_sql(sql).execute(&pool).await.expect("second run");
    sqlx::raw_sql(sql).execute(&pool).await.expect("third run");
    // B2's value and ours are both accepted.
    let def: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conname = 'sessions_meet_attendance_state_check'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for v in ["pending", "waiting", "read", "none"] {
        assert!(def.contains(v), "{def}");
    }
    // 092's unique key (record, participant) is gone; the per-حلقة index replaces it.
    let uniques: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM pg_constraint WHERE conrelid = 'meet_participants'::regclass AND contype = 'u'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(uniques, 0);
    let idx: bool = sqlx::query_scalar(
        "SELECT to_regclass('public.meet_participants_session_record_participant') IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(idx);
}

/// Fix pass 1: migration 095 (the reader's failed tries in a row) runs
/// again without harm; the column starts at 0.
#[tokio::test]
async fn t_migration_095_runs_twice() {
    let _g = lock().lock().await;
    let Some(pool) = test_pool().await else {
        return;
    };
    let sql = include_str!("../migrations/095_meet_attendance_failures.sql");
    sqlx::raw_sql(sql).execute(&pool).await.expect("second run");
    sqlx::raw_sql(sql).execute(&pool).await.expect("third run");
    let def: Option<String> = sqlx::query_scalar(
        "SELECT column_default FROM information_schema.columns \
         WHERE table_name = 'sessions' AND column_name = 'meet_attendance_failures'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(def.as_deref(), Some("0"));
}

// ───────────────────────── who is who ─────────────────────────

/// IDs are compared as text: a 21-digit and a 25-digit one are found; one
/// that is equal as a number but not as text (leading zeros) is not.
#[tokio::test]
async fn t_ids_compared_as_text_21_digits_and_longer() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(3).await;
    assert_eq!(s.st(0).sub.len(), 21);
    assert_eq!(s.st(1).sub.len(), 25);
    // Her account is stored with two leading zeros; Google reports the number without them.
    let zeros = format!("00{}", sub21());
    sqlx::query("UPDATE users SET google_sub = $2 WHERE id = $1")
        .bind(s.st(2).id)
        .bind(&zeros)
        .execute(&f.pool)
        .await
        .unwrap();
    let stripped = zeros.trim_start_matches('0').to_string();
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            signed(&s.st(1).sub, "b", &[("16:00", Some("17:00"))]),
            signed(&stripped, "c?", &[("16:00", Some("17:00"))]),
        ],
    );
    assert!(matches!(
        f.read(s.session, s.r1()).await,
        ReadOutcome::Found { .. }
    ));
    assert_eq!(
        f.status(s.session, s.st(0).id).await.as_deref(),
        Some("present")
    );
    assert_eq!(
        f.status(s.session, s.st(1).id).await.as_deref(),
        Some("present")
    );
    assert_eq!(f.status(s.session, s.st(2).id).await, None);
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT google_user_id FROM meet_participants WHERE session_id = $1 AND google_user_id IS NOT NULL ORDER BY 1",
    )
    .bind(s.session)
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert!(stored.contains(&s.st(1).sub), "kept as text, all 25 digits");
    let meet = f.meet(s.session).await;
    assert_eq!(Fx::card(&meet, "c?")["category"], "unregistered");
}

/// Each of the seven rows of plan 5.9.2.
#[tokio::test]
async fn t_each_of_the_seven_rows() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let names = ["أسماء خالد", "بشرى علي", "جميلة سعيد", "ريم سالم الحارثية"]
        .map(String::from)
        .to_vec();
    let s = f
        .series_with(Opts {
            n: 4,
            names,
            ..Opts::default()
        })
        .await;
    // Row 3: an account remembered for C, and one remembered as T1's own.
    let remembered_c = sub25();
    let remembered_t = sub21();
    for (gid, user, known) in [
        (&remembered_c, s.st(2).id, "student"),
        (&remembered_t, f.id(T1), "teacher"),
    ] {
        sqlx::query("INSERT INTO meet_identities (room_id, google_user_id, user_id, known_as) VALUES ($1, $2, $3, $4)")
            .bind(s.room)
            .bind(gid)
            .bind(user)
            .bind(known)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    let unregistered = sub21();
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            // Row 1: the room's owner account, and her own sign-in account.
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&f.sub(T1), "T1 sign-in", &[("16:00", Some("16:30"))]),
            // Row 2.
            signed(&s.st(0).sub, "Asma", &[("16:00", Some("17:00"))]),
            // Row 3.
            signed(&remembered_c, "Jamila 2", &[("16:00", Some("17:00"))]),
            signed(&remembered_t, "T1 other", &[("16:05", Some("16:10"))]),
            // Row 4: her مشرفة and the super admin.
            signed(&f.sub(S1), "S1", &[("16:10", Some("16:20"))]),
            signed(&f.sub(A), "Admin", &[("16:15", Some("16:20"))]),
            // Row 5.
            signed(&f.sub(O), "O user", &[("16:00", Some("16:30"))]),
            // Row 6.
            signed(&unregistered, "Fatma A.", &[("16:01", Some("16:59"))]),
            // Row 7.
            guest("أم ريم", &[("16:03", Some("16:58"))]),
            phone("+968 9xx", &[("16:05", Some("16:30"))]),
        ],
    );
    assert!(matches!(
        f.read(s.session, s.r1()).await,
        ReadOutcome::Found {
            confirmed: false,
            ..
        }
    ));
    let a = f.row(s.session, s.st(0).id).await;
    assert_eq!(
        (a.0.as_deref(), a.1.as_deref(), a.2, a.4.as_deref()),
        (Some("present"), Some(m::SOURCE), None, Some("google_id"))
    );
    let c = f.row(s.session, s.st(2).id).await;
    assert_eq!(
        (c.0.as_deref(), c.4.as_deref()),
        (Some("present"), Some("remembered"))
    );
    assert_eq!(f.status(s.session, s.st(1).id).await, None);
    assert_eq!(f.status(s.session, s.st(3).id).await, None);
    let teachers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM meet_participants WHERE session_id = $1 AND matched_as = 'teacher'",
    )
    .bind(s.session)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(teachers, 3, "rows 1 and 3 of the أميرة");
    let meet = f.meet(s.session).await;
    assert_eq!(meet["state"], "read");
    assert_eq!(meet["teacher_recognised"], true);
    let staff = meet["staff_visitors"].as_array().unwrap();
    assert_eq!(staff.len(), 2, "{meet}");
    assert!(staff.iter().any(|v| v["kind"] == "supervisor"));
    assert!(staff.iter().any(|v| v["kind"] == "admin"));
    let parts = meet["participants"].as_array().unwrap();
    assert_eq!(parts.len(), 4, "rows 5, 6 and the two of row 7: {meet}");
    let o = Fx::card(&meet, "O user");
    assert_eq!(o["category"], "other_user");
    assert_eq!(o["other_user_name"], "O الاسم");
    assert_eq!(o["can_remember"], false);
    let fa = Fx::card(&meet, "Fatma A.");
    assert_eq!(
        (
            fa["category"].as_str(),
            fa["kind"].as_str(),
            fa["can_remember"].as_bool()
        ),
        (Some("unregistered"), Some("signed_in"), Some(true))
    );
    let g = Fx::card(&meet, "أم ريم");
    assert_eq!(
        (g["category"].as_str(), g["kind"].as_str()),
        (Some("guest"), Some("anonymous"))
    );
    assert_eq!(
        g["suggestion"]["student_id"],
        json!(s.st(3).id),
        "«ربما» fits exactly one remaining student"
    );
    assert_eq!(g["present_seconds"], 55 * 60);
    assert_eq!(Fx::card(&meet, "+968 9xx")["kind"], "phone");
    assert_eq!(meet["summary"], json!({"recognised": 2, "total": 4}));
    let left: Vec<&Value> = meet["students"].as_array().unwrap().iter().collect();
    assert_eq!(left.len(), 2);
    assert!(left
        .iter()
        .all(|v| v["reason"] == "not_seen" && v["proposed"] == "absent"));
}

// ───────────────────────── the numbers ─────────────────────────

/// Two meetings in one window are joined; one that began before the window is
/// counted and cut; one wholly outside (before, or starting after the
/// window closed) is ignored.
#[tokio::test]
async fn t_two_meetings_joined_one_before_the_window_cut_one_outside_ignored() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(2).await;
    let (a, b) = (s.st(0).clone(), s.st(1).clone());
    f.conf(
        &s,
        "15:30",
        Some("16:30"),
        &[
            f.teacher(&[("15:30", Some("16:30"))]),
            signed(&a.sub, "a", &[("15:40", Some("16:30"))]),
        ],
    );
    f.conf(
        &s,
        "16:35",
        Some("17:00"),
        &[
            f.teacher(&[("16:35", Some("17:00"))]),
            signed(&a.sub, "a", &[("16:35", Some("17:00"))]),
        ],
    );
    f.conf(
        &s,
        "12:00",
        Some("13:00"),
        &[
            f.teacher(&[("12:00", Some("13:00"))]),
            signed(&b.sub, "b", &[("12:00", Some("13:00"))]),
        ],
    );
    f.conf(
        &s,
        "18:00",
        Some("18:30"),
        &[signed(&b.sub, "b", &[("18:00", Some("18:30"))])],
    );
    f.read(s.session, s.r1()).await;
    let row = f.row(s.session, a.id).await;
    // 15:45-16:30 (cut at the window's opening) + 16:35-17:00.
    assert_eq!(row.3, Some(70 * 60));
    assert_eq!(row.0.as_deref(), Some("present"));
    let b_row = f.row(s.session, b.id).await;
    assert_eq!(
        b_row.3, None,
        "the meetings outside the window are ignored: no time for her"
    );
    assert_eq!(
        b_row.0.as_deref(),
        Some("absent"),
        "everyone known: the sheet confirmed itself"
    );
    let records: i64 = sqlx::query_scalar("SELECT COUNT(DISTINCT conference_record)::bigint FROM meet_participants WHERE session_id = $1")
        .bind(s.session)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(records, 2);
    // The list asked Google for meetings started before the window closed.
    let q = f.fake.calls_of("list_conference_records");
    assert!(q.iter().all(|c| c.query.contains("start_time") && c.query.contains("2030-01-06T17%3A30%3A00Z")), "{q:?}");
    assert_eq!(f.meet(s.session).await["held_seconds"], 60 * 60);
}

/// Two devices at once count once, leaving and returning adds up, a session
/// with no end counts to the reading (and to the window's close at the last
/// reading), and a double join of one student across two meetings is one row.
#[tokio::test]
async fn t_two_devices_leave_and_return_an_open_session_and_a_double_join() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(4).await;
    let st: Vec<Stu> = s.students.clone();
    f.conf(
        &s,
        "16:00",
        None,
        &[
            f.teacher(&[("16:00", None)]),
            signed(
                &st[0].sub,
                "two devices",
                &[("16:00", Some("16:40")), ("16:20", Some("16:50"))],
            ),
            signed(
                &st[1].sub,
                "back",
                &[("16:00", Some("16:20")), ("16:30", Some("16:50"))],
            ),
            signed(&st[2].sub, "still in", &[("16:30", None)]),
            signed(
                &st[3].sub,
                "double",
                &[("16:00", Some("16:30")), ("16:10", Some("16:25"))],
            ),
        ],
    );
    f.conf(
        &s,
        "16:45",
        Some("17:00"),
        &[signed(&st[3].sub, "double", &[("16:45", Some("17:00"))])],
    );
    f.read(s.session, s.r1()).await;
    assert_eq!(f.row(s.session, st[0].id).await.3, Some(50 * 60));
    assert_eq!(
        f.status(s.session, st[2].id).await.as_deref(),
        Some("late"),
        "in at 16:30"
    );
    assert_eq!(f.row(s.session, st[1].id).await.3, Some(40 * 60));
    assert_eq!(
        f.row(s.session, st[2].id).await.3,
        Some(35 * 60),
        "16:30 to the reading at 17:05"
    );
    assert_eq!(
        f.row(s.session, st[3].id).await.3,
        Some(45 * 60),
        "16:00-16:30 and 16:45-17:00, the phone inside the laptop"
    );
    let (first, last): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT meet_first_joined_at, meet_last_left_at FROM session_attendance WHERE session_id = $1 AND student_id = $2",
    )
    .bind(s.session)
    .bind(st[2].id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        (first, last),
        (Some(at("16:30")), None),
        "still in: no leaving time"
    );
    let rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM session_attendance WHERE session_id = $1 AND student_id = $2",
    )
    .bind(s.session)
    .bind(st[3].id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(rows, 1);
    for i in [0, 1, 3] {
        assert_eq!(
            f.status(s.session, st[i].id).await.as_deref(),
            Some("present")
        );
    }
    // The last reading: the open session counts to the window's close (17:30).
    f.read(s.session, s.r2()).await;
    assert_eq!(f.row(s.session, st[2].id).await.3, Some(60 * 60));
}

/// The held time with the أميرة in the list (her start to her last leaving)
/// and without her (to the last person's leaving).
#[tokio::test]
async fn t_held_time_with_and_without_her() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(2).await;
    sqlx::query("UPDATE sessions SET started_at = $2 WHERE id = $1")
        .bind(s.session)
        .bind(at("16:05"))
        .execute(&f.pool)
        .await
        .unwrap();
    f.conf(
        &s,
        "16:00",
        Some("17:20"),
        &[
            f.teacher(&[("16:05", Some("16:45"))]),
            signed(&s.st(0).sub, "a", &[("16:05", Some("16:45"))]),
            signed(&s.st(1).sub, "b", &[("16:50", Some("17:20"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    let meet = f.meet(s.session).await;
    assert_eq!(
        meet["held_seconds"],
        40 * 60,
        "16:05 to her leaving at 16:45"
    );
    assert_eq!(meet["min_seconds"], 20 * 60);

    let w = f.series(2).await;
    let other = sub21();
    f.conf(
        &w,
        "16:00",
        Some("16:50"),
        &[
            signed(&other, "someone", &[("16:00", Some("16:20"))]),
            signed(&w.st(0).sub, "a", &[("16:00", Some("16:30"))]),
            signed(&w.st(1).sub, "b", &[("16:10", Some("16:50"))]),
        ],
    );
    f.read(w.session, w.r1()).await;
    let meet = f.meet(w.session).await;
    assert_eq!(meet["teacher_recognised"], false);
    assert_eq!(
        meet["held_seconds"],
        50 * 60,
        "the scheduled start to the last person leaving"
    );
    assert_eq!(
        f.status(w.session, w.st(0).id).await.as_deref(),
        Some("present"),
        "30 of 50 minutes"
    );
}

/// The minimum at its edge: exactly 50% counts, a second less is a leftover.
#[tokio::test]
async fn t_the_minimum_at_its_edge_and_a_short_stay_becomes_a_leftover() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(3).await;
    let mut b = signed(&s.st(1).sub, "b", &[]);
    b.sessions = vec![(t("16:00"), Some("2030-01-06T16:19:59Z".to_string()))];
    f.conf(
        &s,
        "16:00",
        Some("16:40"),
        &[
            f.teacher(&[("16:00", Some("16:40"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("16:20"))]),
            b,
        ],
    );
    f.read(s.session, s.r1()).await;
    assert_eq!(
        f.status(s.session, s.st(0).id).await.as_deref(),
        Some("present"),
        "20 of 40 minutes"
    );
    let b_row = f.row(s.session, s.st(1).id).await;
    assert_eq!(
        (b_row.0, b_row.3),
        (None, Some(1199)),
        "under the minimum: Google's facts, no status"
    );
    let meet = f.meet(s.session).await;
    let left = meet["students"].as_array().unwrap();
    assert_eq!(left.len(), 2, "«بقيت 2 من 3»: {meet}");
    let short = left
        .iter()
        .find(|v| v["student_id"] == json!(s.st(1).id))
        .unwrap();
    assert_eq!(
        (short["reason"].as_str(), short["present_seconds"].as_i64()),
        (Some("short_stay"), Some(1199))
    );
    let none = left
        .iter()
        .find(|v| v["student_id"] == json!(s.st(2).id))
        .unwrap();
    assert_eq!(
        (none["reason"].as_str(), none["present_seconds"].clone()),
        (Some("not_seen"), Value::Null)
    );
    assert_eq!(meet["summary"], json!({"recognised": 1, "total": 3}));
    assert_eq!(meet["min_seconds"], 1200);
    // The sheet proposes «غائبة» for the remaining ones.
    let sheet = f.sheet(s.session, T1).await;
    for r in sheet["rows"].as_array().unwrap() {
        if r["status"].is_null() {
            assert_eq!(r["proposed"], "absent");
        }
    }
    // The مقرر's own share: 75% of 40 minutes is 30.
    let s75 = f
        .series_with(Opts {
            n: 1,
            min_pct: 75,
            ..Opts::default()
        })
        .await;
    f.conf(
        &s75,
        "16:00",
        Some("16:40"),
        &[
            f.teacher(&[("16:00", Some("16:40"))]),
            signed(&s75.st(0).sub, "a", &[("16:00", Some("16:29"))]),
        ],
    );
    f.read(s75.session, s75.r1()).await;
    assert_eq!(f.status(s75.session, s75.st(0).id).await, None);
}

/// Lateness against the later of the scheduled start and her start.
#[tokio::test]
async fn t_lateness_against_the_later_of_the_two_starts() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(3).await;
    sqlx::query("UPDATE sessions SET started_at = $2 WHERE id = $1")
        .bind(s.session)
        .bind(at("16:12"))
        .execute(&f.pool)
        .await
        .unwrap();
    let mut late = signed(&s.st(1).sub, "b", &[]);
    late.sessions = vec![("2030-01-06T16:22:01Z".to_string(), Some(t("17:00")))];
    f.conf(
        &s,
        "15:50",
        Some("17:00"),
        &[
            f.teacher(&[("16:12", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:22", Some("17:00"))]),
            late,
            signed(&s.st(2).sub, "c", &[("15:50", Some("17:00"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    assert_eq!(
        f.status(s.session, s.st(0).id).await.as_deref(),
        Some("present"),
        "16:22 is the line"
    );
    assert_eq!(
        f.status(s.session, s.st(1).id).await.as_deref(),
        Some("late")
    );
    assert_eq!(
        f.status(s.session, s.st(2).id).await.as_deref(),
        Some("present"),
        "in before the start"
    );
    // Without her start the scheduled start is the reference.
    let w = f.series(1).await;
    f.conf(
        &w,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&w.st(0).sub, "a", &[("16:11", Some("17:00"))]),
        ],
    );
    f.read(w.session, w.r1()).await;
    assert_eq!(
        f.status(w.session, w.st(0).id).await.as_deref(),
        Some("late")
    );
}

// ───────────────────────── the sheet confirming itself ─────────────────────────

/// Confirms itself only when all four conditions hold; each missing in turn.
#[tokio::test]
async fn t_self_confirm_only_when_all_four_hold_each_missing_in_turn() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    // All hold: a meeting, her account, nobody unknown, nobody short.
    let s = f.series(3).await;
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            signed(&s.st(1).sub, "b", &[("16:20", Some("17:00"))]),
        ],
    );
    assert_eq!(
        f.read(s.session, s.r1()).await,
        ReadOutcome::Found {
            written: 2,
            confirmed: true
        }
    );
    let (state, next, _, how, confirmed) = f.reading(s.session).await;
    assert_eq!(
        (state.as_deref(), how.as_deref()),
        (Some("read"), Some("auto_matched"))
    );
    assert_eq!(confirmed, Some(s.r1()));
    assert_eq!(next, Some(s.r2()), "the last reading still comes");
    assert_eq!(
        f.status(s.session, s.st(1).id).await.as_deref(),
        Some("late")
    );
    let c = f.row(s.session, s.st(2).id).await;
    assert_eq!(
        (c.0.as_deref(), c.2),
        (Some("absent"), None),
        "the one not in the room is absent, marked by nobody"
    );
    assert_eq!(
        f.notices(T1, "meet_attendance_auto_confirmed", s.session)
            .await,
        vec![json!({"session_id": s.session, "room_id": s.room, "present": 2, "absent": 1})]
    );
    let sheet = f.sheet(s.session, T1).await;
    assert_eq!(sheet["state"], "confirmed");
    assert_eq!(sheet["meet"]["confirmed_how"], "auto_matched");
    // No e-mail for it.
    let mails: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM notifications WHERE recipient_user_id = $1 AND created_at > NOW() - interval '1 minute'")
        .bind(f.id(T1))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(mails, 0);

    // 1. No meeting.
    let n = f.series(1).await;
    assert_eq!(f.read(n.session, n.r1()).await, ReadOutcome::Empty);
    assert!(f.reading(n.session).await.4.is_none());
    // 2. Her account is not in it.
    let n = f.series(1).await;
    f.conf(
        &n,
        "16:00",
        Some("17:00"),
        &[signed(&n.st(0).sub, "a", &[("16:00", Some("17:00"))])],
    );
    assert_eq!(
        f.read(n.session, n.r1()).await,
        ReadOutcome::Found {
            written: 1,
            confirmed: false
        }
    );
    // 3. Someone unknown.
    let n = f.series(1).await;
    f.conf(
        &n,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&n.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            guest("ضيفة", &[("16:00", Some("16:10"))]),
        ],
    );
    assert_eq!(
        f.read(n.session, n.r1()).await,
        ReadOutcome::Found {
            written: 1,
            confirmed: false
        }
    );
    // 4. A student under the minimum.
    let n = f.series(2).await;
    f.conf(
        &n,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&n.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            signed(&n.st(1).sub, "b", &[("16:00", Some("16:05"))]),
        ],
    );
    assert_eq!(
        f.read(n.session, n.r1()).await,
        ReadOutcome::Found {
            written: 1,
            confirmed: false
        }
    );
    assert!(f.reading(n.session).await.4.is_none());
}

/// `meet_self_confirm_absent = false`: a student unaccounted for keeps the
/// sheet open; with everyone in the room it still confirms itself.
#[tokio::test]
async fn t_self_confirm_absent_off() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    f.set("meet_self_confirm_absent", json!(false)).await;
    let s = f.series(2).await;
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("17:00"))]),
        ],
    );
    assert_eq!(
        f.read(s.session, s.r1()).await,
        ReadOutcome::Found {
            written: 1,
            confirmed: false
        }
    );
    assert_eq!(f.status(s.session, s.st(1).id).await, None);
    let w = f.series(2).await;
    f.conf(
        &w,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&w.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            signed(&w.st(1).sub, "b", &[("16:00", Some("17:00"))]),
        ],
    );
    assert_eq!(
        f.read(w.session, w.r1()).await,
        ReadOutcome::Found {
            written: 2,
            confirmed: true
        }
    );
}

// ───────────────────────── her own account ─────────────────────────

/// Her account unrecognised: the held time falls back to the last person, no
/// self-confirm; «هذه أنا» (the أميرة only) makes her recognised, the
/// minimum follows, and the next حلقة knows her by itself.
#[tokio::test]
async fn t_this_is_me_and_her_account_unrecognised() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(2).await;
    let hers = sub21();
    f.conf(
        &s,
        "16:00",
        Some("16:50"),
        &[
            signed(&hers, "Teacher at home", &[("16:00", Some("16:40"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("16:22"))]),
            signed(&s.st(1).sub, "b", &[("16:00", Some("16:50"))]),
        ],
    );
    assert_eq!(
        f.read(s.session, s.r1()).await,
        ReadOutcome::Found {
            written: 1,
            confirmed: false
        }
    );
    let meet = f.meet(s.session).await;
    assert_eq!(meet["teacher_recognised"], false);
    assert_eq!(meet["held_seconds"], 50 * 60);
    assert_eq!(
        f.status(s.session, s.st(0).id).await,
        None,
        "22 of 50 minutes"
    );
    let card = Fx::card(&meet, "Teacher at home");
    assert_eq!(card["can_remember"], true);
    let pid = card["id"].as_str().unwrap().to_string();
    for w in [S1, A, T2] {
        let r = f
            .act(s.session, "this-is-me", json!({"participant_id": pid}), w)
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?}: {}", r.text);
    }
    let r = f
        .act(s.session, "this-is-me", json!({"participant_id": pid}), T1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet"]["teacher_recognised"], true);
    assert_eq!(r.json["meet"]["held_seconds"], 40 * 60);
    assert_eq!(r.json["meet"]["participants"], json!([]));
    assert_eq!(
        f.status(s.session, s.st(0).id).await.as_deref(),
        Some("present"),
        "22 of 40 minutes"
    );
    let known: String = sqlx::query_scalar(
        "SELECT known_as FROM meet_identities WHERE room_id = $1 AND google_user_id = $2",
    )
    .bind(s.room)
    .bind(&hers)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(known, "teacher");
    // The next حلقة of the series: recognised by itself (row 3).
    let next = f
        .session_in(s.room, &s.students, s.start + Duration::days(7))
        .await;
    f.fake.add_conference(
        &s.space,
        "2030-01-13T16:00:00Z",
        Some("2030-01-13T17:00:00Z"),
        &[FakePerson {
            kind: "signed_in",
            user: Some(hers.clone()),
            display_name: "Teacher at home".into(),
            sessions: vec![(
                "2030-01-13T16:00:00Z".into(),
                Some("2030-01-13T17:00:00Z".into()),
            )],
        }],
    );
    f.read(next, s.r1() + Duration::days(7)).await;
    assert_eq!(f.meet(next).await["teacher_recognised"], true);
}

// ───────────────────────── the leftovers screen ─────────────────────────

/// Assign with and without "remember", for a guest (two entries with one
/// typed name are one card) and for another Afifa user (no remember).
#[tokio::test]
async fn t_assign_with_and_without_remember_for_a_guest_and_another_user() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let names = ["أسماء خالد", "بشرى علي", "جميلة سعيد", "ريم سالم الحارثية"]
        .map(String::from)
        .to_vec();
    let s = f
        .series_with(Opts {
            n: 4,
            names,
            ..Opts::default()
        })
        .await;
    let x = sub25();
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&x, "Asma phone", &[("16:00", Some("17:00"))]),
            guest("أم ريم", &[("16:00", Some("16:30"))]),
            guest("ام  ريم", &[("16:35", Some("17:00"))]),
            signed(&f.sub(O), "O user", &[("16:00", Some("17:00"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    let meet = f.meet(s.session).await;
    assert_eq!(meet["participants"].as_array().unwrap().len(), 3);
    let g = Fx::card(&meet, "أم ريم").clone();
    assert_eq!(ids_of(&g["ids"]).len(), 2, "one card for one typed name");
    assert_eq!(g["can_remember"], false);
    assert_eq!(g["present_seconds"], 55 * 60);
    // «نعم، هي»: the guest is ريم (remember asked, but a guest has no account).
    let r = f
        .act(
            s.session,
            "assign",
            json!({"participant_id": g["id"], "student_id": s.st(3).id, "remember": true}),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet"]["participants"].as_array().unwrap().len(), 2);
    let d = f.row(s.session, s.st(3).id).await;
    assert_eq!(
        (d.0.as_deref(), d.3, d.4.as_deref(), d.2),
        (Some("present"), Some(55 * 60), Some("teacher"), None)
    );
    let resolved: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM meet_participants WHERE session_id = $1 AND resolution = 'assigned' AND matched_user_id = $2")
        .bind(s.session)
        .bind(s.st(3).id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(resolved, 2, "the whole group");
    // A signed-in account nobody has, remembered for A.
    let card = Fx::card(&r.json["meet"], "Asma phone").clone();
    let r = f
        .act(
            s.session,
            "assign",
            json!({"participant_id": card["id"], "student_id": s.st(0).id, "remember": true}),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Another Afifa user: for this حلقة only, whatever "remember" says.
    let card = Fx::card(&r.json["meet"], "O user").clone();
    let r = f
        .act(
            s.session,
            "assign",
            json!({"participant_id": card["id"], "student_id": s.st(1).id, "remember": true}),
            S1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet"]["participants"], json!([]));
    assert_eq!(
        r.json["meet"]["summary"],
        json!({"recognised": 3, "total": 4})
    );
    let ident: Vec<(String, Uuid)> =
        sqlx::query_as("SELECT google_user_id, user_id FROM meet_identities WHERE room_id = $1")
            .bind(s.room)
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert_eq!(ident, vec![(x.clone(), s.st(0).id)]);
    let list = f
        .req(
            Method::GET,
            &format!("/api/rooms/{}/meet-identities", s.room),
            None,
            T1,
        )
        .await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(
        list.json.as_array().unwrap().len(),
        1,
        "a bare array: {}",
        list.text
    );
    assert_eq!(list.json[0]["google_user_id"], x.as_str());
    assert_eq!(list.json[0]["student_id"], json!(s.st(0).id));
    assert_eq!(list.json[0]["known_as"], "student");
    assert_eq!(
        list.json[0]["display_name"], "Asma phone",
        "the name Google showed"
    );
    // Without remember: nothing stored.
    let w = f.series(1).await;
    let y = sub21();
    f.conf(
        &w,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&y, "y", &[("16:00", Some("17:00"))]),
        ],
    );
    f.read(w.session, w.r1()).await;
    let card = Fx::card(&f.meet(w.session).await, "y").clone();
    let r = f
        .act(
            w.session,
            "assign",
            json!({"participant_id": card["id"], "student_id": w.st(0).id, "remember": false}),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let n: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM meet_identities WHERE room_id = $1")
            .bind(w.room)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(n, 0);
    // The next حلقة recognises the remembered account.
    let next = f
        .session_in(s.room, &s.students, s.start + Duration::days(7))
        .await;
    f.fake.add_conference(
        &s.space,
        "2030-01-13T16:00:00Z",
        Some("2030-01-13T17:00:00Z"),
        &[
            FakePerson {
                kind: "signed_in",
                user: Some(f.t1_meet_sub.clone()),
                display_name: "T".into(),
                sessions: vec![(
                    "2030-01-13T16:00:00Z".into(),
                    Some("2030-01-13T17:00:00Z".into()),
                )],
            },
            FakePerson {
                kind: "signed_in",
                user: Some(x.clone()),
                display_name: "Asma phone".into(),
                sessions: vec![(
                    "2030-01-13T16:00:00Z".into(),
                    Some("2030-01-13T17:00:00Z".into()),
                )],
            },
        ],
    );
    f.read(next, s.r1() + Duration::days(7)).await;
    let a = f.row(next, s.st(0).id).await;
    assert_eq!(
        (a.0.as_deref(), a.4.as_deref()),
        (Some("present"), Some("remembered"))
    );
    // Refusals: a participant who is not unknown, one that is not there.
    let teacher_part: Uuid = sqlx::query_scalar(
        "SELECT id FROM meet_participants WHERE session_id = $1 AND matched_as = 'teacher' LIMIT 1",
    )
    .bind(w.session)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let r = f
        .act(
            w.session,
            "assign",
            json!({"participant_id": teacher_part, "student_id": w.st(0).id}),
            T1,
        )
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::CONFLICT, "participant_not_unknown")
    );
    let r = f
        .act(
            w.session,
            "assign",
            json!({"participant_id": Uuid::new_v4(), "student_id": w.st(0).id}),
            T1,
        )
        .await;
    assert_eq!((r.status, r.error()), (StatusCode::NOT_FOUND, "not_found"));
}

/// «ليست من طالباتي»: «غير مسجّلة», the notice of 5.8 point 5 to the أميرة.
#[tokio::test]
async fn t_not_mine_and_its_notice() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(1).await;
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            guest("زائرة", &[("16:10", Some("16:20"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    let card = Fx::card(&f.meet(s.session).await, "زائرة").clone();
    let r = f
        .act(
            s.session,
            "not-mine",
            json!({"participant_id": card["id"]}),
            S1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet"]["participants"], json!([]));
    assert_eq!(r.json["meet"]["unregistered_count"], 1);
    assert_eq!(
        f.notices(T1, "meet_attendance_unregistered", s.session)
            .await,
        vec![json!({"session_id": s.session, "room_id": s.room})]
    );
    assert!(f
        .notices(S1, "meet_attendance_unregistered", s.session)
        .await
        .is_empty());
}

/// «ليست هي» / «تراجع» undoes an assignment (and its remembered account);
/// a remembered account recognised by itself can be undone the same way;
/// «إزالة» on the series' list removes one; on a confirmed sheet the row
/// becomes absent by the person.
#[tokio::test]
async fn t_not_her_and_removing_a_remembered_account() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(2).await;
    let x = sub21();
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&x, "x", &[("16:00", Some("17:00"))]),
            signed(&s.st(1).sub, "b", &[("16:00", Some("17:00"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    let card = Fx::card(&f.meet(s.session).await, "x").clone();
    let r = f
        .act(
            s.session,
            "assign",
            json!({"participant_id": card["id"], "student_id": s.st(0).id, "remember": true}),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        f.status(s.session, s.st(0).id).await.as_deref(),
        Some("present")
    );
    // «تراجع».
    let r = f
        .act(s.session, "not-her", json!({"student_id": s.st(0).id}), T1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        f.row(s.session, s.st(0).id).await,
        (None, None, None, None, None),
        "the row is open again"
    );
    assert_eq!(
        r.json["meet"]["participants"].as_array().unwrap().len(),
        1,
        "the card is back"
    );
    let n: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM meet_identities WHERE room_id = $1")
            .bind(s.room)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(n, 0, "the remembered account is forgotten");
    // Nothing to undo for a student recognised by her own account.
    let r = f
        .act(s.session, "not-her", json!({"student_id": s.st(1).id}), T1)
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::CONFLICT, "nothing_to_undo")
    );

    // A remembered account, recognised by itself the next week, then «ليست هي».
    sqlx::query(
        "INSERT INTO meet_identities (room_id, google_user_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(s.room)
    .bind(&x)
    .bind(s.st(0).id)
    .execute(&f.pool)
    .await
    .unwrap();
    let next = f
        .session_in(s.room, &s.students, s.start + Duration::days(7))
        .await;
    f.fake.add_conference(
        &s.space,
        "2030-01-13T16:00:00Z",
        Some("2030-01-13T17:00:00Z"),
        &[
            FakePerson {
                kind: "signed_in",
                user: Some(f.t1_meet_sub.clone()),
                display_name: "T".into(),
                sessions: vec![(
                    "2030-01-13T16:00:00Z".into(),
                    Some("2030-01-13T17:00:00Z".into()),
                )],
            },
            FakePerson {
                kind: "signed_in",
                user: Some(x.clone()),
                display_name: "x".into(),
                sessions: vec![(
                    "2030-01-13T16:00:00Z".into(),
                    Some("2030-01-13T17:00:00Z".into()),
                )],
            },
        ],
    );
    // The guard of the first week: no confirm there (b is fine, a is open).
    let r = f.read(next, s.r1() + Duration::days(7)).await;
    assert!(
        matches!(
            r,
            ReadOutcome::Found {
                confirmed: true,
                ..
            }
        ),
        "{r:?}: everyone known, the sheet confirms itself"
    );
    assert_eq!(
        f.row(next, s.st(0).id).await.4.as_deref(),
        Some("remembered")
    );
    // On the confirmed sheet «ليست هي» turns her row absent, by the person.
    let r = f
        .act(next, "not-her", json!({"student_id": s.st(0).id}), T1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let a = f.row(next, s.st(0).id).await;
    assert_eq!((a.0.as_deref(), a.2), (Some("absent"), Some(f.id(T1))));
    let audit: Value = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'attendance_changed' AND target_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(next)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        (audit["from"].as_str(), audit["to"].as_str()),
        (Some("present"), Some("absent")),
        "a person's correction is audited"
    );
    assert_eq!(Fx::card(&r.json["meet"], "x")["category"], "unregistered");

    // «إزالة» on the list.
    sqlx::query(
        "INSERT INTO meet_identities (room_id, google_user_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(s.room)
    .bind(&x)
    .bind(s.st(0).id)
    .execute(&f.pool)
    .await
    .unwrap();
    let uri = format!("/api/rooms/{}/meet-identities/{x}", s.room);
    let r = f.req(Method::DELETE, &uri, None, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.req(Method::DELETE, &uri, None, T1).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let list = f
        .req(
            Method::GET,
            &format!("/api/rooms/{}/meet-identities", s.room),
            None,
            T1,
        )
        .await;
    assert_eq!(list.json, json!([]));
}

/// A later reading never overwrites a row a person set (only Google's facts
/// are refreshed), and never lowers a written row.
#[tokio::test]
async fn t_a_reading_after_a_person_set_a_row() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(3).await;
    let r = f
        .put_status(
            s.session,
            json!([{"student_id": s.st(0).id, "status": "excused"}]),
            false,
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            signed(&s.st(1).sub, "b", &[("16:00", Some("17:00"))]),
            signed(&s.st(2).sub, "c", &[("16:00", Some("16:10"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    let a = f.row(s.session, s.st(0).id).await;
    assert_eq!(
        (a.0.as_deref(), a.2, a.3),
        (Some("excused"), Some(f.id(T1)), Some(3600)),
        "her choice stays; the facts are written"
    );
    // She changes B (written present) to absent; the last reading keeps it.
    let r = f
        .put_status(
            s.session,
            json!([{"student_id": s.st(1).id, "status": "absent"}]),
            false,
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    f.read(s.session, s.r2()).await;
    assert_eq!(
        f.status(s.session, s.st(1).id).await.as_deref(),
        Some("absent")
    );
    // A student who reached the minimum only later is written then.
    let w = f.series(1).await;
    f.conf(
        &w,
        "16:00",
        None,
        &[
            f.teacher(&[("16:00", None)]),
            signed(&w.st(0).sub, "a", &[("16:45", None)]),
        ],
    );
    f.read(w.session, w.r1()).await;
    assert_eq!(
        f.status(w.session, w.st(0).id).await,
        None,
        "20 of 60 minutes at 17:05"
    );
    f.read(w.session, w.r2()).await;
    assert_eq!(
        f.status(w.session, w.st(0).id).await.as_deref(),
        Some("late"),
        "45 minutes at the window's close"
    );
}

// ───────────────────────── closing by itself ─────────────────────────

/// The 48-hour close only where her account is in Google's list; never where
/// Google returned nothing; never with 0.
#[tokio::test]
async fn t_auto_close_only_where_her_account_is_in_the_list() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let with_her = f.series(2).await;
    f.conf(
        &with_her,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&with_her.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            guest("ضيفة", &[("16:00", Some("16:30"))]),
        ],
    );
    f.read(with_her.session, with_her.r1()).await;
    let without_her = f.series(1).await;
    f.conf(
        &without_her,
        "16:00",
        Some("17:00"),
        &[
            signed(&without_her.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            guest("ضيفة", &[("16:00", Some("16:30"))]),
        ],
    );
    f.read(without_her.session, without_her.r1()).await;
    let nothing = f.series(1).await;
    for now in [
        nothing.r1(),
        nothing.r2(),
        nothing.end() + Duration::hours(2),
        nothing.end() + Duration::hours(24),
    ] {
        f.read(nothing.session, now).await;
    }
    assert_eq!(f.reading(nothing.session).await.0.as_deref(), Some("none"));

    let end = with_her.end();
    assert_eq!(
        m::run_auto_close(&f.state, end + Duration::hours(47))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        m::run_auto_close(&f.state, end + Duration::hours(48))
            .await
            .unwrap(),
        1
    );
    let (_, _, _, how, confirmed) = f.reading(with_her.session).await;
    assert_eq!(
        (how.as_deref(), confirmed),
        (Some("auto_closed"), Some(end + Duration::hours(48)))
    );
    assert_eq!(
        f.status(with_her.session, with_her.st(1).id)
            .await
            .as_deref(),
        Some("absent")
    );
    let res: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT resolution FROM meet_participants WHERE session_id = $1 AND kind = 'anonymous'",
    )
    .bind(with_her.session)
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(res, vec![Some("not_registered".to_string())]);
    assert_eq!(
        f.notices(T1, "meet_attendance_unregistered", with_her.session)
            .await
            .len(),
        1
    );
    assert_eq!(
        f.meet(with_her.session).await["confirmed_how"],
        "auto_closed"
    );
    for s in [&without_her, &nothing] {
        assert!(f.reading(s.session).await.4.is_none(), "never closed");
    }
    assert_eq!(
        m::run_auto_close(&f.state, end + Duration::days(9))
            .await
            .unwrap(),
        0
    );
    // 0 = never.
    f.set("meet_attendance_auto_close_hours", json!(0)).await;
    let again = f.series(2).await;
    f.conf(
        &again,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            guest("ضيفة", &[("16:00", Some("16:30"))]),
        ],
    );
    f.read(again.session, again.r1()).await;
    assert_eq!(
        m::run_auto_close(&f.state, end + Duration::days(30))
            .await
            .unwrap(),
        0
    );
}

// ───────────────────────── Google returning nothing, refusing ─────────────────────────

/// Google returns nothing: tried again at 35 minutes, 2 hours and 24 hours,
/// then `none`, and the sheet is AF-030's (the link openings propose).
#[tokio::test]
async fn t_google_returning_nothing_retries_then_none_and_the_fallback_to_af030() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(2).await;
    sqlx::query(
        "INSERT INTO join_link_hits (room_id, session_id, user_id, relation, mode, outcome, hit_at) \
         VALUES ($1, $2, $3, 'student', 'google_meet', 'enter', $4)",
    )
    .bind(s.room)
    .bind(s.session)
    .bind(s.st(0).id)
    .bind(at("15:58"))
    .execute(&f.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE session_attendance SET attended = true, joined_at = $3 WHERE session_id = $1 AND student_id = $2")
        .bind(s.session)
        .bind(s.st(0).id)
        .bind(at("15:58"))
        .execute(&f.pool)
        .await
        .unwrap();
    // Before the end + 5 minutes the reader leaves it alone.
    assert_eq!(
        m::run_reader(&f.state, s.end() + Duration::minutes(4))
            .await
            .unwrap(),
        m::ReaderCounts::default()
    );
    let meet = f.meet(s.session).await;
    assert_eq!(
        (meet["state"].as_str(), meet["next_try_at"].as_str()),
        (Some("waiting"), Some("2030-01-06T17:05:00Z"))
    );
    let slots = [
        s.r1(),
        s.r2(),
        s.end() + Duration::hours(2),
        s.end() + Duration::hours(24),
    ];
    let nexts = [
        Some(s.r2()),
        Some(s.end() + Duration::hours(2)),
        Some(s.end() + Duration::hours(24)),
        None,
    ];
    for (i, (now, next)) in slots.iter().zip(nexts).enumerate() {
        let c = m::run_reader(&f.state, *now).await.unwrap();
        assert_eq!(c.empty, 1, "try {i}");
        let (state, next_at, tries, _, _) = f.reading(s.session).await;
        assert_eq!(next_at, next, "try {i}");
        assert_eq!(tries, i16::try_from(i + 1).unwrap());
        assert_eq!(
            state.as_deref(),
            Some(if next.is_some() { "pending" } else { "none" })
        );
        if next.is_some() {
            assert_eq!(
                f.meet(s.session).await["state"],
                "waiting",
                "nothing shown as failed before the last try"
            );
        }
        // Between the slots nothing is asked.
        assert_eq!(
            m::run_reader(&f.state, *now + Duration::minutes(1))
                .await
                .unwrap()
                .empty,
            0
        );
    }
    assert_eq!(f.fake.count("list_conference_records"), 4);
    let sheet = f.sheet(s.session, T1).await;
    assert_eq!(sheet["meet"]["state"], "none");
    let rows = sheet["rows"].as_array().unwrap();
    let a = rows
        .iter()
        .find(|r| r["student_id"] == json!(s.st(0).id))
        .unwrap();
    assert_eq!(
        a["proposed"], "present",
        "AF-030's first opening is her arrival"
    );
    assert!(
        m::run_reader(&f.state, s.end() + Duration::hours(30))
            .await
            .unwrap()
            == m::ReaderCounts::default()
    );
}

/// Google refusing (429, 503) or slow: tried again after a back-off (fix
/// pass 1, review 3: 5 minutes, longer when a try gets no further), nothing
/// shown as failed; refused until the give-up time: `none`.
#[tokio::test]
async fn t_google_refusing_is_retried_and_nothing_is_shown_failed() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(1).await;
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("17:00"))]),
        ],
    );
    f.fake.fail("list_conference_records", 503, 2);
    f.fake.fail("list_participant_sessions", 429, 1);
    let c = m::run_reader(&f.state, s.r1()).await.unwrap();
    assert_eq!(c.failed, 1);
    let (state, next, tries, _, _) = f.reading(s.session).await;
    assert_eq!(
        (state.as_deref(), next, tries),
        (Some("pending"), Some(s.r1() + Duration::minutes(5)), 0),
        "backed off 5 minutes, never the next run"
    );
    assert_eq!(f.meet(s.session).await["state"], "waiting");
    // Not asked again before then.
    let calls = f.fake.calls().len();
    let c = m::run_reader(&f.state, s.r1() + Duration::minutes(1))
        .await
        .unwrap();
    assert_eq!(c, m::ReaderCounts::default());
    assert_eq!(f.fake.calls().len(), calls, "no call inside the back-off");
    // Refused again without getting further: 10 minutes this time.
    let c = m::run_reader(&f.state, s.r1() + Duration::minutes(5))
        .await
        .unwrap();
    assert_eq!(c.failed, 1);
    assert_eq!(
        f.reading(s.session).await.1,
        Some(s.r1() + Duration::minutes(15))
    );
    // Refused on the sessions list (429) after getting the participants:
    // it got further, so 5 minutes again.
    let c = m::run_reader(&f.state, s.r1() + Duration::minutes(15))
        .await
        .unwrap();
    assert_eq!(c.failed, 1);
    assert_eq!(
        f.reading(s.session).await.1,
        Some(s.r1() + Duration::minutes(20))
    );
    assert_eq!(
        f.status(s.session, s.st(0).id).await,
        None,
        "nothing half-written"
    );
    let c = m::run_reader(&f.state, s.r1() + Duration::minutes(20))
        .await
        .unwrap();
    assert_eq!(c.read, 1);
    assert_eq!(
        f.status(s.session, s.st(0).id).await.as_deref(),
        Some("present")
    );
    // Refused for good: given up at 25 hours.
    let w = f.series(1).await;
    f.fake.fail("list_conference_records", 503, -1);
    m::run_reader(&f.state, w.r1()).await.unwrap();
    m::run_reader(&f.state, w.end() + Duration::hours(25))
        .await
        .unwrap();
    assert_eq!(f.reading(w.session).await.0.as_deref(), Some("none"));
    f.fake.clear_failures();
}

/// B2's early end (`waiting`, `next_at` = the end) is read at once, without
/// waiting for end + 5; the reader also finds a حلقة by the clock alone.
#[tokio::test]
async fn t_an_early_end_marked_by_b2_is_read_at_once() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(1).await;
    f.conf(
        &s,
        "16:00",
        Some("16:40"),
        &[
            f.teacher(&[("16:00", Some("16:40"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("16:40"))]),
        ],
    );
    sqlx::query("UPDATE sessions SET status = 'completed', meet_attendance_state = 'waiting', meet_attendance_next_at = $2 WHERE id = $1")
        .bind(s.session)
        .bind(at("16:40"))
        .execute(&f.pool)
        .await
        .unwrap();
    let c = m::run_reader(&f.state, at("16:41")).await.unwrap();
    assert_eq!(c.read, 1);
    let (state, next, _, _, confirmed) = f.reading(s.session).await;
    assert_eq!((state.as_deref(), next), (Some("read"), Some(s.r1())));
    assert_eq!(
        f.status(s.session, s.st(0).id).await.as_deref(),
        Some("present"),
        "written at once"
    );
    assert!(
        confirmed.is_none(),
        "AF-024's sheet is due only from the scheduled end"
    );
    // The first reading at end + 5: everything known, it confirms itself.
    let c = m::run_reader(&f.state, s.r1()).await.unwrap();
    assert_eq!((c.read, c.confirmed), (1, 1));
    let (_, next, _, how, confirmed) = f.reading(s.session).await;
    assert_eq!(
        (next, how.as_deref(), confirmed),
        (Some(s.r2()), Some("auto_matched"), Some(s.r1()))
    );
}

/// A حلقة switched from the Afifa room to Meet at 16:25 (AF-030): the
/// minimum is measured on the Meet part, and her arrival is the earliest of
/// her room entry and her Meet joining (not every student late).
#[tokio::test]
async fn t_a_switch_to_meet_midway() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(3).await;
    sqlx::query("UPDATE sessions SET started_at = $2, venue_changed_at = $3 WHERE id = $1")
        .bind(s.session)
        .bind(at("16:00"))
        .bind(at("16:25"))
        .execute(&f.pool)
        .await
        .unwrap();
    // The live room's writer: A in at 16:02, B at 16:20, C never.
    for (i, hm) in [(0, "16:02"), (1, "16:20")] {
        sqlx::query(
            "UPDATE session_attendance SET attended = true, joined_at = $3, attendance_source = 'livekit' \
             WHERE session_id = $1 AND student_id = $2",
        )
        .bind(s.session)
        .bind(s.st(i).id)
        .bind(at(hm))
        .execute(&f.pool)
        .await
        .unwrap();
    }
    f.conf(
        &s,
        "16:25",
        Some("17:00"),
        &[
            f.teacher(&[("16:25", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:26", Some("17:00"))]),
            signed(&s.st(1).sub, "b", &[("16:26", Some("17:00"))]),
            signed(&s.st(2).sub, "c", &[("16:26", Some("17:00"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    assert_eq!(
        f.meet(s.session).await["held_seconds"],
        35 * 60,
        "from the switch"
    );
    assert_eq!(
        f.status(s.session, s.st(0).id).await.as_deref(),
        Some("present"),
        "in the room at 16:02"
    );
    assert_eq!(
        f.status(s.session, s.st(1).id).await.as_deref(),
        Some("late"),
        "in the room at 16:20"
    );
    assert_eq!(
        f.status(s.session, s.st(2).id).await.as_deref(),
        Some("late"),
        "first seen in Meet at 16:26"
    );
}

/// One meeting in the series' room overlapping the windows of two حلقات
/// close together: each keeps its own rows, cut to its own window.
#[tokio::test]
async fn t_one_meeting_over_two_windows() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(1).await;
    let second = f
        .session_in(s.room, &s.students, s.start + Duration::minutes(75))
        .await;
    f.conf(
        &s,
        "16:00",
        Some("18:15"),
        &[
            f.teacher(&[("16:00", Some("18:15"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("18:15"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    f.read(second, s.r1() + Duration::minutes(75)).await;
    // Cut to each window: 16:00-17:30 and 17:00-18:15.
    for (sid, want) in [(s.session, 90 * 60), (second, 75 * 60)] {
        assert_eq!(f.row(sid, s.st(0).id).await.3, Some(want));
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM meet_participants WHERE session_id = $1",
        )
        .bind(sid)
        .fetch_one(&f.pool)
        .await
        .unwrap();
        assert_eq!(n, 2);
    }
    // The first حلقة's rows were not taken over by the second.
    let (first_from,): (Option<DateTime<Utc>>,) = sqlx::query_as(
        "SELECT meet_first_joined_at FROM session_attendance WHERE session_id = $1 AND student_id = $2",
    )
    .bind(second)
    .bind(s.st(0).id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        first_from,
        Some(at("17:00")),
        "cut to the second window (17:00)"
    );
}

/// A room replaced mid-حلقة («رابط جديد»): both rooms are read and her
/// times add up; time under a remembered account is added to her own.
#[tokio::test]
async fn t_a_replaced_room_and_a_remembered_account_add_up() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(2).await;
    // Made long ago (the press below is a new one, not a second press at once).
    sqlx::query("UPDATE meet_spaces SET created_at = '2025-01-01T00:00:00Z' WHERE room_id = $1")
        .bind(s.room)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f
        .req(
            Method::POST,
            &format!("/api/rooms/{}/meet-space", s.room),
            Some(json!({})),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let new_space: String = sqlx::query_scalar(
        "SELECT space_name FROM meet_spaces WHERE room_id = $1 AND state = 'active'",
    )
    .bind(s.room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_ne!(new_space, s.space);
    sqlx::query("UPDATE meet_spaces SET retired_at = $2 WHERE space_name = $1")
        .bind(&s.space)
        .bind(at("16:30"))
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE meet_spaces SET created_at = $2 WHERE space_name = $1")
        .bind(&new_space)
        .bind(at("16:29"))
        .execute(&f.pool)
        .await
        .unwrap();
    let x = sub21();
    sqlx::query(
        "INSERT INTO meet_identities (room_id, google_user_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(s.room)
    .bind(&x)
    .bind(s.st(1).id)
    .execute(&f.pool)
    .await
    .unwrap();
    f.conf(
        &s,
        "16:00",
        Some("16:30"),
        &[
            f.teacher(&[("16:00", Some("16:30"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("16:30"))]),
            signed(&s.st(1).sub, "b own", &[("16:00", Some("16:20"))]),
        ],
    );
    f.fake.add_conference(
        &new_space,
        &t("16:31"),
        Some(&t("17:00")),
        &[
            f.teacher(&[("16:31", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:31", Some("17:00"))]),
            signed(&x, "b other", &[("16:31", Some("16:50"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    assert_eq!(
        f.row(s.session, s.st(0).id).await.3,
        Some(59 * 60),
        "both rooms"
    );
    let b = f.row(s.session, s.st(1).id).await;
    assert_eq!(
        (b.0.as_deref(), b.3, b.4.as_deref()),
        (Some("present"), Some(39 * 60), Some("google_id"))
    );
}

// ───────────────────────── the sheet's save, refetch ─────────────────────────

/// «اعتماد» with participants still unassigned: they become «غير مسجّلة»
/// and the sheet is confirmed by the أميرة; «أعيدي الجلب» reads again and is
/// refused after Google's 30 days. (A حلقة three hours ago, real time.)
#[tokio::test]
async fn t_save_marks_unassigned_participants_and_refetch_until_records_expire() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let now = Utc::now()
        .with_second(0)
        .unwrap()
        .with_nanosecond(0)
        .unwrap();
    let start = now - Duration::hours(3);
    let s = f
        .series_with(Opts {
            n: 2,
            start,
            ..Opts::default()
        })
        .await;
    let fmt = |d: DateTime<Utc>| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let p = |sub: &str, name: &str| FakePerson {
        kind: "signed_in",
        user: Some(sub.to_string()),
        display_name: name.into(),
        sessions: vec![(fmt(start), Some(fmt(start + Duration::minutes(60))))],
    };
    let mut g = p("", "ضيفة");
    g.kind = "anonymous";
    g.user = None;
    let rec = f.fake.add_conference(
        &s.space,
        &fmt(start),
        Some(&fmt(start + Duration::minutes(60))),
        &[p(&f.t1_meet_sub, "T"), p(&s.st(0).sub, "a"), g],
    );
    f.fake
        .set_record_expire(&rec, &fmt(now + Duration::days(29)));
    f.read(s.session, s.r1()).await;
    let meet = f.meet(s.session).await;
    assert_eq!(meet["can_refetch"], true);
    assert_eq!(meet["records_expire_at"], fmt(now + Duration::days(29)));
    let r = f.act(s.session, "refetch", json!({}), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f
        .put_status(
            s.session,
            json!([{"student_id": s.st(1).id, "status": "absent"}]),
            true,
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["state"], "confirmed");
    assert_eq!(r.json["meet"]["confirmed_how"], "teacher");
    assert_eq!(r.json["meet"]["participants"], json!([]));
    assert_eq!(r.json["meet"]["unregistered_count"], 1);
    let res: Option<String> = sqlx::query_scalar(
        "SELECT resolution FROM meet_participants WHERE session_id = $1 AND kind = 'anonymous'",
    )
    .bind(s.session)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(res.as_deref(), Some("not_registered"));
    // Google's 30 days are over.
    sqlx::query("UPDATE sessions SET meet_records_expire_at = $2 WHERE id = $1")
        .bind(s.session)
        .bind(now - Duration::minutes(1))
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(f.meet(s.session).await["can_refetch"], false);
    let r = f.act(s.session, "refetch", json!({}), T1).await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::CONFLICT, "records_expired")
    );
    // A refused refetch says so.
    sqlx::query("UPDATE sessions SET meet_records_expire_at = $2 WHERE id = $1")
        .bind(s.session)
        .bind(now + Duration::days(1))
        .execute(&f.pool)
        .await
        .unwrap();
    f.fake.fail("list_conference_records", 503, 1);
    let r = f.act(s.session, "refetch", json!({}), T1).await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::BAD_GATEWAY, "google_unavailable")
    );
}

// ───────────────────────── migration 077 ─────────────────────────

/// Migration 077's "a first join sends a decided row back to undecided"
/// trigger against every write of the job: a written row, a person's row
/// with Google's facts, the absences of a sheet that confirmed itself, and a
/// row with an earlier AF-030 opening.
#[tokio::test]
async fn t_migration_077_trigger_against_every_write() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(4).await;
    // D opened the Afifa link at 15:58 (AF-030's writer), before the reading.
    let click = "INSERT INTO session_attendance (session_id, student_id, attended, joined_at, join_clicks, attendance_source) \
         VALUES ($1, $2, true, $3, 1, 'meet_click') ON CONFLICT (session_id, student_id) DO UPDATE SET \
         attended = CASE WHEN session_attendance.joined_at IS NULL THEN true ELSE session_attendance.attended END, \
         joined_at = COALESCE(session_attendance.joined_at, EXCLUDED.joined_at), \
         join_clicks = session_attendance.join_clicks + 1, \
         attendance_source = COALESCE(session_attendance.attendance_source, 'meet_click')";
    sqlx::query(click)
        .bind(s.session)
        .bind(s.st(3).id)
        .bind(at("15:58"))
        .execute(&f.pool)
        .await
        .unwrap();
    // B was set excused by hand (never joined).
    let r = f
        .put_status(
            s.session,
            json!([{"student_id": s.st(1).id, "status": "excused"}]),
            false,
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:05", Some("17:00"))]),
            signed(&s.st(1).sub, "b", &[("16:00", Some("17:00"))]),
            signed(&s.st(3).sub, "d", &[("16:02", Some("17:00"))]),
        ],
    );
    let out = f.read(s.session, s.r1()).await;
    assert_eq!(
        out,
        ReadOutcome::Found {
            written: 2,
            confirmed: true
        },
        "C was not in the room: absent"
    );
    let joined: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT joined_at FROM session_attendance WHERE session_id = $1 AND student_id = $2",
    )
    .bind(s.session)
    .bind(s.st(3).id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        joined,
        Some(at("15:58")),
        "the earlier opening stays her arrival"
    );
    assert_eq!(
        f.status(s.session, s.st(3).id).await.as_deref(),
        Some("present")
    );
    // Every writer of a first join, after the job's writes.
    for st in &s.students {
        sqlx::query(click)
            .bind(s.session)
            .bind(st.id)
            .bind(at("16:30"))
            .execute(&f.pool)
            .await
            .unwrap();
        sqlx::query("UPDATE session_attendance SET attended = true, joined_at = COALESCE(joined_at, NOW()), \
                     attendance_source = COALESCE(attendance_source, 'livekit') WHERE session_id = $1 AND student_id = $2")
            .bind(s.session)
            .bind(st.id)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    let want = ["present", "excused", "absent", "present"];
    for (st, w) in s.students.iter().zip(want) {
        assert_eq!(
            f.status(s.session, st.id).await.as_deref(),
            Some(w),
            "{}",
            st.name
        );
    }
    // On a sheet not resolved: a written row survives a first join too.
    let w = f.series(2).await;
    f.conf(
        &w,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&w.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            guest("g", &[("16:00", Some("16:10"))]),
        ],
    );
    f.read(w.session, w.r1()).await;
    assert!(
        f.reading(w.session).await.4.is_none(),
        "a guest keeps it open"
    );
    sqlx::query(click)
        .bind(w.session)
        .bind(w.st(0).id)
        .bind(at("16:30"))
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(
        f.status(w.session, w.st(0).id).await.as_deref(),
        Some("present")
    );
    // Facts on an undecided row do not decide it.
    assert_eq!(f.status(w.session, w.st(1).id).await, None);
}

// ───────────────────────── the reminder's line, the clean-up, the switch ─────────────────────────

/// AF-024's reminder keeps its moment; with students left its line says how
/// many (e-mail and in-app); a sheet with nothing left keeps AF-024's text.
#[tokio::test]
async fn t_the_reminders_line() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(3).await;
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            guest("g", &[("16:00", Some("16:10"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    let reminder = s.end() + Duration::minutes(60);
    assert_eq!(
        m::run_left_lines(&f.pool, reminder - Duration::minutes(1))
            .await
            .unwrap(),
        0
    );
    assert_eq!(m::run_left_lines(&f.pool, reminder).await.unwrap(), 1);
    assert_eq!(
        m::run_left_lines(&f.pool, reminder).await.unwrap(),
        0,
        "once"
    );
    assert_eq!(
        f.notices(T1, "meet_attendance_left", s.session).await,
        vec![json!({"session_id": s.session, "room_id": s.room, "left": 2})]
    );
    let mut cfg = f.cfg.clone();
    cfg.notifications_enabled = true;
    maqraa::notifications::course_jobs::run_with_cap(&f.pool, &cfg, reminder, 500)
        .await
        .unwrap();
    let text: String = sqlx::query_scalar(
        "SELECT n.body_text FROM reminder_claims rc JOIN notifications n ON n.id = rc.notification_id \
         WHERE rc.claim_key = 'attendance_teacher:' || $1::text",
    )
    .bind(s.session)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(
        text.contains("بقيت طالبتان تحتاجان قراركِ في حضور حلقة اليوم."),
        "{text}"
    );
    // The line stays unread until the sheet is resolved.
    let unread: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM in_app_notifications WHERE kind = 'meet_attendance_left' AND read_at IS NULL AND payload->>'session_id' = $1::text")
        .bind(s.session)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(unread, 1);
    // A sheet not read from Google keeps AF-024's text.
    let w = f.series(1).await;
    maqraa::notifications::course_jobs::run_with_cap(
        &f.pool,
        &cfg,
        w.end() + Duration::minutes(60),
        500,
    )
    .await
    .unwrap();
    let text: String = sqlx::query_scalar(
        "SELECT n.body_text FROM reminder_claims rc JOIN notifications n ON n.id = rc.notification_id \
         WHERE rc.claim_key = 'attendance_teacher:' || $1::text",
    )
    .bind(w.session)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(
        !text.contains("بقيت") && text.contains("اعتماد الحضور"),
        "{text}"
    );
    assert_eq!(
        m::run_left_lines(&f.pool, w.end() + Duration::minutes(60))
            .await
            .unwrap(),
        0
    );
}

/// Participant rows of non-users go 30 days after the حلقة (their count of
/// «غير مسجّلة» stays); remembered accounts go when the student leaves the
/// series or the series ends.
#[tokio::test]
async fn t_the_30_day_clean_up_and_remembered_accounts() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(2).await;
    let x = sub21();
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("17:00"))]),
            guest("g1", &[("16:00", Some("16:10"))]),
            guest("g2", &[("16:00", Some("16:10"))]),
            signed(&x, "x", &[("16:00", Some("16:10"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    let card = Fx::card(&f.meet(s.session).await, "g1").clone();
    f.act(
        s.session,
        "not-mine",
        json!({"participant_id": card["id"]}),
        T1,
    )
    .await;
    let count = |sid: Uuid| {
        let pool = f.pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*)::bigint FROM meet_participants WHERE session_id = $1",
            )
            .bind(sid)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(count(s.session).await, 5);
    let c = m::run_cleanup(&f.pool, s.end() + Duration::days(29))
        .await
        .unwrap();
    assert_eq!(count(s.session).await, 5, "{c:?}");
    m::run_cleanup(&f.pool, s.end() + Duration::days(31))
        .await
        .unwrap();
    assert_eq!(count(s.session).await, 2, "the أميرة and the student stay");
    let meet = f.meet(s.session).await;
    assert_eq!(meet["unregistered_count"], 1, "«غير مسجّلات: 1» stays");
    // Remembered accounts.
    for (gid, user, known) in [
        (sub21(), s.st(0).id, "student"),
        (sub21(), s.st(1).id, "student"),
        (sub21(), f.id(T1), "teacher"),
    ] {
        sqlx::query("INSERT INTO meet_identities (room_id, google_user_id, user_id, known_as) VALUES ($1, $2, $3, $4)")
            .bind(s.room)
            .bind(gid)
            .bind(user)
            .bind(known)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    sqlx::query("DELETE FROM enrollments WHERE room_id = $1 AND student_id = $2")
        .bind(s.room)
        .bind(s.st(1).id)
        .execute(&f.pool)
        .await
        .unwrap();
    let c = m::run_cleanup(&f.pool, s.end()).await.unwrap();
    assert_eq!(c.identities, 1, "the one who left");
    sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1")
        .bind(s.room)
        .execute(&f.pool)
        .await
        .unwrap();
    let c = m::run_cleanup(&f.pool, s.end()).await.unwrap();
    assert_eq!(c.identities, 2, "the series ended");
}

/// `meet_attendance_enabled` off: nothing read (no call to Google), the sheet
/// is AF-030's (`meet: null`), the actions refuse.
#[tokio::test]
async fn t_the_switch_off() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(1).await;
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("17:00"))]),
        ],
    );
    f.set("meet_attendance_enabled", json!(false)).await;
    let before = f.fake.calls().len();
    assert_eq!(
        m::run_reader(&f.state, s.r1()).await.unwrap(),
        m::ReaderCounts::default()
    );
    assert_eq!(f.read(s.session, s.r1()).await, ReadOutcome::Skipped);
    assert_eq!(
        m::run_auto_close(&f.state, s.end() + Duration::days(3))
            .await
            .unwrap(),
        0
    );
    assert_eq!(f.fake.calls().len(), before, "no call to Google");
    assert_eq!(f.sheet(s.session, T1).await["meet"], Value::Null);
    let r = f.act(s.session, "refetch", json!({}), T1).await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::CONFLICT, "meet_attendance_off")
    );
    f.set("meet_attendance_enabled", json!(true)).await;
    assert_eq!(m::run_reader(&f.state, s.r1()).await.unwrap().read, 1);
    // A pasted link is AF-030's sheet: no block, no reading.
    let p = f.series(1).await;
    sqlx::query("UPDATE rooms SET meet_link = 'https://meet.google.com/pst-mlnk-abc', meet_link_source = 'pasted' WHERE id = $1")
        .bind(p.room)
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(f.sheet(p.session, T1).await["meet"], Value::Null);
    assert_eq!(
        m::run_reader(&f.state, p.r1()).await.unwrap(),
        m::ReaderCounts::default()
    );
    // AF-030's admin switch off: the حلقة runs in the Afifa room, no block,
    // nothing found by the clock.
    let l = f.series(1).await;
    f.set("meet_delivery_enabled", json!(false)).await;
    assert_eq!(f.sheet(l.session, T1).await["meet"], Value::Null);
    assert_eq!(
        m::run_reader(&f.state, l.r1()).await.unwrap(),
        m::ReaderCounts::default()
    );
    f.set("meet_delivery_enabled", json!(true)).await;
    assert_eq!(f.sheet(l.session, T1).await["meet"]["state"], "waiting");
}

/// A free halaqa (no مقرر): rows are written at 50%, the sheet never
/// confirms itself (AF-024 confirms only course حلقات).
#[tokio::test]
async fn t_a_free_halaqa_is_written_never_confirmed() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f
        .series_with(Opts {
            n: 2,
            course: false,
            ..Opts::default()
        })
        .await;
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            signed(&s.st(0).sub, "a", &[("16:00", Some("16:30"))]),
        ],
    );
    assert_eq!(
        f.read(s.session, s.r1()).await,
        ReadOutcome::Found {
            written: 1,
            confirmed: false
        }
    );
    assert_eq!(f.meet(s.session).await["min_seconds"], 30 * 60);
}

// ───────────────────────── rights ─────────────────────────

/// The permission matrix of the new routes across the five roles (the
/// مشرفة of the series and one of nobody; the series' أميرة and another).
#[tokio::test]
async fn t_permission_matrix_of_the_new_routes() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let s = f.series(1).await;
    f.conf(
        &s,
        "16:00",
        Some("17:00"),
        &[
            f.teacher(&[("16:00", Some("17:00"))]),
            guest("g", &[("16:00", Some("16:10"))]),
        ],
    );
    f.read(s.session, s.r1()).await;
    let card = Fx::card(&f.meet(s.session).await, "g").clone();
    let teacher_part: Uuid = sqlx::query_scalar(
        "SELECT id FROM meet_participants WHERE session_id = $1 AND matched_as = 'teacher'",
    )
    .bind(s.session)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let student = s.st(0).clone();
    let sid = s.session;
    // An answer that is reached only past the rights check, per route.
    let past = |route: &str| -> (StatusCode, &'static str) {
        match route {
            "assign" => (StatusCode::BAD_REQUEST, "attendance_unknown_student"),
            "not-mine" => (StatusCode::CONFLICT, "participant_not_unknown"),
            "not-her" => (StatusCode::CONFLICT, "nothing_to_undo"),
            "refetch" => (StatusCode::CONFLICT, "attendance_too_early"),
            _ => unreachable!(),
        }
    };
    let bodies = [
        (
            "assign",
            json!({"participant_id": card["id"], "student_id": Uuid::new_v4()}),
        ),
        ("not-mine", json!({"participant_id": teacher_part})),
        ("not-her", json!({"student_id": student.id})),
        ("refetch", json!({})),
    ];
    let mut expected: Vec<(Who, Option<(StatusCode, &str)>)> =
        vec![(A, None), (P, None), (S1, None), (T1, None)];
    expected.push((S2, Some((StatusCode::NOT_FOUND, "not_found"))));
    expected.push((T2, Some((StatusCode::FORBIDDEN, "forbidden"))));
    for (w, refusal) in &expected {
        for (route, body) in &bodies {
            let r = f.act(sid, route, body.clone(), *w).await;
            let want = refusal.unwrap_or_else(|| past(route));
            assert_eq!((r.status, r.error()), want, "{w:?} {route}: {}", r.text);
        }
        // «هذه أنا»: the أميرة only.
        let r = f
            .act(
                sid,
                "this-is-me",
                json!({"participant_id": teacher_part}),
                *w,
            )
            .await;
        let want = match (w, refusal) {
            (T1, _) => (StatusCode::CONFLICT, "participant_not_unknown"),
            (_, Some(x)) => *x,
            _ => (StatusCode::FORBIDDEN, "forbidden"),
        };
        assert_eq!((r.status, r.error()), want, "{w:?} this-is-me: {}", r.text);
        // The remembered accounts of the series.
        let gid = sub21();
        sqlx::query(
            "INSERT INTO meet_identities (room_id, google_user_id, user_id) VALUES ($1, $2, $3)",
        )
        .bind(s.room)
        .bind(&gid)
        .bind(student.id)
        .execute(&f.pool)
        .await
        .unwrap();
        let list = f
            .req(
                Method::GET,
                &format!("/api/rooms/{}/meet-identities", s.room),
                None,
                *w,
            )
            .await;
        let del = f
            .req(
                Method::DELETE,
                &format!("/api/rooms/{}/meet-identities/{gid}", s.room),
                None,
                *w,
            )
            .await;
        match refusal {
            None => {
                assert_eq!(list.status, StatusCode::OK, "{w:?}");
                assert_eq!(del.status, StatusCode::OK, "{w:?}: {}", del.text);
            }
            Some((st, code)) => {
                assert_eq!((list.status, list.error()), (*st, *code), "{w:?} list");
                assert_eq!((del.status, del.error()), (*st, *code), "{w:?} delete");
            }
        }
    }
    // A student: never (her own sheet's student included).
    let r = f
        .req_as(
            Method::POST,
            &format!("/api/sessions/{sid}/meet-attendance/refetch"),
            Some(json!({})),
            student.id,
            "student",
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let r = f
        .req_as(
            Method::GET,
            &format!("/api/rooms/{}/meet-identities", s.room),
            None,
            student.id,
            "student",
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let r = f
        .req(
            Method::GET,
            &format!("/api/sessions/{sid}/attendance-sheet"),
            None,
            O,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    // Her مشرفة without `supervisor_edit_attendance`: the views stay, the writes go.
    sqlx::query("INSERT INTO app_settings (key, value) VALUES ('role.supervisor_edit_attendance', 'false'::jsonb) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value")
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f
        .act(sid, "not-her", json!({"student_id": student.id}), S1)
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let list = f
        .req(
            Method::GET,
            &format!("/api/rooms/{}/meet-identities", s.room),
            None,
            S1,
        )
        .await;
    assert_eq!(list.status, StatusCode::OK);
    sqlx::query("DELETE FROM app_settings WHERE key = 'role.supervisor_edit_attendance'")
        .execute(&f.pool)
        .await
        .unwrap();
}

// ───────────────────────── the course's field ─────────────────────────

/// `meet_min_presence_percent` in the course read, create and update (0..100,
/// default 50; 400 outside).
#[tokio::test]
async fn t_course_min_presence_percent() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let year = 2200 + rand::thread_rng().gen_range(0..700);
    let body = |pct: Option<i64>| {
        let mut b = json!({
            "name_ar": "مقرر الحد الأدنى",
            "academic_year": format!("{year}/{}", year + 1),
            "timezone": "Asia/Muscat",
            "registration_opens_at": format!("{year}-01-01T04:00:00Z"),
            "registration_closes_at": format!("{year}-01-10T04:00:00Z"),
            "teaching_starts_on": format!("{year}-01-12"),
            "teaching_ends_on": format!("{year}-02-20"),
        });
        if let Some(p) = pct {
            b["meet_min_presence_percent"] = json!(p);
        }
        b
    };
    let r = f
        .req(Method::POST, "/api/admin/courses", Some(body(Some(101))), A)
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::BAD_REQUEST, "invalid_value"),
        "{}",
        r.text
    );
    let r = f
        .req(Method::POST, "/api/admin/courses", Some(body(None)), A)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["meet_min_presence_percent"], 50);
    let id = r.json["id"].as_str().unwrap().to_string();
    for (pct, want) in [
        (-1, StatusCode::BAD_REQUEST),
        (0, StatusCode::OK),
        (100, StatusCode::OK),
        (70, StatusCode::OK),
    ] {
        let r = f
            .req(
                Method::PUT,
                &format!("/api/admin/courses/{id}"),
                Some(json!({"meet_min_presence_percent": pct})),
                A,
            )
            .await;
        assert_eq!(r.status, want, "{pct}: {}", r.text);
    }
    let r = f
        .req(Method::GET, &format!("/api/admin/courses/{id}"), None, A)
        .await;
    assert_eq!(r.json["meet_min_presence_percent"], 70, "{}", r.text);
    sqlx::query("DELETE FROM courses WHERE id = $1::uuid")
        .bind(&id)
        .execute(&f.pool)
        .await
        .unwrap();
}

// ───────────────────────── end to end ─────────────────────────

/// A 15-student حلقة that leaves exactly «بقيت 3 من 15»: 12 recognised, 2
/// unknown participants, 3 students unaccounted for (one opened the Afifa
/// link and was not seen, one never opened it, one stayed 12 of 55 minutes).
#[tokio::test]
async fn t_end_to_end_15_students_leaves_3_of_15() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let mut names: Vec<String> = (0..12).map(|i| format!("طالبة{i} علي")).collect();
    names.extend(["ريم سالم الحارثية", "فاطمة علي البلوشية", "سارة ناصر"].map(String::from));
    let s = f
        .series_with(Opts {
            n: 15,
            names,
            ..Opts::default()
        })
        .await;
    let mut people = vec![f.teacher(&[("16:00", Some("16:55"))])];
    for i in 0..12 {
        people.push(signed(&s.st(i).sub, "s", &[("16:01", Some("16:55"))]));
    }
    people.push(signed(&s.st(14).sub, "سارة", &[("16:10", Some("16:22"))]));
    people.push(guest("أم ريم", &[("16:03", Some("16:58"))]));
    people.push(signed(&sub21(), "Fatma A.", &[("16:01", Some("16:59"))]));
    f.conf(&s, "16:00", Some("16:59"), &people);
    sqlx::query("INSERT INTO join_link_hits (room_id, session_id, user_id, relation, mode, outcome, hit_at) VALUES ($1, $2, $3, 'student', 'google_meet', 'enter', $4)")
        .bind(s.room)
        .bind(s.session)
        .bind(s.st(12).id)
        .bind(at("15:58"))
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(
        f.read(s.session, s.r1()).await,
        ReadOutcome::Found {
            written: 12,
            confirmed: false
        }
    );
    let sheet = f.sheet(s.session, T1).await;
    let meet = &sheet["meet"];
    assert_eq!(meet["summary"], json!({"recognised": 12, "total": 15}));
    let left = meet["students"].as_array().unwrap();
    assert_eq!(left.len(), 3, "«بقيت 3 من 15»");
    assert_eq!(meet["participants"].as_array().unwrap().len(), 2);
    assert_eq!(meet["held_seconds"], 55 * 60);
    let by = |i: usize| {
        left.iter()
            .find(|v| v["student_id"] == json!(s.st(i).id))
            .unwrap()
    };
    assert_eq!(
        (by(12)["reason"].as_str(), by(12)["opened_link_at"].as_str()),
        (Some("not_seen"), Some("2030-01-06T15:58:00Z"))
    );
    assert_eq!(
        (by(13)["reason"].as_str(), by(13)["opened_link_at"].clone()),
        (Some("not_seen"), Value::Null)
    );
    assert_eq!(
        (
            by(14)["reason"].as_str(),
            by(14)["present_seconds"].as_i64()
        ),
        (Some("short_stay"), Some(12 * 60))
    );
    for i in 12..15 {
        let row = sheet["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["student_id"] == json!(s.st(i).id))
            .unwrap();
        assert_eq!(
            (row["status"].clone(), row["proposed"].as_str()),
            (Value::Null, Some("absent"))
        );
    }
    for i in 0..12 {
        let row = sheet["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["student_id"] == json!(s.st(i).id))
            .unwrap();
        assert_eq!(row["status"], "present");
        assert_eq!(row["attendance_source"], m::SOURCE);
        assert_eq!(row["marked_by_name"], Value::Null);
        assert_eq!(row["present_seconds"], 54 * 60);
        assert_eq!(row["matched_by"], "google_id");
        assert_eq!(row["meet_first_joined_at"], "2030-01-06T16:01:00Z");
        assert_eq!(row["meet_last_left_at"], "2030-01-06T16:55:00Z");
    }
    let g = Fx::card(meet, "أم ريم");
    assert_eq!(g["suggestion"]["student_id"], json!(s.st(12).id));
    // «نعم، هي» → «بقيت 2 من 15».
    let r = f
        .act(
            s.session,
            "assign",
            json!({"participant_id": g["id"], "student_id": s.st(12).id, "remember": false}),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["meet"]["students"].as_array().unwrap().len(), 2);
    assert_eq!(
        r.json["meet"]["summary"],
        json!({"recognised": 13, "total": 15})
    );
}

/// Fix pass 1 (review 3): a reading of about 70 Google calls (3 meetings of
/// 22 people) against the per-أميرة limiter at 60 a minute. The reader leaves
/// her a share of the minute, so a start in the same minute still opens its
/// room; it keeps what it got and backs off; after the back-off (a fresh
/// minute) it completes without asking again for what it has.
#[tokio::test]
async fn t_fix1_a_large_reading_completes_over_runs_and_leaves_the_start_its_calls() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    assert_eq!(f.cfg.google.rpm_per_user, 60);
    let s = f.series(1).await;
    let mut people = Vec::new();
    for i in 0..22 {
        people.push((sub21(), format!("زائرة {i}")));
    }
    for (start, end) in [("16:00", "16:20"), ("16:21", "16:40"), ("16:41", "17:00")] {
        let list: Vec<FakePerson> = people
            .iter()
            .map(|(sub, name)| signed(sub, name, &[(start, Some(end))]))
            .collect();
        f.conf(&s, start, Some(end), &list);
    }
    // Her next حلقة, in another series, starting in a few minutes.
    let next = f
        .series_with(Opts {
            n: 1,
            start: Utc::now() + Duration::minutes(5),
            ..Opts::default()
        })
        .await;

    // Run 1: cut short by the reader's share of the minute.
    let c = m::run_reader(&f.state, s.r1()).await.unwrap();
    assert_eq!(c.failed, 1, "{c:?}");
    let sessions_1 = f.fake.count("list_participant_sessions");
    assert!(
        (30..66).contains(&sessions_1),
        "part of the people read: {sessions_1}"
    );
    let (state, at, _, _, _) = f.reading(s.session).await;
    assert_eq!(state.as_deref(), Some("pending"), "not shown as none");
    assert_eq!(at, Some(s.r1() + Duration::minutes(5)), "backed off");
    assert!(!f.state.meet_reading.is_empty(), "what it got is kept");

    // A start in the same minute still opens its room.
    let code: String = sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
        .bind(next.room)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f
        .req(
            Method::POST,
            &format!("/api/join/{code}"),
            Some(json!({"start": true})),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet_open"], "ok", "{}", r.text);
    assert_eq!(f.fake.access_of(&next.space).as_deref(), Some("OPEN"));

    // Five minutes later (a fresh minute of the limiter): completed, without
    // asking again for the people it already had.
    let mut later = f.state.clone();
    later.meet = std::sync::Arc::new(maqraa::google::meet::GoogleMeetClient::new(
        f.pool.clone(),
        f.cfg.google.clone(),
    ));
    let c = m::run_reader(&later, s.r1() + Duration::minutes(5))
        .await
        .unwrap();
    assert_eq!(c.read, 1, "{c:?}");
    assert_eq!(f.reading(s.session).await.0.as_deref(), Some("read"));
    assert_eq!(
        f.fake.count("list_participant_sessions"),
        66,
        "each person once"
    );
    assert_eq!(f.fake.count("list_participants"), 3, "each meeting once");
    let stored: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM meet_participants WHERE session_id = $1")
            .bind(s.session)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(stored, 66);
    assert!(f.state.meet_reading.is_empty(), "forgotten once stored");
}
