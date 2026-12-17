// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-049 phase B2: the student's progress in the سورة of her مقرر and the
//! series-choice preference (contract 4, 5; plan 4.1 D12-D16, 4.2, 4.3, 7).
//!
//! `course_focus` on `GET /api/students/{id}/progress`:
//! - no seat, a pending or a rejected seat, a seat in a free حلقة, a seat in a
//!   مقرر that is not published → null;
//! - a seat in a مقرر with no سورة → its name, ids and state, every figure null;
//! - counted: graded or completed rows of the مقرر's سورة in its series (two
//!   series of one مقرر together); overlapping ranges once; a range past the
//!   end up to the end; planned, in-progress and skipped rows of the سورة not
//!   counted; other سور not counted and in `other_recitations` (planned ones
//!   not); free حلقة, no حلقة and another مقرر never;
//! - a student moved to another مقرر: the old series' rows no longer count;
//! - D16: among seats, the non-archived مقرر whose teaching starts latest;
//! - the viewer's record scope: the student, staff, her أميرة (narrowed to
//!   her حلقات), a مشرفة in scope; an أميرة or a مشرفة out of scope refused
//!   as before.
//!
//! Series choice without `course_id`: under one مقرر a year with two open,
//! her seat's مقرر, else the one whose registration is open now, else the
//! next to open, else the first; under several, today's order.
//!
//! Courses are global, so every test holds one lock and starts by deleting
//! every course and course series and resetting the course settings (as the
//! other AF-046 and AF-049 suites do); it does so again at its end, so a
//! suite run alone after this one finds no مقرر and no course setting. The handlers read the real clock, so
//! the dates are set around `Utc::now()`. Needs `TEST_DATABASE_URL`; without
//! it the tests pass without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[derive(Clone, Copy, Debug)]
struct U {
    id: Uuid,
    role: &'static str,
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    a: U,
    staff: U,
    t1: U,
    t2: U,
}

const SETTINGS: &str =
    "('courses.parallel', 'courses.teacher_course_limit', 'courses.series_approval')";

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM courses")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(&format!("DELETE FROM app_settings WHERE key IN {SETTINGS}"))
        .execute(pool)
        .await
        .unwrap();
}

async fn user(pool: &PgPool, role: &'static str) -> U {
    let (id, _) = insert_password_user(pool, role, PW).await;
    U { id, role }
}

/// A unique year name per call (the shared database keeps its years).
fn year_name() -> String {
    format!("af049-{}", &Uuid::new_v4().simple().to_string()[..10])
}

/// Where a مقرر stands on the real clock.
#[derive(Clone, Copy, Debug)]
enum When {
    /// Registration closed ten days ago; teaching from five days ago for 65.
    Running,
    /// Registration open since an hour ago, for a week.
    Registration,
    /// Registration opens in this many days.
    Preparing(i64),
}

/// `(opens, closes, teaching starts, teaching ends)` of `w`.
fn dates(w: When) -> (DateTime<Utc>, DateTime<Utc>, NaiveDate, NaiveDate) {
    let now = Utc::now();
    let day = |d: i64| (now + Duration::days(d)).date_naive();
    match w {
        When::Running => (
            now - Duration::days(20),
            now - Duration::days(10),
            day(-5),
            day(60),
        ),
        When::Registration => (
            now - Duration::hours(1),
            now + Duration::days(7),
            day(14),
            day(74),
        ),
        When::Preparing(d) => (
            now + Duration::days(d),
            now + Duration::days(d + 7),
            day(d + 14),
            day(d + 74),
        ),
    }
}

/// One recitation row to insert.
#[derive(Clone, Copy, Debug)]
struct Rec {
    room: Option<Uuid>,
    teacher: Uuid,
    surah: i32,
    from: i32,
    to: i32,
    grade: Option<&'static str>,
    plan: Option<&'static str>,
    hours_ago: i64,
}

fn rec(room: Option<Uuid>, teacher: U, surah: i32, from: i32, to: i32) -> Rec {
    Rec {
        room,
        teacher: teacher.id,
        surah,
        from,
        to,
        grade: None,
        plan: None,
        hours_ago: 1,
    }
}

impl Rec {
    fn graded(mut self, g: &'static str) -> Rec {
        self.grade = Some(g);
        self
    }

    fn plan(mut self, p: &'static str) -> Rec {
        self.plan = Some(p);
        self
    }

    fn ago(mut self, hours: i64) -> Rec {
        self.hours_ago = hours;
        self
    }
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let cfg = default_config();
        let app = app(state(pool.clone(), cfg.clone()));
        let a = user(&pool, "admin").await;
        let staff = user(&pool, "platform_staff").await;
        let t1 = user(&pool, "teacher").await;
        let t2 = user(&pool, "teacher").await;
        Some(Fx {
            pool,
            cfg,
            app,
            a,
            staff,
            t1,
            t2,
        })
    }

    async fn student(&self) -> U {
        user(&self.pool, "student").await
    }

    fn token(&self, u: U) -> String {
        maqraa::auth::jwt::create_token(u.id, u.role, &self.cfg.jwt_secret).unwrap()
    }

    async fn get(&self, uri: &str, u: U) -> Reply {
        let bearer = format!("Bearer {}", self.token(u));
        call(
            &self.app,
            Method::GET,
            uri,
            None,
            &[("authorization", &bearer), ("x-real-ip", "10.49.2.1")],
        )
        .await
    }

    /// `GET /api/students/{st}/progress` as `viewer`.
    async fn progress(&self, st: U, viewer: U) -> Reply {
        self.get(&format!("/api/students/{}/progress", st.id), viewer)
            .await
    }

    /// `course_focus` of `st` seen by `viewer` (asserts 200).
    async fn focus(&self, st: U, viewer: U) -> Value {
        let r = self.progress(st, viewer).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert!(r.json.get("course_focus").is_some(), "{}", r.text);
        r.json["course_focus"].clone()
    }

    /// The مقرر chosen by `GET /api/courses/current/series-choice` for `u`.
    async fn choice(&self, u: U) -> Value {
        let r = self.get("/api/courses/current/series-choice", u).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json["course"]["id"].clone()
    }

    /// A published مقرر made by SQL in `year` (the one-مقرر rule does not see
    /// it, so a test may hold several in a year or with meeting periods).
    async fn course_in(&self, year: &str, name: &str, surah: Option<i16>, w: When) -> Uuid {
        let (opens, closes, starts, ends) = dates(w);
        sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, \
             registration_closes_at, teaching_starts_on, teaching_ends_on, published_at, surah) \
             VALUES ($1, $2, 'Asia/Muscat', $3, $4, $5, $6, NOW(), $7) RETURNING id",
        )
        .bind(name)
        .bind(year)
        .bind(opens)
        .bind(closes)
        .bind(starts)
        .bind(ends)
        .bind(surah)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// [`Fx::course_in`] a year of its own.
    async fn course(&self, name: &str, surah: Option<i16>, w: When) -> Uuid {
        self.course_in(&year_name(), name, surah, w).await
    }

    async fn set_course(&self, course: Uuid, set: &str) {
        sqlx::query(&format!("UPDATE courses SET {set} WHERE id = $1"))
            .bind(course)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    /// A confirmed online series of `teacher` in `course`.
    async fn series(&self, course: Uuid, teacher: U) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, course_id, series_state, series_weekday, \
             series_start_minute, series_duration_minutes, requires_approval, is_public, website_listed, \
             timezone, max_students) \
             VALUES ($1, $2, $3, $4, 'confirmed', 6, 1200, 60, false, false, false, 'Asia/Muscat', 15)",
        )
        .bind(id)
        .bind(format!("سلسلة {}", &id.simple().to_string()[..6]))
        .bind(teacher.id)
        .bind(course)
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    /// A free حلقة of `teacher` (no مقرر).
    async fn free_room(&self, teacher: U) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO rooms (id, name, teacher_id, max_students) \
             VALUES (gen_random_uuid(), 'حلقة حرة', $1, 10) RETURNING id",
        )
        .bind(teacher.id)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Her enrolment in `room` with `status`; returns its id.
    async fn seat(&self, room: Uuid, st: U, status: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(room)
        .bind(st.id)
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Inserts `r` for `st`; returns its `created_at`.
    async fn add(&self, st: U, r: Rec) -> DateTime<Utc> {
        sqlx::query_scalar(
            "INSERT INTO recitations (student_id, room_id, teacher_id, surah, ayah_start, ayah_end, grade, \
             plan_status, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW() - make_interval(hours => $9::int)) \
             RETURNING created_at",
        )
        .bind(st.id)
        .bind(r.room)
        .bind(r.teacher)
        .bind(r.surah)
        .bind(r.from)
        .bind(r.to)
        .bind(r.grade)
        .bind(r.plan)
        .bind(r.hours_ago as i32)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn set_setting(&self, key: &str, value: Value) {
        sqlx::query(
            "INSERT INTO app_settings (key, value, updated_at) VALUES ($1, $2, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn year_of(&self, course: Uuid) -> String {
        sqlx::query_scalar("SELECT academic_year FROM courses WHERE id = $1")
            .bind(course)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn room_name(&self, room: Uuid) -> String {
        sqlx::query_scalar("SELECT name FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

/// The keys of `course_focus`, in the contract's order.
const FOCUS_KEYS: [&str; 15] = [
    "course_id",
    "course_name",
    "academic_year",
    "state",
    "room_id",
    "room_name",
    "surah",
    "ayahs_total",
    "ayahs_covered",
    "furthest_ayah",
    "recitations",
    "grades",
    "last_grade",
    "last_recited_at",
    "other_recitations",
];

/// The figures of `cf`: `(covered, furthest, recitations, other)`.
fn figures(cf: &Value) -> (Value, Value, Value, Value) {
    (
        cf["ayahs_covered"].clone(),
        cf["furthest_ayah"].clone(),
        cf["recitations"].clone(),
        cf["other_recitations"].clone(),
    )
}

fn grades(cf: &Value) -> (i64, i64, i64, i64) {
    let g = &cf["grades"];
    (
        g["excellent"].as_i64().unwrap(),
        g["good"].as_i64().unwrap(),
        g["needs_work"].as_i64().unwrap(),
        g["weak"].as_i64().unwrap(),
    )
}

fn at(v: &Value) -> DateTime<Utc> {
    v.as_str().unwrap().parse().unwrap()
}

// ------------------------------------------------------------------ course_focus

/// No seat, a pending seat, a rejected one, a seat in a free حلقة, a seat in
/// a مقرر that is not published: `course_focus` is null, and the older keys
/// are all there. An approved seat gives it.
#[tokio::test]
async fn t_focus_null_without_an_approved_seat() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let st = f.student().await;
    let c = f.course("سورة الملك", Some(67), When::Running).await;
    let room = f.series(c, f.t1).await;
    f.add(st, rec(Some(room), f.t1, 67, 1, 5).graded("good"))
        .await;

    let r = f.progress(st, st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["course_focus"], Value::Null, "{}", r.text);
    for k in [
        "student_name",
        "total_recitations",
        "surahs_covered",
        "surah_best_grades",
        "grade_distribution",
        "recent_recitations",
        "last_recitation_date",
        "streak_days",
    ] {
        assert!(r.json.get(k).is_some(), "{k} missing: {}", r.text);
    }
    assert_eq!(r.json["total_recitations"], json!(1));

    // Pending: not hers yet.
    let e = f.seat(room, st, "pending").await;
    assert_eq!(f.focus(st, st).await, Value::Null);
    assert_eq!(f.focus(st, f.a).await, Value::Null);
    // Rejected.
    sqlx::query("UPDATE enrollments SET status = 'rejected' WHERE id = $1")
        .bind(e)
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(f.focus(st, st).await, Value::Null);
    // An approved seat in a free حلقة is no seat in a مقرر.
    let free = f.free_room(f.t1).await;
    f.seat(free, st, "approved").await;
    assert_eq!(f.focus(st, st).await, Value::Null);
    // Approved in the series: there.
    sqlx::query("UPDATE enrollments SET status = 'approved' WHERE id = $1")
        .bind(e)
        .execute(&f.pool)
        .await
        .unwrap();
    let cf = f.focus(st, st).await;
    assert_eq!(cf["course_id"], json!(c), "{cf}");
    assert_eq!(cf["recitations"], json!(1), "{cf}");
    // A مقرر that is not published (a seat added by staff to a draft) is not
    // shown to her.
    f.set_course(c, "published_at = NULL").await;
    assert_eq!(f.focus(st, st).await, Value::Null);
    assert_eq!(f.focus(st, f.a).await, Value::Null);
    sqlx::query("DELETE FROM rooms WHERE id = $1")
        .bind(free)
        .execute(&f.pool)
        .await
        .unwrap();
    clean(&f.pool).await;
}

/// A seat in a مقرر with no سورة (made by name): its name, ids, year and
/// state; `surah` and every figure null, even with recitations in it.
#[tokio::test]
async fn t_focus_course_without_surah() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let st = f.student().await;
    let c = f.course("مقرر بالاسم", None, When::Running).await;
    let room = f.series(c, f.t1).await;
    f.seat(room, st, "approved").await;
    f.add(st, rec(Some(room), f.t1, 67, 1, 5).graded("good"))
        .await;

    let cf = f.focus(st, st).await;
    println!("AF049-EXAMPLE focus-no-surah {cf}");
    let keys: Vec<&String> = cf.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), FOCUS_KEYS.len(), "{cf}");
    for k in FOCUS_KEYS {
        assert!(cf.get(k).is_some(), "{k} missing: {cf}");
    }
    assert_eq!(cf["course_id"], json!(c));
    assert_eq!(cf["course_name"], json!("مقرر بالاسم"));
    assert_eq!(cf["academic_year"], json!(f.year_of(c).await));
    assert_eq!(cf["state"], json!("running"));
    assert_eq!(cf["room_id"], json!(room));
    assert_eq!(cf["room_name"], json!(f.room_name(room).await));
    for k in &FOCUS_KEYS[6..] {
        assert_eq!(cf[*k], Value::Null, "{k}: {cf}");
    }
    clean(&f.pool).await;
}

/// The counting rule: graded or completed rows of the مقرر's سورة in its
/// series, both series of the مقرر together; overlaps once; past the end up
/// to the end; planned, in-progress and skipped rows of the سورة not
/// counted; other سور in `other_recitations` (planned ones not); a free
/// حلقة, no حلقة and another مقرر never. The older keys keep the whole
/// Quran.
#[tokio::test]
async fn t_focus_counts_the_surah_in_its_series() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let st = f.student().await;
    let c = f.course("سورة الملك", Some(67), When::Running).await;
    let r1 = f.series(c, f.t1).await;
    let r2 = f.series(c, f.t2).await;
    f.seat(r1, st, "approved").await;
    let free = f.free_room(f.t1).await;
    f.seat(free, st, "approved").await;
    // Last year's مقرر of the same سورة, archived, with her seat in it.
    let old = f.course("سورة الملك", Some(67), When::Running).await;
    f.set_course(
        old,
        "archived_at = NOW(), teaching_starts_on = teaching_starts_on - 365, \
         teaching_ends_on = teaching_ends_on - 365, registration_opens_at = registration_opens_at - interval '365 days', \
         registration_closes_at = registration_closes_at - interval '365 days'",
    )
    .await;
    let r_old = f.series(old, f.t1).await;
    f.seat(r_old, st, "approved").await;

    // Counted (5): 1-5, 3-8 (overlap), 10-12 in the other series, 28-40
    // (past the end), 13 (completed, no grade, the latest).
    f.add(st, rec(Some(r1), f.t1, 67, 1, 5).graded("good").ago(10))
        .await;
    f.add(st, rec(Some(r1), f.t1, 67, 3, 8).plan("completed").ago(9))
        .await;
    f.add(
        st,
        rec(Some(r2), f.t2, 67, 10, 12).graded("excellent").ago(8),
    )
    .await;
    f.add(
        st,
        rec(Some(r1), f.t1, 67, 28, 40).graded("needs_work").ago(7),
    )
    .await;
    let last = f
        .add(st, rec(Some(r1), f.t1, 67, 13, 13).plan("completed").ago(1))
        .await;
    // The سورة, not counted: planned, in progress, skipped.
    f.add(st, rec(Some(r1), f.t1, 67, 15, 20).plan("planned").ago(6))
        .await;
    f.add(
        st,
        rec(Some(r1), f.t1, 67, 21, 22).plan("in_progress").ago(5),
    )
    .await;
    f.add(st, rec(Some(r1), f.t1, 67, 23, 23).plan("skipped").ago(4))
        .await;
    // Other سور in the series: in `other_recitations` (3), planned not.
    f.add(st, rec(Some(r1), f.t1, 2, 1, 5).graded("good").ago(3))
        .await;
    f.add(st, rec(Some(r2), f.t2, 112, 1, 4).plan("completed").ago(3))
        .await;
    f.add(st, rec(Some(r1), f.t1, 18, 1, 10).plan("skipped").ago(3))
        .await;
    f.add(st, rec(Some(r1), f.t1, 3, 1, 3).plan("planned").ago(3))
        .await;
    // Never: a free حلقة, no حلقة, another مقرر.
    f.add(
        st,
        rec(Some(free), f.t1, 67, 23, 27).graded("excellent").ago(2),
    )
    .await;
    f.add(st, rec(None, f.t1, 67, 1, 30).graded("excellent").ago(2))
        .await;
    f.add(st, rec(Some(r_old), f.t1, 67, 1, 30).graded("weak").ago(2))
        .await;

    for viewer in [st, f.a, f.staff] {
        let r = f.progress(st, viewer).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let cf = &r.json["course_focus"];
        assert_eq!(cf["course_id"], json!(c), "{cf}");
        assert_eq!(cf["course_name"], json!("سورة الملك"));
        assert_eq!(cf["state"], json!("running"));
        assert_eq!(cf["room_id"], json!(r1));
        assert_eq!(cf["surah"], json!(67));
        assert_eq!(cf["ayahs_total"], json!(30));
        // 1-8, 10-13, 28-30.
        assert_eq!(
            figures(cf),
            (json!(15), json!(30), json!(5), json!(3)),
            "{cf}"
        );
        assert_eq!(grades(cf), (1, 1, 1, 0), "{cf}");
        assert_eq!(cf["last_grade"], json!("needs_work"), "{cf}");
        assert_eq!(at(&cf["last_recited_at"]), last, "{cf}");
        // The older keys: every row of hers, the whole Quran, as before.
        assert_eq!(r.json["total_recitations"], json!(15), "{}", r.text);
        assert_eq!(
            r.json["surahs_covered"],
            json!([2, 3, 18, 67, 112]),
            "{}",
            r.text
        );
    }
    clean(&f.pool).await;
}

/// The four states of the card's data, as JSON examples: not started,
/// partly done, complete (no سورة is in `t_focus_course_without_surah`).
#[tokio::test]
async fn t_focus_not_started_partly_complete() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let st = f.student().await;
    let c = f.course("سورة الملك", Some(67), When::Registration).await;
    let room = f.series(c, f.t1).await;
    f.seat(room, st, "approved").await;

    let cf = f.focus(st, st).await;
    println!("AF049-EXAMPLE focus-not-started {cf}");
    assert_eq!(cf["state"], json!("registration"));
    assert_eq!(
        figures(&cf),
        (json!(0), Value::Null, json!(0), json!(0)),
        "{cf}"
    );
    assert_eq!(grades(&cf), (0, 0, 0, 0));
    assert_eq!(cf["last_grade"], Value::Null);
    assert_eq!(cf["last_recited_at"], Value::Null);
    assert_eq!(cf["ayahs_total"], json!(30));

    f.add(st, rec(Some(room), f.t1, 67, 1, 5).graded("good").ago(30))
        .await;
    f.add(
        st,
        rec(Some(room), f.t1, 67, 6, 12).graded("excellent").ago(20),
    )
    .await;
    f.add(st, rec(Some(room), f.t1, 67, 10, 14).graded("good").ago(10))
        .await;
    f.add(
        st,
        rec(Some(room), f.t1, 1, 1, 7).graded("excellent").ago(9),
    )
    .await;
    f.add(st, rec(Some(room), f.t1, 67, 15, 18).plan("planned"))
        .await;
    let cf = f.focus(st, st).await;
    println!("AF049-EXAMPLE focus-partly {cf}");
    assert_eq!(
        figures(&cf),
        (json!(14), json!(14), json!(3), json!(1)),
        "{cf}"
    );
    assert_eq!(grades(&cf), (1, 2, 0, 0));
    assert_eq!(cf["last_grade"], json!("good"));

    f.add(
        st,
        rec(Some(room), f.t1, 67, 15, 22)
            .graded("needs_work")
            .ago(5),
    )
    .await;
    f.add(
        st,
        rec(Some(room), f.t1, 67, 23, 30).graded("excellent").ago(2),
    )
    .await;
    let cf = f.focus(st, st).await;
    println!("AF049-EXAMPLE focus-complete {cf}");
    assert_eq!(
        figures(&cf),
        (json!(30), json!(30), json!(5), json!(1)),
        "{cf}"
    );
    assert_eq!(grades(&cf), (2, 2, 1, 0));
    assert_eq!(cf["last_grade"], json!("excellent"));
    clean(&f.pool).await;
}

/// A student moved to another مقرر of the year (several a year): the card
/// follows her seat, the old series' rows no longer count (nor as other
/// سور). D16 over years: the non-archived مقرر whose teaching starts latest;
/// an archived one only when every seat is in one.
#[tokio::test]
async fn t_focus_follows_her_seat() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.set_setting("courses.parallel", json!(true)).await;
    let st = f.student().await;
    let year = year_name();
    let a = f
        .course_in(&year, "سورة الملك", Some(67), When::Running)
        .await;
    let b = f.course_in(&year, "سورة يس", Some(36), When::Running).await;
    let ra = f.series(a, f.t1).await;
    let rb = f.series(b, f.t1).await;
    let e = f.seat(ra, st, "approved").await;
    f.add(st, rec(Some(ra), f.t1, 67, 1, 10).graded("good").ago(5))
        .await;
    f.add(st, rec(Some(ra), f.t1, 36, 1, 3).graded("good").ago(5))
        .await;
    let cf = f.focus(st, st).await;
    assert_eq!(cf["course_id"], json!(a));
    assert_eq!(
        figures(&cf),
        (json!(10), json!(10), json!(1), json!(1)),
        "{cf}"
    );

    // Moved to the series of the other مقرر.
    sqlx::query("UPDATE enrollments SET room_id = $2 WHERE id = $1")
        .bind(e)
        .bind(rb)
        .execute(&f.pool)
        .await
        .unwrap();
    let cf = f.focus(st, st).await;
    assert_eq!(cf["course_id"], json!(b), "{cf}");
    assert_eq!(cf["surah"], json!(36));
    assert_eq!(cf["ayahs_total"], json!(83));
    assert_eq!(
        figures(&cf),
        (json!(0), Value::Null, json!(0), json!(0)),
        "{cf}"
    );
    f.add(st, rec(Some(rb), f.t1, 36, 1, 5).graded("excellent").ago(1))
        .await;
    f.add(st, rec(Some(rb), f.t1, 67, 11, 12).graded("good").ago(1))
        .await;
    let cf = f.focus(st, st).await;
    assert_eq!(
        figures(&cf),
        (json!(5), json!(5), json!(1), json!(1)),
        "{cf}"
    );

    // D16: seats in two years; the latest teaching start wins.
    let s2 = f.student().await;
    let older = f.course("سورة الملك", Some(67), When::Running).await;
    let newer = f.course("سورة الرحمن", Some(55), When::Preparing(30)).await;
    let ro = f.series(older, f.t1).await;
    let rn = f.series(newer, f.t1).await;
    f.seat(rn, s2, "approved").await;
    f.seat(ro, s2, "approved").await;
    let cf = f.focus(s2, s2).await;
    assert_eq!(cf["course_id"], json!(newer), "{cf}");
    assert_eq!(cf["state"], json!("preparing"));
    assert_eq!(cf["ayahs_total"], json!(78));
    // The newer archived: the older (not archived) one.
    f.set_course(newer, "archived_at = NOW()").await;
    let cf = f.focus(s2, s2).await;
    assert_eq!(cf["course_id"], json!(older), "{cf}");
    // Every one archived: still the latest teaching start.
    f.set_course(older, "archived_at = NOW()").await;
    let cf = f.focus(s2, s2).await;
    assert_eq!(cf["course_id"], json!(newer), "{cf}");
    assert_eq!(cf["state"], json!("archived"));
    clean(&f.pool).await;
}

/// The viewer's existing scope: staff and the student see every counted
/// row; her أميرة only the rows of her own حلقات (here: each أميرة had one
/// series of the مقرر); a مشرفة the rows of her أميرات. An أميرة or a مشرفة
/// with no link to the student is refused as before (403, 404), with no
/// `course_focus`.
#[tokio::test]
async fn t_focus_viewer_scope() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let st = f.student().await;
    let t3 = user(&f.pool, "teacher").await;
    let sup1 = user(&f.pool, "supervisor").await;
    let sup2 = user(&f.pool, "supervisor").await;
    sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
        .bind(f.t1.id)
        .bind(sup1.id)
        .execute(&f.pool)
        .await
        .unwrap();
    let c = f.course("سورة الملك", Some(67), When::Running).await;
    let r1 = f.series(c, f.t1).await;
    let r2 = f.series(c, f.t2).await;
    // Her seat is with T1 now; she was with T2 before. T2 still teaches her in
    // a free حلقة (so the student is in T2's scope).
    f.seat(r1, st, "approved").await;
    let free2 = f.free_room(f.t2).await;
    f.seat(free2, st, "approved").await;
    f.add(
        st,
        rec(Some(r2), f.t2, 67, 11, 20).graded("excellent").ago(9),
    )
    .await;
    f.add(st, rec(Some(r1), f.t1, 67, 1, 10).graded("good").ago(5))
        .await;
    f.add(st, rec(Some(r1), f.t1, 2, 1, 3).graded("good").ago(4))
        .await;
    f.add(st, rec(Some(free2), f.t2, 67, 21, 30).graded("good").ago(3))
        .await;

    for viewer in [st, f.a, f.staff] {
        let cf = f.focus(st, viewer).await;
        assert_eq!(
            figures(&cf),
            (json!(20), json!(20), json!(2), json!(1)),
            "{}: {cf}",
            viewer.role
        );
    }
    for viewer in [f.t1, sup1] {
        let cf = f.focus(st, viewer).await;
        assert_eq!(cf["course_id"], json!(c));
        assert_eq!(cf["room_id"], json!(r1));
        assert_eq!(
            figures(&cf),
            (json!(10), json!(10), json!(1), json!(1)),
            "{}: {cf}",
            viewer.role
        );
        assert_eq!(grades(&cf), (0, 1, 0, 0));
    }
    let cf = f.focus(st, f.t2).await;
    assert_eq!(
        figures(&cf),
        (json!(10), json!(20), json!(1), json!(0)),
        "{cf}"
    );
    assert_eq!(cf["last_grade"], json!("excellent"));

    // No link: refused as before, nothing about her مقرر.
    let r = f.progress(st, t3).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert!(r.json.get("course_focus").is_none(), "{}", r.text);
    let r = f.progress(st, sup2).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    assert!(r.json.get("course_focus").is_none(), "{}", r.text);
    // Another student cannot read hers.
    let other = f.student().await;
    let r = f.progress(st, other).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);

    sqlx::query("DELETE FROM rooms WHERE id = $1")
        .bind(free2)
        .execute(&f.pool)
        .await
        .unwrap();
    clean(&f.pool).await;
}

// ------------------------------------------------------------------ series choice

/// One مقرر a year, two open: her seat's مقرر; else the one whose
/// registration is open now; else the next to open; else the first in the
/// open order. A pending seat is her seat (as before). Staff and أميرات keep
/// the first.
#[tokio::test]
async fn t_series_choice_under_one_prefers_in_order() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let s_seat = f.student().await;
    let s_pending = f.student().await;
    let s_none = f.student().await;

    // This year's, teaching (first in the open order), and next year's with
    // its registration open now.
    let a = f.course("سورة الملك", Some(67), When::Running).await;
    let b = f.course("سورة يس", Some(36), When::Registration).await;
    f.set_course(a, "sort_order = 1").await;
    f.set_course(b, "sort_order = 2").await;
    let ra = f.series(a, f.t1).await;
    f.series(b, f.t1).await;
    f.seat(ra, s_seat, "approved").await;
    f.seat(ra, s_pending, "pending").await;

    // 1. Her seat.
    assert_eq!(f.choice(s_seat).await, json!(a));
    assert_eq!(f.choice(s_pending).await, json!(a));
    // 2. No seat: the one whose registration is open now (not the first).
    assert_eq!(f.choice(s_none).await, json!(b));
    // Not a student: the first, as before.
    assert_eq!(f.choice(f.t1).await, json!(a));
    assert_eq!(f.choice(f.a).await, json!(a));

    // 3. No registration open: the next to open (not the first in the open
    // order, not the later one).
    f.set_course(b, "archived_at = NOW()").await;
    let later = f.course("سورة مريم", Some(19), When::Preparing(40)).await;
    let next = f.course("سورة الكهف", Some(18), When::Preparing(20)).await;
    f.set_course(later, "sort_order = 0").await;
    f.set_course(next, "sort_order = 3").await;
    assert_eq!(f.choice(s_none).await, json!(next));
    assert_eq!(f.choice(s_seat).await, json!(a));
    assert_eq!(f.choice(f.t1).await, json!(later));
    // Exactly two open (this year's teaching, next year's to open).
    f.set_course(later, "archived_at = NOW()").await;
    assert_eq!(f.choice(s_none).await, json!(next));
    assert_eq!(f.choice(s_seat).await, json!(a));

    // 4. Neither open nor to open (two teaching): the first.
    f.set_course(next, "archived_at = NOW()").await;
    let e = f.course("سورة طه", Some(20), When::Running).await;
    f.set_course(e, "sort_order = 0").await;
    assert_eq!(f.choice(s_none).await, json!(e));
    assert_eq!(f.choice(s_seat).await, json!(a));

    // One open: that one, whatever her seat.
    f.set_course(e, "archived_at = NOW()").await;
    assert_eq!(f.choice(s_none).await, json!(a));
    clean(&f.pool).await;
}

/// Several a year: today's order (her seat's مقرر, else the first), even
/// when another's registration is open now.
#[tokio::test]
async fn t_series_choice_under_several_keeps_todays_order() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.set_setting("courses.parallel", json!(true)).await;
    let s_a = f.student().await;
    let s_b = f.student().await;
    let s_none = f.student().await;
    let a = f.course("سورة الملك", Some(67), When::Running).await;
    let b = f.course("سورة يس", Some(36), When::Registration).await;
    f.set_course(a, "sort_order = 1").await;
    f.set_course(b, "sort_order = 2").await;
    let ra = f.series(a, f.t1).await;
    let rb = f.series(b, f.t1).await;
    f.seat(ra, s_a, "approved").await;
    f.seat(rb, s_b, "approved").await;

    assert_eq!(f.choice(s_none).await, json!(a));
    assert_eq!(f.choice(s_a).await, json!(a));
    assert_eq!(f.choice(s_b).await, json!(b));
    // Next to open, under several: still the first.
    f.set_course(b, "archived_at = NOW()").await;
    let next = f.course("سورة الكهف", Some(18), When::Preparing(20)).await;
    f.set_course(next, "sort_order = 3").await;
    assert_eq!(f.choice(s_none).await, json!(a));
    clean(&f.pool).await;
}
