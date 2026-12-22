// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-050 phase B1: `GET /api/me/guidance` (plan
//! `plans/AF-050-first-access-guidance.md` 4.2 and the "Server" list of 7).
//!
//! - the groups each role gets (`student`, `teaching`, `scope`, `platform`)
//!   and the exact keys of the answer, on an empty platform;
//! - a draft مقرر, the published states, a finished and an archived one;
//! - an أميرة's series counts (draft, confirmed, pending, returned, offered)
//!   and another أميرة who sees none of them;
//! - a مشرفة's scope (her own and her أميرات's, nothing else) against staff;
//! - a student's seat, attendance and certificates (held, handed over,
//!   revoked);
//! - `teachers_unassigned`, templates, and `help_videos` by rank;
//! - the مقرر in focus with several open;
//! - year counts against all-time counts (a free حلقة), and the year over.
//!
//! Almost every fact is global (the open مقررات, accounts by role, videos),
//! so every test runs in a database of its own (created next to
//! `TEST_DATABASE_URL`'s, migrated, dropped at the end) and asserts exact
//! numbers. Rows are written directly so that each count is known. Needs
//! `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

// ------------------------------------------------------------------ the contract

const TOP: [&str; 10] = [
    "now",
    "open_courses",
    "series_approval",
    "help_videos",
    "course",
    "student",
    "teaching",
    "teaching_course",
    "scope",
    "platform",
];
const COURSE: [&str; 10] = [
    "id",
    "name_ar",
    "name_en",
    "academic_year_id",
    "academic_year",
    "state",
    "registration_opens_at",
    "registration_closes_at",
    "teaching_starts_on",
    "last_day_to_add",
];
const STUDENT: [&str; 6] = ["seat", "ever_seated", "attended", "rooms", "recitations", "certificates"];
const SEAT: [&str; 4] = ["status", "room_id", "room_name", "course_id"];
const TEACHING: [&str; 14] = [
    "series_confirmed",
    "series_draft",
    "series_pending",
    "series_returned",
    "series_offered",
    "course_students",
    "course_sessions_held",
    "ever_series",
    "rooms",
    "students",
    "sessions",
    "sessions_upcoming",
    "recitations",
    "change_requests",
];
const SCOPE: [&str; 13] = [
    "teachers_with_series",
    "series_offered",
    "series_pending",
    "course_sessions_held",
    "ever_series",
    "teachers",
    "assigned_teachers",
    "rooms",
    "students",
    "sessions",
    "sessions_held",
    "recitations",
    "change_requests",
];
const PLATFORM: [&str; 7] = [
    "courses_draft",
    "draft_course_id",
    "teachers",
    "supervisors",
    "students",
    "teachers_unassigned",
    "certificate_templates",
];

/// Year counts of each group (they look only at series of open مقررات).
const TEACHING_YEAR: [&str; 7] = [
    "series_confirmed",
    "series_draft",
    "series_pending",
    "series_returned",
    "series_offered",
    "course_students",
    "course_sessions_held",
];
const TEACHING_ALL_TIME: [&str; 6] = ["rooms", "students", "sessions", "sessions_upcoming", "recitations", "change_requests"];
const SCOPE_YEAR: [&str; 4] = ["teachers_with_series", "series_offered", "series_pending", "course_sessions_held"];
const SCOPE_ALL_TIME: [&str; 7] =
    ["teachers", "rooms", "students", "sessions", "sessions_held", "recitations", "change_requests"];

fn sorted(list: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = list.iter().map(|s| s.to_string()).collect();
    v.sort();
    v
}

fn keys(v: &Value, what: &str) -> Vec<String> {
    let mut k: Vec<String> = v
        .as_object()
        .unwrap_or_else(|| panic!("{what} is not an object: {v}"))
        .keys()
        .cloned()
        .collect();
    k.sort();
    k
}

/// A group is null or an object with exactly `all`; its counts are integers,
/// `bools` are booleans, `other` are checked by the caller.
fn check_group(v: &Value, name: &str, all: &[&str], bools: &[&str], other: &[&str]) {
    let g = &v[name];
    if g.is_null() {
        return;
    }
    assert_eq!(keys(g, name), sorted(all), "keys of {name}");
    for k in all {
        if bools.contains(k) {
            assert!(g[*k].is_boolean(), "{name}.{k} is not a boolean: {}", g[*k]);
        } else if !other.contains(k) {
            assert!(g[*k].is_i64(), "{name}.{k} is not an integer: {}", g[*k]);
        }
    }
}

/// The exact shape of plan 4.2.
fn check_shape(v: &Value) {
    assert_eq!(keys(v, "answer"), sorted(&TOP), "top-level keys");
    assert!(v["now"].is_string(), "now: {}", v["now"]);
    assert!(v["open_courses"].is_i64());
    assert!(v["series_approval"].is_boolean());
    assert!(v["help_videos"].is_i64());
    let c = &v["course"];
    if !c.is_null() {
        assert_eq!(keys(c, "course"), sorted(&COURSE), "keys of course");
        for k in ["id", "name_ar", "academic_year_id", "academic_year", "state", "registration_opens_at", "registration_closes_at"] {
            assert!(c[k].is_string(), "course.{k}: {}", c[k]);
        }
        for k in ["teaching_starts_on", "last_day_to_add"] {
            let d = c[k].as_str().unwrap_or_else(|| panic!("course.{k}: {}", c[k]));
            assert!(NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok(), "course.{k} is not YYYY-MM-DD: {d}");
        }
        assert!(c["name_en"].is_null() || c["name_en"].is_string());
    }
    check_group(v, "student", &STUDENT, &["ever_seated"], &["seat"]);
    let seat = &v["student"]["seat"];
    if !seat.is_null() {
        assert_eq!(keys(seat, "seat"), sorted(&SEAT), "keys of seat");
    }
    check_group(v, "teaching", &TEACHING, &["ever_series"], &[]);
    check_group(v, "scope", &SCOPE, &["ever_series"], &[]);
    check_group(v, "platform", &PLATFORM, &[], &["draft_course_id"]);
    let d = &v["platform"]["draft_course_id"];
    assert!(d.is_null() || d.is_string(), "draft_course_id: {d}");
}

/// [student, teaching, scope, platform] present.
fn groups(v: &Value) -> [bool; 4] {
    ["student", "teaching", "scope", "platform"].map(|g| !v[g].is_null())
}

/// Compares integer facts by JSON pointer and reports every difference.
#[track_caller]
fn expect(who: &str, v: &Value, want: &[(&str, i64)]) {
    let bad: Vec<String> = want
        .iter()
        .filter_map(|(p, w)| {
            let got = v.pointer(p).and_then(Value::as_i64);
            (got != Some(*w)).then(|| format!("  {p}: got {got:?}, want {w}"))
        })
        .collect();
    assert!(bad.is_empty(), "{who}:\n{}\nanswer: {v}", bad.join("\n"));
}

#[track_caller]
fn flag(v: &Value, p: &str) -> bool {
    v.pointer(p).and_then(Value::as_bool).unwrap_or_else(|| panic!("{p} is not a boolean in {v}"))
}

/// Every integer of group `g` is 0, but `except`.
#[track_caller]
fn zero_counts(who: &str, v: &Value, g: &str, except: &[&str]) {
    let obj = v[g].as_object().unwrap_or_else(|| panic!("{who}: no {g} group in {v}"));
    let bad: Vec<String> = obj
        .iter()
        .filter(|(k, val)| val.is_i64() && !except.contains(&k.as_str()) && val.as_i64() != Some(0))
        .map(|(k, val)| format!("{g}.{k} = {val}"))
        .collect();
    assert!(bad.is_empty(), "{who}: not zero: {}\nanswer: {v}", bad.join(", "));
}

fn pick(v: &Value, g: &str, list: &[&str]) -> Vec<(String, Value)> {
    list.iter().map(|k| (k.to_string(), v[g][*k].clone())).collect()
}

fn s(v: &Value, p: &str) -> String {
    v.pointer(p)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{p} is not a string in {v}"))
        .to_string()
}

fn example(label: &str, v: &Value) {
    eprintln!("AF050-EXAMPLE {label}:\n{}", serde_json::to_string_pretty(v).unwrap());
}

// ------------------------------------------------------------------ fixture

/// A database of its own: created next to `TEST_DATABASE_URL`'s, migrated.
async fn fresh_pool() -> Option<(PgPool, String)> {
    let url = std::env::var("TEST_DATABASE_URL").ok().filter(|u| !u.trim().is_empty())?;
    let server = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect");
    let name = format!("af050_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {name}")).execute(&server).await.expect("create database");
    server.close().await;
    let base = url.rsplit_once('/').expect("database in the URL").0;
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&format!("{base}/{name}"))
        .await
        .expect("connect to the new database");
    maqraa::run_migrations(&pool).await.expect("migrations");
    Some((pool, name))
}

async fn drop_db(pool: PgPool, name: &str) {
    pool.close().await;
    let url = std::env::var("TEST_DATABASE_URL").unwrap();
    let server = PgPoolOptions::new().max_connections(1).connect(&url).await.unwrap();
    sqlx::query(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"))
        .execute(&server)
        .await
        .unwrap();
}

/// Where a مقرر stands, by its dates and flags (relative to now).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Draft,
    Preparing,
    Registration,
    Running,
    Finished,
    Archived,
}

/// (registration opens, closes, teaching starts, ends) for `at`.
fn dates(at: At) -> (DateTime<Utc>, DateTime<Utc>, NaiveDate, NaiveDate) {
    let now = Utc::now();
    let today = now.date_naive();
    let d = Duration::days;
    match at {
        At::Draft | At::Preparing => (now + d(10), now + d(20), today + d(25), today + d(80)),
        At::Registration => (now - d(1), now + d(5), today + d(10), today + d(60)),
        At::Running | At::Archived => (now - d(20), now - d(10), today - d(5), today + d(50)),
        At::Finished => (now - d(100), now - d(90), today - d(80), today - d(5)),
    }
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    db: String,
    videos: PathBuf,
    n: AtomicU32,
}

impl Fx {
    async fn new() -> Option<Fx> {
        let (pool, db) = fresh_pool().await?;
        let videos = std::env::temp_dir().join(format!("af050-videos-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(videos.join("T")).unwrap();
        let mut cfg = default_config();
        cfg.help_videos_dir = videos.to_string_lossy().into_owned();
        let app = app(state(pool.clone(), cfg.clone()));
        Some(Fx { pool, cfg, app, db, videos, n: AtomicU32::new(0) })
    }

    async fn finish(self) {
        drop_db(self.pool, &self.db).await;
        let _ = std::fs::remove_dir_all(&self.videos);
    }

    fn next(&self) -> u32 {
        self.n.fetch_add(1, Ordering::Relaxed) + 1
    }

    async fn user(&self, role: &str) -> Uuid {
        insert_password_user(&self.pool, role, PW).await.0
    }

    async fn guidance_raw(&self, id: Uuid) -> Reply {
        // The role in the token is never used for a decision.
        let token = maqraa::auth::jwt::create_token(id, "student", &self.cfg.jwt_secret).unwrap();
        let bearer = format!("Bearer {token}");
        call(&self.app, Method::GET, "/api/me/guidance", None, &[("authorization", &bearer), ("x-real-ip", "10.50.1.1")])
            .await
    }

    /// The answer for `id`, checked against the contract.
    async fn facts(&self, id: Uuid) -> Value {
        let r = self.guidance_raw(id).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        check_shape(&r.json);
        r.json
    }

    async fn exec(&self, sql: &str) {
        sqlx::query(sql).execute(&self.pool).await.unwrap();
    }

    async fn assign(&self, teacher: Uuid, supervisor: Uuid) {
        sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
            .bind(teacher)
            .bind(supervisor)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn series_approval(&self, on: bool) {
        sqlx::query(
            "INSERT INTO app_settings (key, value) VALUES ('courses.series_approval', $1) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(serde_json::json!(on))
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// A مقرر at `at`, in academic year `year`, with `sort_order`.
    async fn course(&self, name: &str, at: At, year: &str, sort: i32) -> Uuid {
        let (opens, closes, starts, ends) = dates(at);
        sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at, archived_at, sort_order) \
             VALUES ($1, $2, 'Asia/Muscat', $3, $4, $5, $6, \
                     CASE WHEN $7 THEN NULL ELSE NOW() END, CASE WHEN $8 THEN NOW() ELSE NULL END, $9) RETURNING id",
        )
        .bind(name)
        .bind(year)
        .bind(opens)
        .bind(closes)
        .bind(starts)
        .bind(ends)
        .bind(at == At::Draft)
        .bind(at == At::Archived)
        .bind(sort)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Moves a مقرر to `at` (dates and flags).
    async fn move_to(&self, course: Uuid, at: At) {
        let (opens, closes, starts, ends) = dates(at);
        sqlx::query(
            "UPDATE courses SET registration_opens_at = $2, registration_closes_at = $3, teaching_starts_on = $4, \
             teaching_ends_on = $5, published_at = CASE WHEN $6 THEN NULL ELSE COALESCE(published_at, NOW()) END, \
             archived_at = CASE WHEN $7 THEN NOW() ELSE NULL END WHERE id = $1",
        )
        .bind(course)
        .bind(opens)
        .bind(closes)
        .bind(starts)
        .bind(ends)
        .bind(at == At::Draft)
        .bind(at == At::Archived)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// A series of `teacher` in `course`: `state` draft or confirmed, the
    /// approval column as given.
    async fn series(&self, course: Uuid, teacher: Uuid, state: &str, approval: Option<&str>) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO rooms (id, name, teacher_id, course_id, series_state, series_weekday, series_start_minute, \
             series_duration_minutes, series_approval) \
             VALUES (gen_random_uuid(), $1, $2, $3, $4, 1, 600, 60, $5) RETURNING id",
        )
        .bind(format!("سلسلة {}", self.next()))
        .bind(teacher)
        .bind(course)
        .bind(state)
        .bind(approval)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// A free حلقة (no مقرر).
    async fn free_room(&self, teacher: Uuid) -> Uuid {
        sqlx::query_scalar("INSERT INTO rooms (id, name, teacher_id) VALUES (gen_random_uuid(), $1, $2) RETURNING id")
            .bind(format!("حلقة حرة {}", self.next()))
            .bind(teacher)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn seat(&self, room: Uuid, student: Uuid, status: &str) {
        sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, $3)")
            .bind(room)
            .bind(student)
            .bind(status)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn session(&self, room: Uuid, status: &str, at: DateTime<Utc>) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, status) VALUES ($1, $2, $3::session_status) RETURNING id",
        )
        .bind(room)
        .bind(at)
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn attend(&self, session: Uuid, student: Uuid, attended: bool) {
        sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended) VALUES ($1, $2, $3)")
            .bind(session)
            .bind(student)
            .bind(attended)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn recitation(&self, room: Option<Uuid>, student: Uuid, grader: Uuid) {
        sqlx::query(
            "INSERT INTO recitations (student_id, room_id, teacher_id, surah, ayah_start, ayah_end) \
             VALUES ($1, $2, $3, 1, 1, 7)",
        )
        .bind(student)
        .bind(room)
        .bind(grader)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn certificate(&self, student: Uuid, room: Uuid, status: &str, released_at: Option<DateTime<Utc>>) {
        let serial = format!("AF{}", Uuid::new_v4().simple().to_string()[..10].to_uppercase());
        sqlx::query(
            "INSERT INTO certificates (serial, student_id, room_id, kind, printed_name, issued_on, hijri_year, \
             hijri_month, hijri_day, snapshot, status, released_at) \
             VALUES ($1, $2, $3, 'completion', 'طالبة', CURRENT_DATE, 1448, 1, 1, '{}'::jsonb, $4, $5)",
        )
        .bind(serial)
        .bind(student)
        .bind(room)
        .bind(status)
        .bind(released_at)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn template(&self) {
        self.exec("INSERT INTO certificate_templates (name, kind, doc) VALUES ('قالب', 'completion', '{}'::jsonb)")
            .await;
    }

    /// A change request on series `room`, asked by `by`.
    async fn change_request(&self, room: Uuid, by: Uuid, status: &str) {
        sqlx::query(
            "INSERT INTO session_change_requests (room_id, scope, kind, proposed_weekday, proposed_start_minute, \
             reason, status, requested_by, decided_at) \
             VALUES ($1, 'series', 'time', 2, 600, 'سبب', $2, $3, CASE WHEN $2 IN ('pending', 'withdrawn') THEN NULL ELSE NOW() END)",
        )
        .bind(room)
        .bind(status)
        .bind(by)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// A catalogue row; `file` writes its `.mp4` on the server.
    async fn video(&self, code: &str, audience: &str, status: &str, file: bool) {
        let key = format!("T/af050-{}", code.to_lowercase());
        if file {
            std::fs::write(self.videos.join(format!("{key}.mp4")), b"video").unwrap();
        }
        sqlx::query(
            "INSERT INTO help_videos (code, audience, group_key, title_ar, file_key, duration_seconds, status) \
             VALUES ($1, $2, 'start', $3, $4, 60, $5)",
        )
        .bind(code)
        .bind(audience)
        .bind(format!("فيديو {code}"))
        .bind(&key)
        .bind(status)
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

// ------------------------------------------------------------------ tests

/// Signed out: 401, with no token, a token that does not verify, and a
/// token of an account that no longer exists.
#[tokio::test]
async fn t_signed_out_is_401() {
    let Some(f) = Fx::new().await else { return };
    let r = call(&f.app, Method::GET, "/api/me/guidance", None, &[("x-real-ip", "10.50.1.2")]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.text);
    let r = call(
        &f.app,
        Method::GET,
        "/api/me/guidance",
        None,
        &[("authorization", "Bearer not-a-token"), ("x-real-ip", "10.50.1.2")],
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.text);
    let r = f.guidance_raw(Uuid::new_v4()).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.text);
    f.finish().await;
}

/// Empty platform, one account per role: the groups each role gets and the
/// ones that are null; every count 0 but the accounts by role; no مقرر;
/// `platform` (and `draft_course_id`) only for staff and the admin.
#[tokio::test]
async fn t_empty_platform_groups_per_role() {
    let Some(f) = Fx::new().await else { return };
    let admin = f.user("admin").await;
    let staff = f.user("platform_staff").await;
    let sup = f.user("supervisor").await;
    let teacher = f.user("teacher").await;
    let student = f.user("student").await;
    for (who, id, want) in [
        ("admin", admin, [false, false, true, true]),
        // AF-065 phase 1: she may teach, so she gets the teaching facts too.
        ("platform_staff", staff, [false, true, true, true]),
        ("supervisor", sup, [false, true, true, false]),
        ("teacher", teacher, [false, true, false, false]),
        ("student", student, [true, false, false, false]),
    ] {
        let v = f.facts(id).await;
        assert_eq!(groups(&v), want, "{who}: groups [student, teaching, scope, platform]: {v}");
        expect(who, &v, &[("/open_courses", 0), ("/help_videos", 0)]);
        assert!(!flag(&v, "/series_approval"), "{who}: approval is off by default");
        assert!(v["course"].is_null(), "{who}: no مقرر: {v}");
        let now: DateTime<Utc> = s(&v, "/now").parse().expect("now is an instant");
        assert!((Utc::now() - now).num_seconds().abs() < 60, "{who}: now = {now}");
        if want[0] {
            zero_counts(who, &v, "student", &[]);
            assert!(v["student"]["seat"].is_null(), "{who}: no seat");
            assert!(!flag(&v, "/student/ever_seated"));
        }
        if want[1] {
            zero_counts(who, &v, "teaching", &[]);
            assert!(!flag(&v, "/teaching/ever_series"));
        }
        if want[2] {
            // Staff count every account with role teacher (one here); a
            // مشرفة her assigned أميرات (none).
            let teachers = if id == sup { 0 } else { 1 };
            zero_counts(who, &v, "scope", &["teachers"]);
            expect(who, &v, &[("/scope/teachers", teachers)]);
            assert!(!flag(&v, "/scope/ever_series"));
        }
        if want[3] {
            zero_counts(who, &v, "platform", &["teachers", "supervisors", "students", "teachers_unassigned"]);
            expect(
                who,
                &v,
                &[
                    ("/platform/teachers", 1),
                    ("/platform/supervisors", 1),
                    ("/platform/students", 1),
                    ("/platform/teachers_unassigned", 1),
                ],
            );
            assert!(v["platform"]["draft_course_id"].is_null(), "{who}: no draft");
        }
        if who == "admin" || who == "teacher" {
            example(&format!("empty platform, {who}"), &v);
        }
    }
    f.finish().await;
}

/// A draft مقرر: not open, no مقرر in focus for anyone; staff see it in
/// `courses_draft`, and `draft_course_id` is the draft changed last. An
/// archived unpublished مقرر is not a draft.
#[tokio::test]
async fn t_draft_course() {
    let Some(f) = Fx::new().await else { return };
    let admin = f.user("admin").await;
    let staff = f.user("platform_staff").await;
    let sup = f.user("supervisor").await;
    let teacher = f.user("teacher").await;
    let student = f.user("student").await;
    let d1 = f.course("مسودة ١", At::Draft, "af050-d", 0).await;
    sqlx::query("UPDATE courses SET updated_at = NOW() - interval '1 hour' WHERE id = $1")
        .bind(d1)
        .execute(&f.pool)
        .await
        .unwrap();
    let d2 = f.course("مسودة ٢", At::Draft, "af050-d", 0).await;
    for id in [admin, staff, sup, teacher, student] {
        let v = f.facts(id).await;
        expect("draft", &v, &[("/open_courses", 0)]);
        assert!(v["course"].is_null(), "a draft is never in focus: {v}");
    }
    for id in [admin, staff] {
        let v = f.facts(id).await;
        expect("staff", &v, &[("/platform/courses_draft", 2)]);
        assert_eq!(s(&v, "/platform/draft_course_id"), d2.to_string(), "the draft changed last");
    }
    for id in [sup, teacher, student] {
        assert!(f.facts(id).await["platform"].is_null());
    }
    // The older draft is edited: it becomes the one changed last.
    sqlx::query("UPDATE courses SET updated_at = NOW() + interval '1 minute' WHERE id = $1")
        .bind(d1)
        .execute(&f.pool)
        .await
        .unwrap();
    let v = f.facts(admin).await;
    assert_eq!(s(&v, "/platform/draft_course_id"), d1.to_string());
    // Archived without being published: not a draft any more.
    sqlx::query("UPDATE courses SET archived_at = NOW() WHERE id = $1").bind(d1).execute(&f.pool).await.unwrap();
    let v = f.facts(staff).await;
    expect("staff", &v, &[("/platform/courses_draft", 1), ("/open_courses", 0)]);
    assert_eq!(s(&v, "/platform/draft_course_id"), d2.to_string());
    // Published: open, in focus, no draft left.
    sqlx::query("UPDATE courses SET published_at = NOW() WHERE id = $1").bind(d2).execute(&f.pool).await.unwrap();
    let v = f.facts(admin).await;
    expect("published", &v, &[("/platform/courses_draft", 0), ("/open_courses", 1)]);
    assert!(v["platform"]["draft_course_id"].is_null());
    assert_eq!(s(&v, "/course/id"), d2.to_string());
    assert_eq!(s(&v, "/course/state"), "preparing");
    f.finish().await;
}

/// A published مقرر in `preparing`, `registration` and `running`; a finished
/// and an archived one are not counted. The مقرر fields, and the last day to
/// add in the course zone.
#[tokio::test]
async fn t_course_states() {
    let Some(f) = Fx::new().await else { return };
    let admin = f.user("admin").await;
    let teacher = f.user("teacher").await;
    let student = f.user("student").await;
    // Registration opens at 21:00 UTC, which is 01:00 the next day in Muscat:
    // the last day to add is the day before the Muscat date, not the UTC one.
    let opens = Utc.with_ymd_and_hms(2031, 1, 3, 21, 0, 0).unwrap();
    let closes = Utc.with_ymd_and_hms(2031, 1, 17, 20, 0, 0).unwrap();
    let course: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, name_en, academic_year, timezone, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on, published_at) \
         VALUES ('سورة الملك', 'Al-Mulk', 'af050-2030/2031', 'Asia/Muscat', $1, $2, '2031-01-24', '2031-04-01', NOW()) \
         RETURNING id",
    )
    .bind(opens)
    .bind(closes)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let year: Uuid = sqlx::query_scalar("SELECT academic_year_id FROM courses WHERE id = $1")
        .bind(course)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    for id in [admin, teacher, student] {
        let v = f.facts(id).await;
        expect("preparing", &v, &[("/open_courses", 1)]);
        let c = &v["course"];
        assert_eq!(c["id"], course.to_string());
        assert_eq!(c["name_ar"], "سورة الملك");
        assert_eq!(c["name_en"], "Al-Mulk");
        assert_eq!(c["academic_year_id"], year.to_string());
        assert_eq!(c["academic_year"], "af050-2030/2031");
        assert_eq!(c["state"], "preparing");
        assert_eq!(c["registration_opens_at"].as_str().unwrap().parse::<DateTime<Utc>>().unwrap(), opens);
        assert_eq!(c["registration_closes_at"].as_str().unwrap().parse::<DateTime<Utc>>().unwrap(), closes);
        assert_eq!(c["teaching_starts_on"], "2031-01-24");
        assert_eq!(c["last_day_to_add"], "2031-01-03", "the day before the Muscat date of opening");
    }
    for (at, state) in [(At::Preparing, "preparing"), (At::Registration, "registration"), (At::Running, "running")] {
        f.move_to(course, at).await;
        let v = f.facts(student).await;
        expect(state, &v, &[("/open_courses", 1)]);
        assert_eq!(s(&v, "/course/state"), state);
    }
    for at in [At::Finished, At::Archived] {
        f.move_to(course, at).await;
        for id in [admin, teacher, student] {
            let v = f.facts(id).await;
            expect(&format!("{at:?}"), &v, &[("/open_courses", 0)]);
            assert!(v["course"].is_null(), "{at:?}: {v}");
        }
    }
    // One of each: only the three published, unfinished ones are open.
    for (i, at) in [At::Draft, At::Preparing, At::Registration, At::Running, At::Finished, At::Archived]
        .into_iter()
        .enumerate()
    {
        f.course(&format!("مقرر {i}"), at, &format!("af050-y{i}"), i as i32).await;
    }
    let v = f.facts(admin).await;
    expect("several", &v, &[("/open_courses", 3), ("/platform/courses_draft", 1)]);
    f.finish().await;
}

/// أميرة A with a draft, a confirmed, a pending and a returned series (and a
/// student, a completed حلقة, a request and a record); أميرة B sees none of
/// A's numbers. `series_confirmed` counts the waiting and the returned
/// series; `series_offered` does not.
#[tokio::test]
async fn t_teacher_series_counts_and_isolation() {
    let Some(f) = Fx::new().await else { return };
    let a = f.user("teacher").await;
    let b = f.user("teacher").await;
    let student = f.user("student").await;
    f.series_approval(true).await;
    let course = f.course("سورة الملك", At::Registration, "af050-t", 0).await;
    f.series(course, a, "draft", None).await;
    let offered = f.series(course, a, "confirmed", Some("approved")).await;
    let pending = f.series(course, a, "confirmed", Some("pending")).await;
    f.series(course, a, "confirmed", Some("returned")).await;
    let v = f.facts(a).await;
    assert!(flag(&v, "/series_approval"));
    expect(
        "A",
        &v,
        &[
            ("/teaching/series_confirmed", 4 - 1),
            ("/teaching/series_draft", 1),
            ("/teaching/series_pending", 1),
            ("/teaching/series_returned", 1),
            ("/teaching/series_offered", 1),
            ("/teaching/rooms", 4),
        ],
    );
    assert!(flag(&v, "/teaching/ever_series"));
    assert_eq!(s(&v, "/course/id"), course.to_string());
    // Students, حلقات, requests and records of A.
    f.seat(offered, student, "approved").await;
    let done = f.session(offered, "completed", Utc::now() - Duration::hours(2)).await;
    f.session(offered, "scheduled", Utc::now() + Duration::days(2)).await;
    f.session(offered, "cancelled", Utc::now() + Duration::days(3)).await;
    // Held means "its time is over, not cancelled" (as GET /api/attendance/open):
    // one never started in Afifa (in person, on Meet) still counts; one still
    // within its hour, or a cancelled one, does not.
    f.session(offered, "scheduled", Utc::now() - Duration::days(1)).await;
    f.session(offered, "in_progress", Utc::now() - Duration::minutes(20)).await;
    f.session(offered, "cancelled", Utc::now() - Duration::days(2)).await;
    // Marked by her as not held: not a held حلقة for her steps.
    let missed = f.session(offered, "scheduled", Utc::now() - Duration::days(4)).await;
    sqlx::query("UPDATE sessions SET not_held_reason = 'teacher_absent' WHERE id = $1")
        .bind(missed)
        .execute(&f.pool)
        .await
        .unwrap();
    f.attend(done, student, true).await;
    f.recitation(Some(offered), student, a).await;
    f.change_request(offered, a, "pending").await;
    f.change_request(pending, a, "rejected").await;
    let v = f.facts(a).await;
    expect(
        "A",
        &v,
        &[
            ("/teaching/course_students", 1),
            ("/teaching/course_sessions_held", 2),
            ("/teaching/students", 1),
            ("/teaching/sessions", 5),
            ("/teaching/sessions_upcoming", 1),
            ("/teaching/recitations", 1),
            ("/teaching/change_requests", 2),
        ],
    );
    // B: nothing of A's.
    let v = f.facts(b).await;
    zero_counts("B", &v, "teaching", &[]);
    assert!(!flag(&v, "/teaching/ever_series"));
    assert!(v["scope"].is_null() && v["platform"].is_null() && v["student"].is_null());
    // B has no series: the مقرر in focus is the first open one in preparing,
    // else the first open one (here the only one, in registration).
    assert_eq!(s(&v, "/course/id"), course.to_string());
    // An inactive series is not counted.
    sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1").bind(pending).execute(&f.pool).await.unwrap();
    let v = f.facts(a).await;
    expect("A", &v, &[("/teaching/series_confirmed", 2), ("/teaching/series_pending", 0), ("/teaching/rooms", 3)]);
    f.finish().await;
}

/// A مشرفة with two أميرات: her scope covers her own series and her أميرات's,
/// nothing of an unassigned أميرة's or another مشرفة's; staff and the admin
/// see everything. Her `teaching` group stays her own series.
#[tokio::test]
async fn t_supervisor_scope() {
    let Some(f) = Fx::new().await else { return };
    let admin = f.user("admin").await;
    let staff = f.user("platform_staff").await;
    let sup = f.user("supervisor").await;
    let sup2 = f.user("supervisor").await;
    let a = f.user("teacher").await; // hers, with series
    let b = f.user("teacher").await; // hers, no series
    let c = f.user("teacher").await; // unassigned (outsider)
    let d = f.user("teacher").await; // the other مشرفة's (outsider)
    f.assign(a, sup).await;
    f.assign(b, sup).await;
    f.assign(d, sup2).await;
    let (s1, s2, s3) = (f.user("student").await, f.user("student").await, f.user("student").await);
    f.series_approval(true).await;
    let course = f.course("سورة الملك", At::Registration, "af050-s", 0).await;
    let rs = f.series(course, sup, "confirmed", None).await;
    let ra = f.series(course, a, "confirmed", Some("approved")).await;
    f.series(course, a, "confirmed", Some("pending")).await;
    let rc = f.series(course, c, "confirmed", None).await;
    let rd = f.series(course, d, "confirmed", Some("approved")).await;
    f.seat(ra, s1, "approved").await;
    f.seat(ra, s2, "approved").await;
    f.seat(rc, s3, "approved").await;
    let done = f.session(ra, "completed", Utc::now() - Duration::hours(3)).await;
    f.session(ra, "scheduled", Utc::now() + Duration::days(1)).await;
    f.session(rc, "completed", Utc::now() - Duration::hours(3)).await;
    f.attend(done, s1, true).await;
    f.recitation(Some(ra), s1, a).await;
    f.recitation(Some(rc), s3, c).await;
    f.change_request(ra, a, "pending").await;
    f.change_request(rc, c, "pending").await;
    f.change_request(rd, d, "pending").await;
    f.change_request(rs, sup, "pending").await;

    let v = f.facts(sup).await;
    expect(
        "مشرفة",
        &v,
        &[
            ("/scope/teachers", 2),
            ("/scope/teachers_with_series", 1),
            ("/scope/series_offered", 2),
            ("/scope/series_pending", 1),
            ("/scope/course_sessions_held", 1),
            ("/scope/rooms", 3),
            ("/scope/students", 2),
            ("/scope/sessions", 2),
            ("/scope/sessions_held", 1),
            ("/scope/recitations", 1),
            ("/scope/change_requests", 1),
            // Her own series only.
            ("/teaching/series_confirmed", 1),
            ("/teaching/series_offered", 1),
            ("/teaching/rooms", 1),
            ("/teaching/students", 0),
            ("/teaching/change_requests", 1),
        ],
    );
    assert!(flag(&v, "/scope/ever_series") && flag(&v, "/teaching/ever_series"));
    assert!(v["platform"].is_null() && v["student"].is_null());
    example("مشرفة الأميرات", &v);

    let v = f.facts(sup2).await;
    expect(
        "the other مشرفة",
        &v,
        &[
            ("/scope/teachers", 1),
            ("/scope/teachers_with_series", 1),
            ("/scope/series_offered", 1),
            ("/scope/series_pending", 0),
            ("/scope/rooms", 1),
            ("/scope/students", 0),
            ("/scope/recitations", 0),
            ("/scope/change_requests", 1),
        ],
    );
    zero_counts("the other مشرفة", &v, "teaching", &[]);

    for (who, id) in [("admin", admin), ("platform_staff", staff)] {
        let v = f.facts(id).await;
        expect(
            who,
            &v,
            &[
                ("/scope/teachers", 4),
                ("/scope/teachers_with_series", 3),
                ("/scope/series_offered", 4),
                ("/scope/series_pending", 1),
                ("/scope/course_sessions_held", 2),
                ("/scope/rooms", 5),
                ("/scope/students", 3),
                ("/scope/sessions", 3),
                ("/scope/sessions_held", 2),
                ("/scope/recitations", 2),
                // Every request on a course series, the مشرفة's own too.
                ("/scope/change_requests", 4),
                ("/platform/teachers", 4),
                ("/platform/supervisors", 2),
                ("/platform/students", 3),
                ("/platform/teachers_unassigned", 1),
            ],
        );
        example(who, &v);
    }
    let v = f.facts(a).await;
    expect("أميرة", &v, &[("/teaching/series_confirmed", 2), ("/teaching/series_pending", 1), ("/teaching/course_students", 2)]);
    example("أميرة", &v);
    f.finish().await;
}

/// A student: no seat, a pending seat, an approved seat (first, over a
/// pending one in another مقرر); `attended` after one attendance; a held
/// certificate is not counted, a handed-over one is, a revoked one is not.
/// Another student sees none of it.
#[tokio::test]
async fn t_student_seat_attendance_certificates() {
    let Some(f) = Fx::new().await else { return };
    let t = f.user("teacher").await;
    let x = f.user("student").await;
    let y = f.user("student").await;
    let course = f.course("سورة الملك", At::Registration, "af050-st", 0).await;
    let room = f.series(course, t, "confirmed", None).await;
    let v = f.facts(x).await;
    assert!(v["student"]["seat"].is_null());
    assert!(!flag(&v, "/student/ever_seated"));
    zero_counts("no seat", &v, "student", &[]);

    f.seat(room, x, "pending").await;
    let v = f.facts(x).await;
    let seat = &v["student"]["seat"];
    assert_eq!(seat["status"], "pending");
    assert_eq!(seat["room_id"], room.to_string());
    assert!(seat["room_name"].as_str().unwrap().starts_with("سلسلة"));
    assert_eq!(seat["course_id"], course.to_string());
    assert!(!flag(&v, "/student/ever_seated"), "a pending seat is not a held seat");
    expect("pending", &v, &[("/student/rooms", 0)]);
    assert_eq!(s(&v, "/course/id"), course.to_string());

    sqlx::query("UPDATE enrollments SET status = 'approved' WHERE room_id = $1 AND student_id = $2")
        .bind(room)
        .bind(x)
        .execute(&f.pool)
        .await
        .unwrap();
    let s1 = f.session(room, "completed", Utc::now() - Duration::days(1)).await;
    let s2 = f.session(room, "completed", Utc::now() - Duration::hours(2)).await;
    f.attend(s1, x, true).await;
    f.attend(s2, x, false).await;
    f.recitation(Some(room), x, t).await;
    f.recitation(Some(room), y, t).await;
    f.certificate(x, room, "issued", None).await; // held
    let v = f.facts(x).await;
    assert_eq!(v["student"]["seat"]["status"], "approved");
    assert!(flag(&v, "/student/ever_seated"));
    expect(
        "approved",
        &v,
        &[("/student/attended", 1), ("/student/rooms", 1), ("/student/recitations", 1), ("/student/certificates", 0)],
    );
    f.certificate(x, room, "issued", Some(Utc::now() - Duration::minutes(5))).await; // handed over
    f.certificate(x, room, "revoked", Some(Utc::now() - Duration::minutes(5))).await;
    f.certificate(x, room, "issued", Some(Utc::now() + Duration::days(1))).await; // not yet
    let v = f.facts(x).await;
    expect("certificates", &v, &[("/student/certificates", 1)]);

    // A pending seat in a second open مقرر (another year) does not replace
    // the approved one.
    let other = f.course("سورة يس", At::Registration, "af050-st2", 1).await;
    let other_room = f.series(other, t, "confirmed", None).await;
    f.seat(other_room, x, "pending").await;
    let v = f.facts(x).await;
    assert_eq!(v["student"]["seat"]["room_id"], room.to_string(), "the approved seat first: {v}");
    assert_eq!(s(&v, "/course/id"), course.to_string());
    example("student", &v);

    let v = f.facts(y).await;
    assert!(v["student"]["seat"].is_null());
    expect("Y", &v, &[("/student/recitations", 1), ("/student/rooms", 0), ("/student/certificates", 0), ("/student/attended", 0)]);
    f.finish().await;
}

/// `teachers_unassigned`, the templates, and `help_videos` by rank: a
/// staff-only video is not counted for a student, a hidden row never, a
/// published row whose file is missing never.
#[tokio::test]
async fn t_platform_counts_and_help_videos() {
    let Some(f) = Fx::new().await else { return };
    let admin = f.user("admin").await;
    let staff = f.user("platform_staff").await;
    let sup = f.user("supervisor").await;
    let t1 = f.user("teacher").await;
    let _unassigned = f.user("teacher").await; // counted in `teachers_unassigned`
    let student = f.user("student").await;
    f.assign(t1, sup).await;
    f.template().await;
    f.template().await;
    let v = f.facts(admin).await;
    expect(
        "admin",
        &v,
        &[
            ("/platform/teachers", 2),
            ("/platform/supervisors", 1),
            ("/platform/students", 1),
            ("/platform/teachers_unassigned", 1),
            ("/platform/certificate_templates", 2),
        ],
    );
    f.video("G01", "student", "published", true).await;
    f.video("G02", "staff", "published", true).await;
    f.video("G03", "student", "hidden", true).await;
    f.video("G04", "student", "published", false).await;
    f.video("G05", "public", "published", true).await;
    f.video("G06", "teacher", "published", true).await;
    f.video("G07", "supervisor", "published", true).await;
    for (who, id, n) in [
        ("student", student, 2),
        ("teacher", t1, 3),
        ("supervisor", sup, 4),
        ("platform_staff", staff, 5),
        ("admin", admin, 5),
    ] {
        let v = f.facts(id).await;
        expect(who, &v, &[("/help_videos", n)]);
    }
    f.finish().await;
}

/// Several open مقررات: the مقرر in focus per 4.2. Open order (sort order):
/// U running, P preparing, R registration.
#[tokio::test]
async fn t_focus_course_with_several_open() {
    let Some(f) = Fx::new().await else { return };
    let admin = f.user("admin").await;
    let staff_teaches = f.user("platform_staff").await;
    let sup = f.user("supervisor").await;
    let t_none = f.user("teacher").await;
    let t_r = f.user("teacher").await;
    let t_ru = f.user("teacher").await;
    let st_none = f.user("student").await;
    let st_p = f.user("student").await;
    let st_u = f.user("student").await;
    let u = f.course("جارٍ", At::Running, "af050-fu", 0).await;
    let p = f.course("تحضير", At::Preparing, "af050-fp", 1).await;
    let r = f.course("تسجيل", At::Registration, "af050-fr", 2).await;
    // t_r: only a draft series, in R (a draft counts as "has a series").
    f.series(r, t_r, "draft", None).await;
    // t_ru: series in R, P and U: the first open one of hers is U.
    f.series(r, t_ru, "confirmed", None).await;
    let room_p = f.series(p, t_ru, "confirmed", None).await;
    let room_u = f.series(u, t_ru, "confirmed", None).await;
    // AF-065 phase 1: a مشرفة المنصة with a series of her own in R.
    f.series(r, staff_teaches, "confirmed", None).await;
    // t_none's only series is inactive: she has none for the focus rule.
    let gone = f.series(r, t_none, "confirmed", None).await;
    sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1").bind(gone).execute(&f.pool).await.unwrap();
    f.seat(room_p, st_p, "approved").await;
    f.seat(room_u, st_u, "pending").await;
    for (who, id, want) in [
        ("admin: the first open one", admin, u),
        ("مشرفة المنصة who teaches in R: still the first open one", staff_teaches, u),
        ("مشرفة without a series: the first in preparing", sup, p),
        ("أميرة without an active series: the first in preparing", t_none, p),
        ("أميرة with a draft series in R", t_r, r),
        ("أميرة with series in R, P and U: the first open of hers", t_ru, u),
        ("student without a seat: the first in registration", st_none, r),
        ("student seated in P", st_p, p),
        ("student with a pending seat in U", st_u, u),
    ] {
        let v = f.facts(id).await;
        expect(who, &v, &[("/open_courses", 3)]);
        assert_eq!(s(&v, "/course/id"), want.to_string(), "{who}: {v}");
        // AF-065 phase 2: the مقرر of her own groups, for the steps in «حلقاتي».
        if id == staff_teaches {
            assert_eq!(s(&v, "/teaching_course/id"), r.to_string(), "{who}: {v}");
        } else {
            assert!(v["teaching_course"].is_null(), "{who}: {v}");
        }
    }
    f.finish().await;
}

/// Year counts against all-time counts: an أميرة with a free حلقة, a student
/// in it and a completed حلقة, while a مقرر is preparing, has rooms,
/// students and sessions above 0 and every year count 0 (D12).
#[tokio::test]
async fn t_free_halaqa_year_counts_zero() {
    let Some(f) = Fx::new().await else { return };
    let admin = f.user("admin").await;
    let sup = f.user("supervisor").await;
    let a = f.user("teacher").await;
    let x = f.user("student").await;
    f.assign(a, sup).await;
    let course = f.course("سورة الملك", At::Preparing, "af050-f", 0).await;
    let free = f.free_room(a).await;
    f.seat(free, x, "approved").await;
    let done = f.session(free, "completed", Utc::now() - Duration::days(1)).await;
    f.session(free, "scheduled", Utc::now() + Duration::days(1)).await;
    f.attend(done, x, true).await;
    f.recitation(Some(free), x, a).await;
    f.recitation(None, x, a).await; // graded outside any حلقة
    let v = f.facts(a).await;
    for k in TEACHING_YEAR {
        expect("أميرة, year", &v, &[(&format!("/teaching/{k}"), 0)]);
    }
    expect(
        "أميرة, all time",
        &v,
        &[
            ("/teaching/rooms", 1),
            ("/teaching/students", 1),
            ("/teaching/sessions", 2),
            ("/teaching/sessions_upcoming", 1),
            ("/teaching/recitations", 2),
        ],
    );
    assert!(!flag(&v, "/teaching/ever_series"), "a free حلقة is not a course series");
    assert_eq!(s(&v, "/course/id"), course.to_string());
    assert_eq!(s(&v, "/course/state"), "preparing");

    let v = f.facts(x).await;
    assert!(v["student"]["seat"].is_null());
    assert!(!flag(&v, "/student/ever_seated"));
    expect("student", &v, &[("/student/attended", 0), ("/student/rooms", 1), ("/student/recitations", 2)]);

    for (who, id) in [("مشرفة", sup), ("admin", admin)] {
        let v = f.facts(id).await;
        for k in SCOPE_YEAR {
            expect(who, &v, &[(&format!("/scope/{k}"), 0)]);
        }
        expect(
            who,
            &v,
            &[
                ("/scope/rooms", 1),
                ("/scope/students", 1),
                ("/scope/sessions", 2),
                ("/scope/sessions_held", 1),
                ("/scope/recitations", 2),
            ],
        );
        assert!(!flag(&v, "/scope/ever_series"));
    }
    f.finish().await;
}

/// The year is over (the only مقرر is finished): no open مقرر, no مقرر in
/// focus, every year count 0, `ever_seated` and `ever_series` true for those
/// who took part, the all-time counts unchanged.
#[tokio::test]
async fn t_year_over() {
    let Some(f) = Fx::new().await else { return };
    let admin = f.user("admin").await;
    let sup = f.user("supervisor").await;
    let a = f.user("teacher").await;
    let x = f.user("student").await;
    let fresh = f.user("student").await;
    f.assign(a, sup).await;
    let course = f.course("سورة الملك", At::Running, "af050-o", 0).await;
    let room = f.series(course, a, "confirmed", None).await;
    f.seat(room, x, "approved").await;
    let done = f.session(room, "completed", Utc::now() - Duration::days(2)).await;
    f.attend(done, x, true).await;
    f.recitation(Some(room), x, a).await;
    f.certificate(x, room, "issued", Some(Utc::now() - Duration::hours(1))).await;
    f.change_request(room, a, "approved").await;

    let before_a = f.facts(a).await;
    let before_x = f.facts(x).await;
    let before_sup = f.facts(sup).await;
    let before_admin = f.facts(admin).await;
    expect(
        "running",
        &before_a,
        &[("/teaching/series_offered", 1), ("/teaching/course_students", 1), ("/teaching/course_sessions_held", 1)],
    );
    expect("running", &before_x, &[("/student/attended", 1)]);
    assert!(!before_x["student"]["seat"].is_null());
    expect("running", &before_sup, &[("/scope/series_offered", 1), ("/scope/teachers_with_series", 1)]);

    f.move_to(course, At::Finished).await;
    let after_a = f.facts(a).await;
    let after_x = f.facts(x).await;
    let after_sup = f.facts(sup).await;
    let after_admin = f.facts(admin).await;
    for v in [&after_a, &after_x, &after_sup, &after_admin] {
        expect("over", v, &[("/open_courses", 0)]);
        assert!(v["course"].is_null(), "{v}");
    }
    for k in TEACHING_YEAR {
        expect("أميرة, over", &after_a, &[(&format!("/teaching/{k}"), 0)]);
    }
    assert!(flag(&after_a, "/teaching/ever_series"));
    assert_eq!(pick(&after_a, "teaching", &TEACHING_ALL_TIME), pick(&before_a, "teaching", &TEACHING_ALL_TIME));

    assert!(after_x["student"]["seat"].is_null());
    assert!(flag(&after_x, "/student/ever_seated"));
    expect("student, over", &after_x, &[("/student/attended", 0)]);
    let all_time = ["rooms", "recitations", "certificates"];
    assert_eq!(pick(&after_x, "student", &all_time), pick(&before_x, "student", &all_time));

    for (who, before, after) in [("مشرفة", &before_sup, &after_sup), ("admin", &before_admin, &after_admin)] {
        for k in SCOPE_YEAR {
            expect(who, after, &[(&format!("/scope/{k}"), 0)]);
        }
        assert!(flag(after, "/scope/ever_series"), "{who}");
        assert_eq!(pick(after, "scope", &SCOPE_ALL_TIME), pick(before, "scope", &SCOPE_ALL_TIME), "{who}");
    }
    // A brand-new account in the same weeks has no history.
    let v = f.facts(fresh).await;
    assert!(!flag(&v, "/student/ever_seated"));
    f.finish().await;
}

/// A failing count fails the request (500); a role that does not read the
/// broken table is not affected.
#[tokio::test]
async fn t_failing_count_is_500() {
    let Some(f) = Fx::new().await else { return };
    let admin = f.user("admin").await;
    let student = f.user("student").await;
    f.exec("ALTER TABLE certificate_templates RENAME TO certificate_templates_gone").await;
    let r = f.guidance_raw(admin).await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR, "{}", r.text);
    f.facts(student).await;
    f.finish().await;
}
