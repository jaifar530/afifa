// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-046 phase B2 (build notes 1.1, 1.3-1.7): the server side of the أميرة and
//! the staff tools.
//!
//! - migration 099 (runs twice); course description and sort order;
//! - the أميرة's hour (`teacher_time_clash`) on create, slot change and
//!   confirm, in one course and across courses, whoever acts;
//! - the limit of مقررات (`teacher_course_limit`), drafts not counted, a
//!   مشرفة who teaches not bound, two creates at once;
//! - the approval of her series: states, decision, list, notices, the
//!   setting turned off, and "not offered to students" on every way into a
//!   seat;
//! - the مشرفة's overview;
//! - clone `copy_series`, year copy, archive, merge, course totals.
//!
//! Courses are global, so every test holds one lock and starts by deleting
//! every course and course series (as the AF-024 and B1 suites do), and resets
//! the three course settings. Needs `TEST_DATABASE_URL`; without it the tests
//! pass without checking.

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

#[derive(Clone)]
struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    a: U,
    ps: U,
    /// مشرفة of t1 and t2.
    s1: U,
    /// مشرفة of t3.
    s2: U,
    t1: U,
    t2: U,
    t3: U,
    inst_x: String,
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

/// A unique year text per test run (the shared database keeps its years).
fn year_text() -> String {
    format!("af046b2-{}", &Uuid::new_v4().simple().to_string()[..10])
}

fn today() -> NaiveDate {
    Utc::now().date_naive()
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let mut cfg = default_config();
        cfg.notifications_enabled = true;
        let app = app(state(pool.clone(), cfg.clone()));
        let a = user(&pool, "admin").await;
        let ps = user(&pool, "platform_staff").await;
        let s1 = user(&pool, "supervisor").await;
        let s2 = user(&pool, "supervisor").await;
        let t1 = user(&pool, "teacher").await;
        let t2 = user(&pool, "teacher").await;
        let t3 = user(&pool, "teacher").await;
        for (t, s) in [(t1, s1), (t2, s1), (t3, s2)] {
            sqlx::query(
                "INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)",
            )
            .bind(t.id)
            .bind(s.id)
            .execute(&pool)
            .await
            .unwrap();
        }
        let inst_x = format!("af46b_{}", &Uuid::new_v4().simple().to_string()[..8]);
        sqlx::query("INSERT INTO institutions (code, name_ar, kind) VALUES ($1, $2, 'university')")
            .bind(&inst_x)
            .bind(format!("جامعة {inst_x}"))
            .execute(&pool)
            .await
            .unwrap();
        for t in [s1, s2, t1, t2, t3] {
            sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
                .bind(t.id)
                .bind(&inst_x)
                .execute(&pool)
                .await
                .unwrap();
        }
        Some(Fx {
            pool,
            cfg,
            app,
            a,
            ps,
            s1,
            s2,
            t1,
            t2,
            t3,
            inst_x,
        })
    }

    async fn student(&self) -> U {
        let s = user(&self.pool, "student").await;
        sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
            .bind(s.id)
            .bind(&self.inst_x)
            .execute(&self.pool)
            .await
            .unwrap();
        s
    }

    fn token(&self, u: U) -> String {
        maqraa::auth::jwt::create_token(u.id, u.role, &self.cfg.jwt_secret).unwrap()
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, u: U) -> Reply {
        let bearer = format!("Bearer {}", self.token(u));
        call(
            &self.app,
            method,
            uri,
            body,
            &[("authorization", &bearer), ("x-real-ip", "10.46.2.1")],
        )
        .await
    }

    async fn get(&self, uri: &str, u: U) -> Reply {
        self.req(Method::GET, uri, None, u).await
    }

    async fn post(&self, uri: &str, body: Value, u: U) -> Reply {
        self.req(Method::POST, uri, Some(body), u).await
    }

    async fn put(&self, uri: &str, body: Value, u: U) -> Reply {
        self.req(Method::PUT, uri, Some(body), u).await
    }

    /// A published course written directly (its year found or made from the
    /// text by migration 098's trigger).
    async fn course_at(
        &self,
        name: &str,
        year: &str,
        opens: DateTime<Utc>,
        closes: DateTime<Utc>,
        starts: NaiveDate,
        ends: NaiveDate,
    ) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at) \
             VALUES ($1, $2, 'Asia/Muscat', $3, $4, $5, $6, NOW()) RETURNING id",
        )
        .bind(name)
        .bind(year)
        .bind(opens)
        .bind(closes)
        .bind(starts)
        .bind(ends)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Before registration (opens in two days): the أميرة adds herself.
    /// Teaching from day 10 for 8 weeks.
    async fn preparing(&self, name: &str, year: &str) -> Uuid {
        let now = Utc::now();
        let starts = today() + Duration::days(10);
        self.course_at(
            name,
            year,
            now + Duration::days(2),
            now + Duration::days(5),
            starts,
            starts + Duration::days(55),
        )
        .await
    }

    /// Registration open now; teaching from day 10 for 8 weeks.
    async fn open_course(&self, name: &str, year: &str) -> Uuid {
        let now = Utc::now();
        let starts = today() + Duration::days(10);
        self.course_at(
            name,
            year,
            now - Duration::hours(1),
            now + Duration::days(5),
            starts,
            starts + Duration::days(55),
        )
        .await
    }

    async fn open_window(&self, course: Uuid) {
        let now = Utc::now();
        sqlx::query("UPDATE courses SET registration_opens_at = $2, registration_closes_at = $3 WHERE id = $1")
            .bind(course)
            .bind(now - Duration::hours(1))
            .bind(now + Duration::days(5))
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn year_of(&self, course: Uuid) -> Uuid {
        sqlx::query_scalar("SELECT academic_year_id FROM courses WHERE id = $1")
            .bind(course)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// `POST /api/courses/{course}/series` by `by` for `teacher`.
    async fn add(
        &self,
        course: Uuid,
        by: U,
        teacher: U,
        weekday: i16,
        start: i16,
        draft: bool,
    ) -> Reply {
        let mut body = json!({ "weekday": weekday, "start_minute": start, "delivery_mode": "online", "draft": draft });
        if by.id != teacher.id {
            body["teacher_id"] = json!(teacher.id);
        }
        self.post(&format!("/api/courses/{course}/series"), body, by)
            .await
    }

    /// A series that must be made (201).
    async fn series(
        &self,
        course: Uuid,
        by: U,
        teacher: U,
        weekday: i16,
        start: i16,
        draft: bool,
    ) -> Uuid {
        let r = self.add(course, by, teacher, weekday, start, draft).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        id_of(&r)
    }

    async fn confirm(&self, room: Uuid, by: U) -> Reply {
        self.post(&format!("/api/series/{room}/confirm"), json!({}), by)
            .await
    }

    async fn decide(&self, room: Uuid, by: U, body: Value) -> Reply {
        self.post(&format!("/api/series/{room}/approval"), body, by)
            .await
    }

    async fn approval(&self, room: Uuid) -> Option<String> {
        sqlx::query_scalar("SELECT series_approval FROM rooms WHERE id = $1")
            .bind(room)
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

    async fn approval_on(&self) {
        self.set_setting("courses.series_approval", json!(true))
            .await;
    }

    async fn notices(&self, u: U, kind: &str) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT payload FROM in_app_notifications WHERE user_id = $1 AND kind = $2 ORDER BY created_at",
        )
        .bind(u.id)
        .bind(kind)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn audit_count(&self, action: &str, target: Option<Uuid>) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_log WHERE action = $1 AND ($2::uuid IS NULL OR target_id = $2)",
        )
        .bind(action)
        .bind(target)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn enrollment(&self, room: Uuid, s: U) -> Uuid {
        sqlx::query_scalar("SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2")
            .bind(room)
            .bind(s.id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn approved(&self, room: Uuid) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM enrollments WHERE room_id = $1 AND status = 'approved'",
        )
        .bind(room)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }
}

fn code(r: &Reply) -> &str {
    r.json["code"]
        .as_str()
        .unwrap_or_else(|| r.json["error"].as_str().unwrap_or(""))
}

fn id_of(r: &Reply) -> Uuid {
    r.json["id"].as_str().unwrap().parse().unwrap()
}

fn assert_clash(r: &Reply, series: Uuid, course: Uuid, course_name: &str) {
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(r), "teacher_time_clash", "{}", r.text);
    assert_eq!(r.json["series_id"], json!(series.to_string()), "{}", r.text);
    assert_eq!(r.json["course_id"], json!(course.to_string()), "{}", r.text);
    assert_eq!(r.json["course_name"], json!(course_name), "{}", r.text);
    assert!(
        r.json["series_name"]
            .as_str()
            .is_some_and(|n| !n.is_empty()),
        "{}",
        r.text
    );
}

fn assert_limit(r: &Reply, limit: i64, courses: &[Uuid]) {
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(r), "teacher_course_limit", "{}", r.text);
    assert_eq!(r.json["limit"], json!(limit), "{}", r.text);
    let got: Vec<String> = r.json["courses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect();
    let want: Vec<String> = courses.iter().map(|c| c.to_string()).collect();
    assert_eq!(got, want, "{}", r.text);
    assert!(r.json["courses"][0]["name_ar"].is_string(), "{}", r.text);
}

/// Sends every request at once and returns the replies in order.
async fn all_at_once<F, Fut>(n: usize, f: F) -> Vec<Reply>
where
    F: Fn(usize) -> Fut,
    Fut: std::future::Future<Output = Reply> + Send + 'static,
{
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(n));
    let mut handles = Vec::with_capacity(n);
    for i in 0..n {
        let fut = f(i);
        let b = barrier.clone();
        handles.push(tokio::spawn(async move {
            b.wait().await;
            fut.await
        }));
    }
    let mut out = Vec::with_capacity(n);
    for h in handles {
        out.push(h.await.unwrap());
    }
    out
}

// ------------------------------------------------------------------ migration 099, description

/// Migration 099 runs a second time without error and leaves its columns.
#[tokio::test]
async fn t_migration_099_runs_twice() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let sql = include_str!("../migrations/099_courses_description_series_approval.sql");
    sqlx::raw_sql(sql).execute(&pool).await.expect("second run");
    sqlx::raw_sql(sql).execute(&pool).await.expect("third run");
    let cols: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns WHERE table_name IN ('courses', 'rooms') \
         AND column_name IN ('description_ar', 'description_en', 'sort_order', 'series_approval', \
         'series_approval_note', 'series_submitted_at', 'series_approval_at', 'series_approval_by') \
         ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cols.len(), 8, "{cols:?}");
    let err = sqlx::query("UPDATE rooms SET series_approval = 'maybe' WHERE false")
        .execute(&pool)
        .await;
    assert!(err.is_ok(), "no row touched");
    let bad = sqlx::query(
        "INSERT INTO rooms (id, name, teacher_id, max_students, series_approval) \
         SELECT gen_random_uuid(), 'x', id, 1, 'maybe' FROM users LIMIT 1",
    )
    .execute(&pool)
    .await;
    assert!(bad.is_err(), "the check refuses an unknown state");
}

/// Create, update and clone carry `description_ar`, `description_en` and
/// `sort_order`; > 300 characters → `400 invalid_description`; null clears;
/// `GET /api/courses/open` fills them and orders by `sort_order` first.
#[tokio::test]
async fn t_course_description_and_order() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.set_setting("courses.parallel", json!(true)).await;
    let y = year_text();
    let now = Utc::now();
    let body = |name: &str, sort: i32| {
        json!({
            "name_ar": name, "academic_year": y,
            "registration_opens_at": now - Duration::hours(1),
            "registration_closes_at": now + Duration::days(5),
            "teaching_starts_on": today() + Duration::days(10),
            "teaching_ends_on": today() + Duration::days(60),
            "description_ar": "مقرر سورة مريم للطالبات", "description_en": "Surat Maryam",
            "sort_order": sort,
        })
    };
    let r = f
        .post("/api/admin/courses", body("سورة مريم", 5), f.a)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["description_ar"], json!("مقرر سورة مريم للطالبات"));
    assert_eq!(r.json["description_en"], json!("Surat Maryam"));
    assert_eq!(r.json["sort_order"], json!(5));
    let maryam = id_of(&r);
    let r = f
        .post("/api/admin/courses", body("سورة الحج", 1), f.a)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let hajj = id_of(&r);
    for id in [maryam, hajj] {
        f.post(&format!("/api/admin/courses/{id}/publish"), json!({}), f.a)
            .await;
    }
    let mut long = body("سورة طه", 0);
    long["description_ar"] = json!("ا".repeat(301));
    let r = f.post("/api/admin/courses", long, f.a).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "invalid_description"),
        "{}",
        r.text
    );
    let mut exact = body("سورة طه", 0);
    exact["description_ar"] = json!("ا".repeat(300));
    exact["registration_opens_at"] = json!(now + Duration::days(400));
    exact["registration_closes_at"] = json!(now + Duration::days(401));
    exact["teaching_starts_on"] = json!(today() + Duration::days(402));
    exact["teaching_ends_on"] = json!(today() + Duration::days(403));
    let r = f.post("/api/admin/courses", exact, f.a).await;
    assert_eq!(
        r.status,
        StatusCode::CREATED,
        "300 characters pass: {}",
        r.text
    );
    let r = f
        .put(
            &format!("/api/admin/courses/{maryam}"),
            json!({ "description_en": null, "sort_order": 0 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["description_en"], Value::Null);
    assert_eq!(
        r.json["description_ar"],
        json!("مقرر سورة مريم للطالبات"),
        "kept"
    );
    assert_eq!(r.json["sort_order"], json!(0));
    let r = f
        .put(
            &format!("/api/admin/courses/{maryam}"),
            json!({ "sort_order": 10000 }),
            f.a,
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "invalid_value")
    );
    // The open list: sort order first (مريم 0 before الحج 1), description,
    // zone and default length.
    let st = f.student().await;
    let r = f.get("/api/courses/open", st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let list = r.json["courses"].as_array().unwrap();
    assert_eq!(list.len(), 2, "{}", r.text);
    assert_eq!(list[0]["id"], json!(maryam.to_string()));
    assert_eq!(list[1]["id"], json!(hajj.to_string()));
    assert_eq!(list[0]["description_ar"], json!("مقرر سورة مريم للطالبات"));
    assert_eq!(list[1]["description_en"], json!("Surat Maryam"));
    assert_eq!(list[0]["timezone"], json!("Asia/Muscat"));
    assert_eq!(list[0]["default_duration_minutes"], json!(60));
    // The current course follows the same order.
    let r = f.get("/api/courses/current", st).await;
    assert_eq!(
        r.json["course"]["id"],
        json!(maryam.to_string()),
        "{}",
        r.text
    );
    clean(&f.pool).await;
}

// ------------------------------------------------------------------ the hour (1.4)

/// One course: a clash on create (her draft too, staff for her too), on a
/// slot change and on confirm; touching ends do not clash.
#[tokio::test]
async fn t_hour_clash_in_one_course() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let p = f.preparing("سورة مريم", &y).await;
    let first = f.series(p, f.a, f.t1, 0, 600, false).await;
    // Staff for her, and she herself (draft or not).
    for (by, draft) in [(f.a, false), (f.s1, false), (f.t1, true), (f.t1, false)] {
        let r = f.add(p, by, f.t1, 0, 630, draft).await;
        assert_clash(&r, first, p, "سورة مريم");
    }
    // 11:00 touches 10:00-11:00: allowed.
    let second = f.series(p, f.t1, f.t1, 0, 660, false).await;
    // A slot change into the hour is refused; elsewhere allowed.
    let r = f
        .put(
            &format!("/api/series/{second}"),
            json!({ "start_minute": 590 }),
            f.t1,
        )
        .await;
    assert_clash(&r, first, p, "سورة مريم");
    let r = f
        .put(
            &format!("/api/series/{second}"),
            json!({ "start_minute": 720 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Its own slot is not a clash with itself.
    let r = f
        .put(
            &format!("/api/series/{second}"),
            json!({ "duration_minutes": 90 }),
            f.t1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // A draft at an hour that a confirmed series takes later: confirm refuses.
    let draft = f.series(p, f.t1, f.t1, 1, 600, true).await;
    let held = f.series(p, f.a, f.t1, 1, 600, false).await;
    let r = f.confirm(draft, f.t1).await;
    assert_clash(&r, held, p, "سورة مريم");
    let r = f.confirm(draft, f.a).await;
    assert_clash(&r, held, p, "سورة مريم");
    // Another أميرة at the same hour: no clash.
    f.series(p, f.a, f.t2, 0, 600, false).await;
    clean(&f.pool).await;
}

/// Across courses: overlapping teaching dates clash (the hour comes before
/// the limit); another year's course whose dates do not overlap, a course of
/// the same year taught later, and an archived course do not.
#[tokio::test]
async fn t_hour_clash_across_courses() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.set_setting("courses.teacher_course_limit", json!(5))
        .await;
    let y = year_text();
    let now = Utc::now();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    let first = f.series(a, f.a, f.t1, 2, 18 * 60, false).await;
    let r = f.add(b, f.a, f.t1, 2, 18 * 60 + 30, false).await;
    assert_clash(&r, first, a, "سورة الأنبياء");
    // The limit at 1 still answers the hour first.
    f.set_setting("courses.teacher_course_limit", json!(1))
        .await;
    let r = f.add(b, f.s1, f.t1, 2, 18 * 60, false).await;
    assert_clash(&r, first, a, "سورة الأنبياء");
    f.set_setting("courses.teacher_course_limit", json!(5))
        .await;
    // Same year, taught after A ends: no overlap of the dates.
    let later_start = today() + Duration::days(70);
    let c = f
        .course_at(
            "سورة طه",
            &y,
            now - Duration::hours(1),
            now + Duration::days(5),
            later_start,
            later_start + Duration::days(30),
        )
        .await;
    f.series(c, f.a, f.t1, 2, 18 * 60, false).await;
    // Next year's course, a year later.
    let next = f
        .course_at(
            "سورة مريم",
            &year_text(),
            now - Duration::hours(1),
            now + Duration::days(5),
            today() + Duration::days(375),
            today() + Duration::days(430),
        )
        .await;
    f.series(next, f.a, f.t1, 2, 18 * 60, false).await;
    // An archived course does not hold her hour.
    sqlx::query("UPDATE courses SET archived_at = NOW() WHERE id = $1")
        .bind(a)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.add(b, f.a, f.t1, 2, 18 * 60, false).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    clean(&f.pool).await;
}

/// Phase R: a series-wide change request (AF-024 phase E) moves the series'
/// slot when it is approved, so it keeps her hour too (1.4: "on a slot
/// change, whoever acts"). Asking for an hour another series of hers holds is
/// refused; a request whose hour was taken after it was asked is refused at
/// approval and stays pending, the slot unchanged; once that hour is free
/// again the approval passes.
#[tokio::test]
async fn t_series_request_keeps_her_hour() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let p = f.preparing("سورة يس", &y).await;
    let moving = f.series(p, f.a, f.t1, 0, 7 * 60, false).await;
    let held = f.series(p, f.a, f.t1, 1, 18 * 60, false).await;
    let switch = |on: bool| json!({ "key": "teacher_change_series_time", "enabled": on });
    let r = f.put("/api/admin/role-settings", switch(true), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let ask = |weekday: i16, minute: i16| json!({ "proposed_weekday": weekday, "proposed_start_minute": minute, "reason": "تغيّر جدول المحاضرات" });
    let slot = || async {
        sqlx::query_as::<_, (i16, i16)>(
            "SELECT series_weekday, series_start_minute FROM rooms WHERE id = $1",
        )
        .bind(moving)
        .fetch_one(&f.pool)
        .await
        .unwrap()
    };

    // Into the hour of her other series: refused when asked.
    let uri = format!("/api/series/{moving}/change-requests");
    let r = f.post(&uri, ask(1, 18 * 60 + 30), f.t1).await;
    assert_clash(&r, held, p, "سورة يس");

    // Asked for a free hour; another series of hers takes it before the
    // approval: refused, nothing moves, the request stays pending.
    let r = f.post(&uri, ask(2, 18 * 60), f.t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let q = id_of(&r);
    let taker = f.series(p, f.a, f.t1, 2, 18 * 60 + 30, false).await;
    let r = f
        .get(&format!("/api/change-requests/{q}/preview"), f.s1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["refusal"], json!("teacher_time_clash"), "{}", r.text);
    let approve = format!("/api/change-requests/{q}/approve");
    let r = f.post(&approve, json!({}), f.s1).await;
    assert_clash(&r, taker, p, "سورة يس");
    assert_eq!(slot().await, (0, 7 * 60));
    let status: String =
        sqlx::query_scalar("SELECT status::text FROM session_change_requests WHERE id = $1")
            .bind(q)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(status, "pending");

    // The hour free again (that series archived): the approval passes.
    sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1")
        .bind(taker)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.post(&approve, json!({}), f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(slot().await, (2, 18 * 60));

    let r = f.put("/api/admin/role-settings", switch(false), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    clean(&f.pool).await;
}

// ------------------------------------------------------------------ the limit (1.5)

/// Limit 1 refuses a confirmed series in a second course of the year, from
/// her and from staff; drafts do not count; confirming a draft checks;
/// limit 2 accepts; lowering removes nothing; a مشرفة who teaches is not
/// bound; another year is independent.
#[tokio::test]
async fn t_course_limit() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let p1 = f.preparing("سورة مريم", &y).await;
    let p2 = f.preparing("سورة الحج", &y).await;
    // Drafts in both: allowed.
    let d1 = f.series(p1, f.t2, f.t2, 0, 9 * 60, true).await;
    let d2 = f.series(p2, f.t2, f.t2, 1, 9 * 60, true).await;
    let r = f.confirm(d1, f.t2).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.confirm(d2, f.t2).await;
    assert_limit(&r, 1, &[p1]);
    let r = f.add(p2, f.t2, f.t2, 2, 9 * 60, false).await;
    assert_limit(&r, 1, &[p1]);
    for by in [f.a, f.ps, f.s1] {
        let r = f.add(p2, by, f.t2, 3, 9 * 60, false).await;
        assert_limit(&r, 1, &[p1]);
    }
    // Phase R: the open list says so (`limit_reached`), for her only; a
    // مشرفة is never bound; staff get no key.
    let reached = |r: &Reply, course: Uuid| -> Value {
        r.json["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == json!(course))
            .unwrap_or_else(|| panic!("{course} not open: {}", r.text))["limit_reached"]
            .clone()
    };
    let r = f.get("/api/courses/open", f.t2).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(reached(&r, p1), json!(false));
    assert_eq!(reached(&r, p2), json!(true));
    let r = f.get("/api/courses/open", f.s1).await;
    assert_eq!(reached(&r, p2), json!(false));
    let r = f.get("/api/courses/open", f.a).await;
    assert_eq!(reached(&r, p2), Value::Null);
    // More series in the course she already teaches: allowed.
    f.series(p1, f.t2, f.t2, 4, 9 * 60, false).await;
    // Limit 2 (set by مشرفة المنصة through the settings).
    let r = f
        .put(
            "/api/admin/course-settings",
            json!({ "teacher_course_limit": 2 }),
            f.ps,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.confirm(d2, f.t2).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // A third course at limit 2: refused, listing both.
    let p3 = f.preparing("سورة طه", &y).await;
    let r = f.add(p3, f.a, f.t2, 5, 9 * 60, false).await;
    assert_limit(&r, 2, &[p1, p2]);
    // Lowering removes nothing; new confirmations in p2 are refused.
    f.put(
        "/api/admin/course-settings",
        json!({ "teacher_course_limit": 1 }),
        f.a,
    )
    .await;
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM rooms WHERE teacher_id = $1 AND series_state = 'confirmed'",
    )
    .bind(f.t2.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(n, 3);
    let r = f.add(p2, f.a, f.t2, 6, 9 * 60, false).await;
    assert_limit(&r, 1, &[p1]);
    // A مشرفة who teaches is not bound.
    f.series(p1, f.s1, f.s1, 0, 7 * 60, false).await;
    f.series(p2, f.s1, f.s1, 1, 7 * 60, false).await;
    f.series(p3, f.s1, f.s1, 2, 7 * 60, false).await;
    // Another year is independent.
    let other = f
        .course_at(
            "سورة الكهف",
            &year_text(),
            Utc::now() + Duration::days(2),
            Utc::now() + Duration::days(5),
            today() + Duration::days(400),
            today() + Duration::days(450),
        )
        .await;
    f.series(other, f.t2, f.t2, 0, 9 * 60, false).await;
    clean(&f.pool).await;
}

/// Two creates at once for one أميرة in two courses of a year (limit 1): one
/// is made, the other refused; two at once at one hour in one course: one.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn t_two_creates_at_once_give_one() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    for round in 0..5 {
        let replies = all_at_once(2, |i| {
            let f = f.clone();
            let course = if i == 0 { a } else { b };
            async move {
                f.add(course, f.a, f.t3, (i as i16) + 1, 8 * 60, false)
                    .await
            }
        })
        .await;
        let made = replies
            .iter()
            .filter(|r| r.status == StatusCode::CREATED)
            .count();
        let refused = replies
            .iter()
            .filter(|r| code(r) == "teacher_course_limit")
            .count();
        assert_eq!(
            (made, refused),
            (1, 1),
            "round {round}: {:?}",
            replies.iter().map(|r| &r.text).collect::<Vec<_>>()
        );
        sqlx::query("DELETE FROM rooms WHERE teacher_id = $1")
            .bind(f.t3.id)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    for round in 0..3 {
        let replies = all_at_once(2, |_| {
            let f = f.clone();
            async move { f.add(a, f.a, f.t3, 3, 8 * 60, false).await }
        })
        .await;
        let made = replies
            .iter()
            .filter(|r| r.status == StatusCode::CREATED)
            .count();
        let clash = replies
            .iter()
            .filter(|r| code(r) == "teacher_time_clash")
            .count();
        assert_eq!((made, clash), (1, 1), "round {round}");
        sqlx::query("DELETE FROM rooms WHERE teacher_id = $1")
            .bind(f.t3.id)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    clean(&f.pool).await;
}

// ------------------------------------------------------------------ approval (1.6)

/// The states on create, confirm and edit by her and by staff, the series
/// view keys, the decision (rights, codes, audit, notices) and the notices
/// to her مشرفة.
#[tokio::test]
async fn t_approval_states_and_decision() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let p = f.preparing("سورة مريم", &y).await;
    // Off: nothing is under approval.
    let off = f.series(p, f.t1, f.t1, 6, 7 * 60, false).await;
    assert_eq!(f.approval(off).await, None);
    f.approval_on().await;
    // Hers, confirmed at once: pending, submitted, her مشرفة told.
    let r = f.add(p, f.t1, f.t1, 0, 9 * 60, false).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["approval"], json!("pending"));
    assert!(r.json["submitted_at"].is_string(), "{}", r.text);
    assert_eq!(r.json["course_name"], json!("سورة مريم"));
    assert!(
        r.json.get("can_approve").is_none(),
        "not for the أميرة: {}",
        r.text
    );
    let s_a = id_of(&r);
    let n = f.notices(f.s1, "series_pending_approval").await;
    assert_eq!(n.len(), 1);
    assert_eq!(n[0]["count"], json!(1));
    assert_eq!(n[0]["course_id"], json!(p.to_string()));
    assert_eq!(n[0]["course_name"], json!("سورة مريم"));
    assert!(
        f.notices(f.s2, "series_pending_approval").await.is_empty(),
        "not another مشرفة"
    );
    // A second one: still one line, count 2.
    let s_b = f.series(p, f.t1, f.t1, 1, 9 * 60, false).await;
    let n = f.notices(f.s1, "series_pending_approval").await;
    assert_eq!(n.len(), 1);
    assert_eq!(n[0]["count"], json!(2));
    // A draft is not submitted; confirming it is.
    let d = f.series(p, f.t1, f.t1, 2, 9 * 60, true).await;
    assert_eq!(f.approval(d).await, None);
    let r = f.confirm(d, f.t1).await;
    assert_eq!(r.json["approval"], json!("pending"), "{}", r.text);
    // Staff for her: approved by that act.
    for (by, wd) in [(f.a, 3), (f.ps, 4), (f.s1, 5)] {
        let r = f.add(p, by, f.t1, wd, 9 * 60, false).await;
        assert_eq!(r.json["approval"], json!("approved"), "{}", r.text);
    }
    // A مشرفة who teaches: never under approval.
    let own = f.series(p, f.s1, f.s1, 0, 6 * 60, false).await;
    assert_eq!(f.approval(own).await, None);
    // Her مشرفة sees `can_approve`.
    let r = f
        .get(
            &format!("/api/courses/{p}/series?teacher_id={}", f.t1.id),
            f.s1,
        )
        .await;
    let row = r
        .json
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == json!(s_a.to_string()))
        .unwrap()
        .clone();
    assert_eq!(row["can_approve"], json!(true), "{row}");
    assert_eq!(row["approval"], json!("pending"));
    // A name-only change keeps pending.
    let r = f
        .put(
            &format!("/api/series/{s_a}"),
            json!({ "name": "حلقة الفجر" }),
            f.t1,
        )
        .await;
    assert_eq!(r.json["approval"], json!("pending"), "{}", r.text);
    // Decision rights: the أميرة 403, another مشرفة hidden, a bad body 400.
    let r = f.decide(s_a, f.t1, json!({ "decision": "approve" })).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let r = f.decide(s_a, f.s2, json!({ "decision": "approve" })).await;
    assert!(
        r.status == StatusCode::NOT_FOUND || r.status == StatusCode::FORBIDDEN,
        "{}",
        r.text
    );
    let r = f.decide(s_a, f.s1, json!({ "decision": "maybe" })).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "invalid_decision")
    );
    let r = f.decide(s_a, f.s1, json!({ "decision": "return" })).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "invalid_note")
    );
    let r = f
        .decide(
            s_a,
            f.s1,
            json!({ "decision": "return", "note": "x".repeat(501) }),
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "invalid_note")
    );
    // مشرفة المنصة approves.
    let r = f.decide(s_a, f.ps, json!({ "decision": "approve" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["approval"], json!("approved"));
    assert_eq!(r.json["can_approve"], json!(false));
    assert_eq!(f.audit_count("series_approved", Some(s_a)).await, 1);
    let told = f.notices(f.t1, "series_approval_decided").await;
    assert_eq!(told.last().unwrap()["decision"], json!("approved"));
    let r = f.decide(s_a, f.ps, json!({ "decision": "approve" })).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "series_not_pending")
    );
    // Approved, then a name change: stays; a slot change by her: pending again.
    let r = f
        .put(
            &format!("/api/series/{s_a}"),
            json!({ "name": "حلقة الضحى" }),
            f.t1,
        )
        .await;
    assert_eq!(r.json["approval"], json!("approved"), "{}", r.text);
    let r = f
        .put(
            &format!("/api/series/{s_a}"),
            json!({ "start_minute": 10 * 60 }),
            f.t1,
        )
        .await;
    assert_eq!(r.json["approval"], json!("pending"), "{}", r.text);
    // Her مشرفة returns it with a note.
    let r = f
        .decide(
            s_a,
            f.s1,
            json!({ "decision": "return", "note": "غيّري الوقت من فضلكِ" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["approval"], json!("returned"));
    assert_eq!(r.json["approval_note"], json!("غيّري الوقت من فضلكِ"));
    assert_eq!(f.audit_count("series_returned", Some(s_a)).await, 1);
    let told = f.notices(f.t1, "series_approval_decided").await;
    assert_eq!(told.last().unwrap()["decision"], json!("returned"));
    assert_eq!(told.last().unwrap()["note"], json!("غيّري الوقت من فضلكِ"));
    // She edits (even the name only): pending again, the note cleared.
    let r = f
        .put(
            &format!("/api/series/{s_a}"),
            json!({ "name": "حلقة الصباح" }),
            f.t1,
        )
        .await;
    assert_eq!(r.json["approval"], json!("pending"), "{}", r.text);
    assert_eq!(r.json["approval_note"], Value::Null);
    // Staff change her slot: approved by that act.
    let r = f
        .put(
            &format!("/api/series/{s_b}"),
            json!({ "start_minute": 11 * 60 }),
            f.a,
        )
        .await;
    assert_eq!(r.json["approval"], json!("approved"), "{}", r.text);
    clean(&f.pool).await;
}

/// `GET /api/series/approvals`: the caller's scope, the status and course
/// filters.
#[tokio::test]
async fn t_approvals_list() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.approval_on().await;
    let y = year_text();
    let p = f.preparing("سورة مريم", &y).await;
    let q = f.preparing("سورة الحج", &y).await;
    let a1 = f.series(p, f.t1, f.t1, 0, 9 * 60, false).await;
    let a2 = f.series(p, f.t2, f.t2, 0, 9 * 60, false).await;
    let a3 = f.series(p, f.t3, f.t3, 0, 9 * 60, false).await;
    let b1 = f.series(q, f.t1, f.t1, 1, 9 * 60, true).await;
    f.set_setting("courses.teacher_course_limit", json!(2))
        .await;
    assert_eq!(f.confirm(b1, f.t1).await.status, StatusCode::OK);
    let r = f
        .decide(
            a2,
            f.s1,
            json!({ "decision": "return", "note": "مكان آخر" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let ids = |r: &Reply| -> Vec<String> {
        let mut v: Vec<String> = r
            .json
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap().to_string())
            .collect();
        v.sort();
        v
    };
    let sorted = |v: &[Uuid]| -> Vec<String> {
        let mut v: Vec<String> = v.iter().map(|x| x.to_string()).collect();
        v.sort();
        v
    };
    let r = f.get("/api/series/approvals", f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids(&r), sorted(&[a1, b1]), "her أميرات, pending");
    let row = &r.json[0];
    assert!(
        row["teacher_name"].is_string() && row["course_name"].is_string(),
        "{row}"
    );
    assert_eq!(row["can_approve"], json!(true));
    let r = f.get("/api/series/approvals?status=returned", f.s1).await;
    assert_eq!(ids(&r), sorted(&[a2]));
    let r = f
        .get(
            &format!("/api/series/approvals?status=all&course_id={p}"),
            f.s1,
        )
        .await;
    assert_eq!(ids(&r), sorted(&[a1, a2]));
    let r = f.get("/api/series/approvals", f.a).await;
    assert_eq!(ids(&r), sorted(&[a1, a3, b1]));
    let r = f.get("/api/series/approvals", f.s2).await;
    assert_eq!(ids(&r), sorted(&[a3]));
    let r = f.get("/api/series/approvals?status=all", f.t1).await;
    assert_eq!(ids(&r), sorted(&[a1, b1]), "her own");
    let r = f.get("/api/series/approvals?status=old", f.a).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "invalid_status")
    );
    let st = f.student().await;
    assert_eq!(
        f.get("/api/series/approvals", st).await.status,
        StatusCode::FORBIDDEN
    );
    clean(&f.pool).await;
}

/// A pending or returned series is not offered to students on any way into a
/// seat: the choice lists, the open-course counts, subscribe, switch, the old
/// join, a share link, the join link `/j/<code>`, staff add, approve, move.
/// Approved, it is offered at once.
#[tokio::test]
async fn t_not_offered_until_approved() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.approval_on().await;
    let y = year_text();
    let c = f.preparing("سورة مريم", &y).await;
    let waiting = f.series(c, f.t1, f.t1, 0, 9 * 60, false).await;
    let returned = f.series(c, f.t2, f.t2, 1, 9 * 60, false).await;
    let r = f
        .decide(
            returned,
            f.s1,
            json!({ "decision": "return", "note": "مكان آخر" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let ok = f.series(c, f.a, f.t3, 2, 9 * 60, false).await;
    f.open_window(c).await;
    let st = f.student().await;

    // 1. Choice lists (both addresses).
    for uri in [
        format!("/api/courses/{c}/series-choice"),
        "/api/courses/current/series-choice".to_string(),
    ] {
        let r = f.get(&uri, st).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let listed: Vec<&str> = r.json["series"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap())
            .collect();
        assert_eq!(listed, vec![ok.to_string().as_str()], "{uri}: {}", r.text);
        assert_eq!(r.json["total"], json!(1));
    }
    // 2. Open-course counts.
    let r = f.get("/api/courses/open", st).await;
    assert_eq!(r.json["courses"][0]["series_count"], json!(1), "{}", r.text);
    assert_eq!(r.json["courses"][0]["seats_free"], json!(15), "{}", r.text);
    // 3. Subscribe: the answer of a draft.
    for room in [waiting, returned] {
        let r = f
            .post(&format!("/api/series/{room}/subscribe"), json!({}), st)
            .await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    }
    // 4. The old join route and 5. a share link.
    let r = f
        .post(&format!("/api/rooms/{waiting}/join"), json!({}), st)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    let link = f
        .post(
            "/api/share-links",
            json!({ "target_type": "halaqah", "target_id": waiting }),
            f.a,
        )
        .await;
    assert!(link.status.is_success(), "{}", link.text);
    let token = link.json["token"].as_str().unwrap().to_string();
    let r = f
        .post(&format!("/api/share-links/{token}/accept"), json!({}), st)
        .await;
    assert!(!r.status.is_success(), "{}", r.text);
    assert_eq!(f.approved(waiting).await, 0);
    // 6. The join link: no seat, no entry.
    let code_raw: String = sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
        .bind(waiting)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f
        .post(&format!("/api/join/{code_raw}"), json!({}), st)
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::FORBIDDEN, "not_enrolled"),
        "{}",
        r.text
    );
    // 7. Switch from her seat.
    assert_eq!(
        f.post(&format!("/api/series/{ok}/subscribe"), json!({}), st)
            .await
            .status,
        StatusCode::CREATED
    );
    let r = f
        .post(&format!("/api/series/{waiting}/switch"), json!({}), st)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    // 8. Staff add, 9. approve, 10. move: `series_not_approved`.
    // (A مشرفة may add only a student of her scope: the admin and مشرفة
    // المنصة here.)
    let st2 = f.student().await;
    for by in [f.a, f.ps] {
        let r = f
            .post(
                &format!("/api/rooms/{waiting}/enrollments"),
                json!({ "student_id": st2.id }),
                by,
            )
            .await;
        assert_eq!(
            (r.status, code(&r)),
            (StatusCode::CONFLICT, "series_not_approved"),
            "{}",
            r.text
        );
    }
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'pending')")
        .bind(returned)
        .bind(st2.id)
        .execute(&f.pool)
        .await
        .unwrap();
    let e = f.enrollment(returned, st2).await;
    let r = f
        .put(
            &format!("/api/rooms/{returned}/enrollments/{e}/approve"),
            json!({}),
            f.a,
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "series_not_approved"),
        "{}",
        r.text
    );
    sqlx::query("DELETE FROM enrollments WHERE id = $1")
        .bind(e)
        .execute(&f.pool)
        .await
        .unwrap();
    let e = f.enrollment(ok, st).await;
    let r = f
        .post(
            &format!("/api/rooms/{ok}/enrollments/{e}/move"),
            json!({ "to_room_id": waiting }),
            f.a,
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "series_not_approved"),
        "{}",
        r.text
    );
    // Approved: offered at once.
    let r = f
        .decide(waiting, f.s1, json!({ "decision": "approve" }))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.get(&format!("/api/courses/{c}/series-choice"), st2).await;
    assert_eq!(r.json["total"], json!(2), "{}", r.text);
    let r = f
        .post(&format!("/api/series/{waiting}/subscribe"), json!({}), st2)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let r = f
        .post(&format!("/api/series/{waiting}/switch"), json!({}), st)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    clean(&f.pool).await;
}

/// Turning the setting off approves every pending and returned series at
/// once (`approved_now`, one audit row with the count); turning it on leaves
/// existing series as they are.
#[tokio::test]
async fn t_setting_off_approves_waiting() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let p = f.preparing("سورة مريم", &y).await;
    let before = f.series(p, f.t1, f.t1, 6, 9 * 60, false).await;
    let r = f
        .put(
            "/api/admin/course-settings",
            json!({ "series_approval": true }),
            f.ps,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["approved_now"], json!(0));
    assert_eq!(f.approval(before).await, None, "turning on touches nothing");
    let s1 = f.series(p, f.t1, f.t1, 0, 9 * 60, false).await;
    let s2 = f.series(p, f.t2, f.t2, 0, 9 * 60, false).await;
    f.decide(
        s2,
        f.s1,
        json!({ "decision": "return", "note": "مكان آخر" }),
    )
    .await;
    let audits = f.audit_count("series_approved_all", None).await;
    let r = f
        .put(
            "/api/admin/course-settings",
            json!({ "series_approval": false }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["approved_now"], json!(2), "{}", r.text);
    assert_eq!(r.json["series_approval"], json!(false));
    assert_eq!(f.approval(s1).await.as_deref(), Some("approved"));
    assert_eq!(f.approval(s2).await.as_deref(), Some("approved"));
    assert_eq!(f.approval(before).await, None);
    assert_eq!(f.audit_count("series_approved_all", None).await, audits + 1);
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'series_approved_all' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(details["count"], json!(2));
    let by: Option<Uuid> = sqlx::query_scalar("SELECT series_approval_by FROM rooms WHERE id = $1")
        .bind(s1)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(by, Some(f.a.id));
    // Off: unchanged value writes nothing more.
    let r = f
        .put(
            "/api/admin/course-settings",
            json!({ "series_approval": false }),
            f.a,
        )
        .await;
    assert_eq!(r.json["approved_now"], json!(0));
    clean(&f.pool).await;
}

// ------------------------------------------------------------------ overview (1.7)

/// `GET /api/supervision/series-overview`: a مشرفة sees her أميرات, the admin
/// all (or one مشرفة's), others 403; the year, its courses, each أميرة's
/// series and the gaps.
#[tokio::test]
async fn t_series_overview() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.approval_on().await;
    let y = year_text();
    let p = f.preparing("سورة مريم", &y).await;
    let q = f.preparing("سورة الحج", &y).await;
    let s_a = f.series(p, f.t1, f.t1, 0, 9 * 60, false).await;
    f.series(p, f.a, f.t1, 1, 9 * 60, false).await;
    f.series(q, f.t2, f.t2, 2, 9 * 60, true).await;
    let s_c = f.series(q, f.t3, f.t3, 3, 9 * 60, false).await;
    f.decide(
        s_c,
        f.s2,
        json!({ "decision": "return", "note": "مكان آخر" }),
    )
    .await;

    let r = f.get("/api/supervision/series-overview", f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["year"]["id"], json!(f.year_of(p).await.to_string()));
    assert_eq!(r.json["year"]["name"], json!(y));
    let courses: Vec<&str> = r.json["courses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name_ar"].as_str().unwrap())
        .collect();
    assert_eq!(courses.len(), 2);
    assert_eq!(r.json["courses"][0]["state"], json!("preparing"));
    let teachers = r.json["teachers"].as_array().unwrap();
    let ids: Vec<&str> = teachers.iter().map(|t| t["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), 2, "{}", r.text);
    assert!(
        ids.contains(&f.t1.id.to_string().as_str()) && ids.contains(&f.t2.id.to_string().as_str())
    );
    let t1 = teachers
        .iter()
        .find(|t| t["id"] == json!(f.t1.id.to_string()))
        .unwrap();
    assert_eq!(t1["courses_count"], json!(1));
    assert_eq!(t1["series"].as_array().unwrap().len(), 2);
    assert!(t1["supervisor_name"].is_string());
    let sa = t1["series"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == json!(s_a.to_string()))
        .unwrap();
    for key in [
        "course_name",
        "weekday",
        "start_minute",
        "duration_minutes",
        "approval",
        "enrolled_count",
        "max_students",
    ] {
        assert!(sa.get(key).is_some(), "{key}: {sa}");
    }
    assert_eq!(sa["approval"], json!("pending"));
    assert_eq!(sa["can_approve"], json!(true));
    assert_eq!(
        r.json["gaps"]["no_series"],
        json!([f.t2.id.to_string()]),
        "t2 has a draft only"
    );
    assert_eq!(r.json["gaps"]["pending"], json!(1));
    assert_eq!(r.json["gaps"]["returned"], json!(0));

    // The admin: one مشرفة's أميرات, or every أميرة.
    let r = f
        .get(
            &format!("/api/supervision/series-overview?supervisor_id={}", f.s2.id),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let ids: Vec<&str> = r.json["teachers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![f.t3.id.to_string().as_str()]);
    assert_eq!(r.json["gaps"]["returned"], json!(1));
    let r = f
        .get(
            &format!(
                "/api/supervision/series-overview?academic_year_id={}",
                f.year_of(p).await
            ),
            f.ps,
        )
        .await;
    let ids: Vec<&str> = r.json["teachers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    for t in [f.t1, f.t2, f.t3] {
        assert!(ids.contains(&t.id.to_string().as_str()));
    }
    // Others 403; an unknown year 404.
    let st = f.student().await;
    assert_eq!(
        f.get("/api/supervision/series-overview", f.t1).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        f.get("/api/supervision/series-overview", st).await.status,
        StatusCode::FORBIDDEN
    );
    let r = f
        .get(
            &format!(
                "/api/supervision/series-overview?academic_year_id={}",
                Uuid::new_v4()
            ),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    clean(&f.pool).await;
}

// ------------------------------------------------------------------ staff tools

/// Clone with `copy_series: false` («نسخ داخل العام»): same year, no
/// drafts; description and sort order copied; the default copies the series.
#[tokio::test]
async fn t_clone_copy_series_flag() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.set_setting("courses.parallel", json!(true)).await;
    let y = year_text();
    let src = f.open_course("سورة مريم", &y).await;
    sqlx::query("UPDATE courses SET description_ar = 'وصف', sort_order = 3 WHERE id = $1")
        .bind(src)
        .execute(&f.pool)
        .await
        .unwrap();
    f.series(src, f.a, f.t1, 0, 9 * 60, false).await;
    f.series(src, f.a, f.t2, 1, 9 * 60, false).await;
    let now = Utc::now();
    let body = |name: &str, copy: Option<bool>| {
        let mut b = json!({
            "name_ar": name,
            "registration_opens_at": now - Duration::hours(1),
            "registration_closes_at": now + Duration::days(5),
            "teaching_starts_on": today() + Duration::days(10),
            "teaching_ends_on": today() + Duration::days(60),
        });
        if let Some(c) = copy {
            b["copy_series"] = json!(c);
        }
        b
    };
    let year = f.year_of(src).await;
    let mut b = body("سورة الحج", Some(false));
    b["academic_year_id"] = json!(year);
    let r = f
        .post(&format!("/api/admin/courses/{src}/clone"), b, f.a)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["drafts"], json!(0));
    assert_eq!(r.json["academic_year_id"], json!(year.to_string()));
    assert_eq!(r.json["description_ar"], json!("وصف"));
    assert_eq!(r.json["sort_order"], json!(3));
    let inside = id_of(&r);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rooms WHERE course_id = $1")
        .bind(inside)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'course_cloned' AND target_id = $1",
    )
    .bind(inside)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(details["copy_series"], json!(false));
    let mut b = body("سورة طه", None);
    b["academic_year"] = json!(year_text());
    b["academic_year_id"] = Value::Null;
    let r = f
        .post(&format!("/api/admin/courses/{src}/clone"), b, f.a)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["drafts"], json!(2));
    clean(&f.pool).await;
}

/// The year copy: every non-archived course into the target year, dates and
/// breaks moved by whole weeks, values, description, sort order kept, series
/// as drafts; refusals; audit.
#[tokio::test]
async fn t_year_copy() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    let archived = f.open_course("سورة يس", &y).await;
    sqlx::query("UPDATE courses SET archived_at = NOW() WHERE id = $1")
        .bind(archived)
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE courses SET description_ar = 'وصف أ', description_en = 'A', sort_order = 2, default_capacity = 22, \
         attendance_certificate_percent = 80 WHERE id = $1",
    )
    .bind(a)
    .execute(&f.pool)
    .await
    .unwrap();
    let br = today() + Duration::days(20);
    sqlx::query("INSERT INTO course_breaks (course_id, starts_on, ends_on, label) VALUES ($1, $2, $3, 'عيد')")
        .bind(a)
        .bind(br)
        .bind(br + Duration::days(3))
        .execute(&f.pool)
        .await
        .unwrap();
    f.series(a, f.a, f.t1, 0, 9 * 60, false).await;
    f.series(b, f.a, f.t2, 1, 9 * 60, false).await;
    let year = f.year_of(a).await;
    // Refusals.
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/copy"),
            json!({ "academic_year_id": year }),
            f.a,
        )
        .await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "same_year"));
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/copy"),
            json!({ "name": "x", "weeks": 0 }),
            f.a,
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "invalid_value")
    );
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/copy"),
            json!({ "name": "x", "weeks": 105 }),
            f.a,
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "invalid_value")
    );
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/copy"),
            json!({}),
            f.a,
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "year_required")
    );
    let r = f
        .post(
            &format!("/api/admin/academic-years/{}/copy", Uuid::new_v4()),
            json!({ "name": "x" }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let st = f.student().await;
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/copy"),
            json!({ "name": "x" }),
            f.s1,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/copy"),
            json!({ "name": "x" }),
            st,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    // Parallel off: the two copies meet each other → refused, nothing made.
    let target = year_text();
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM courses")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/copy"),
            json!({ "name": target, "weeks": 52 }),
            f.a,
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "course_overlap"),
        "{}",
        r.text
    );
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM courses")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(before, after);
    // Parallel on: made.
    f.set_setting("courses.parallel", json!(true)).await;
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/copy"),
            json!({ "name": target, "weeks": 52 }),
            f.ps,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["year"]["name"], json!(target));
    let new_year: Uuid = r.json["year"]["id"].as_str().unwrap().parse().unwrap();
    let list = r.json["courses"].as_array().unwrap();
    assert_eq!(list.len(), 2, "the archived course is not copied");
    // Order: B (sort 0) then A (sort 2).
    assert_eq!(list[0]["name_ar"], json!("سورة الحج"));
    let ca = &list[1];
    assert_eq!(ca["name_ar"], json!("سورة الأنبياء"));
    assert_eq!(ca["academic_year_id"], json!(new_year.to_string()));
    assert_eq!(ca["academic_year"], json!(target));
    assert_eq!(ca["description_ar"], json!("وصف أ"));
    assert_eq!(ca["description_en"], json!("A"));
    assert_eq!(ca["sort_order"], json!(2));
    assert_eq!(ca["default_capacity"], json!(22));
    assert_eq!(ca["attendance_certificate_percent"], json!(80));
    assert_eq!(ca["cloned_from_id"], json!(a.to_string()));
    assert_eq!(ca["state"], json!("draft"));
    assert_eq!(ca["drafts"], json!(1));
    let src_start = today() + Duration::days(10);
    assert_eq!(
        ca["teaching_starts_on"],
        json!((src_start + Duration::days(364)).to_string())
    );
    assert_eq!(
        ca["breaks"][0]["starts_on"],
        json!((br + Duration::days(364)).to_string())
    );
    assert_eq!(ca["breaks"][0]["label"], json!("عيد"));
    let opens: DateTime<Utc> =
        sqlx::query_scalar("SELECT registration_opens_at FROM courses WHERE id = $1")
            .bind(a)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    let new_opens: DateTime<Utc> = ca["registration_opens_at"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(new_opens - opens, Duration::weeks(52));
    let drafts: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM rooms r JOIN courses c ON c.id = r.course_id \
         WHERE c.academic_year_id = $1 AND r.series_state = 'draft'",
    )
    .bind(new_year)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(drafts, 2);
    assert_eq!(
        f.audit_count("academic_year_copied", Some(new_year)).await,
        1
    );
    // Into an existing year by id: allowed (here the same target again).
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/copy"),
            json!({ "academic_year_id": new_year, "weeks": 1 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["year"]["id"], json!(new_year.to_string()));
    clean(&f.pool).await;
}

/// The year archive: finished courses archived, the rest counted as skipped.
#[tokio::test]
async fn t_year_archive() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let now = Utc::now();
    let finished = f
        .course_at(
            "سورة يس",
            &y,
            now - Duration::days(90),
            now - Duration::days(80),
            today() - Duration::days(70),
            today() - Duration::days(5),
        )
        .await;
    let running = f.open_course("سورة الحج", &y).await;
    let year = f.year_of(finished).await;
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/archive"),
            json!({}),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json, json!({ "archived": 1, "skipped": 1 }));
    let archived: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM courses WHERE archived_at IS NOT NULL")
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert_eq!(archived, vec![finished]);
    assert_eq!(f.audit_count("course_archived", Some(finished)).await, 1);
    assert_eq!(f.audit_count("course_archived", Some(running)).await, 0);
    // Again: nothing more to archive.
    let r = f
        .post(
            &format!("/api/admin/academic-years/{year}/archive"),
            json!({}),
            f.a,
        )
        .await;
    assert_eq!(r.json, json!({ "archived": 0, "skipped": 1 }));
    let r = f
        .post(
            &format!("/api/admin/academic-years/{}/archive", Uuid::new_v4()),
            json!({}),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    clean(&f.pool).await;
}

/// The year merge: refused while a student holds a seat in both; then every
/// course moves, their text follows, the year is deleted, seats follow.
#[tokio::test]
async fn t_year_merge() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    // AF-049 (D17): merging two years that each hold a مقرر needs "several".
    f.set_setting("courses.parallel", json!(true)).await;
    let (yx, yz) = (year_text(), year_text());
    let cx = f.open_course("سورة الأنبياء", &yx).await;
    let cz = f.open_course("سورة الحج", &yz).await;
    let (x, z) = (f.year_of(cx).await, f.year_of(cz).await);
    let rx = f.series(cx, f.a, f.t1, 0, 9 * 60, false).await;
    let rz = f.series(cz, f.a, f.t2, 0, 9 * 60, false).await;
    let st = f.student().await;
    assert_eq!(
        f.post(&format!("/api/series/{rx}/subscribe"), json!({}), st)
            .await
            .status,
        StatusCode::CREATED
    );
    assert_eq!(
        f.post(&format!("/api/series/{rz}/subscribe"), json!({}), st)
            .await
            .status,
        StatusCode::CREATED
    );
    let r = f
        .post(
            &format!("/api/admin/academic-years/{x}/merge"),
            json!({ "into_id": z }),
            f.a,
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "two_seats_in_year"),
        "{}",
        r.text
    );
    assert_eq!(r.json["count"], json!(1));
    let r = f
        .post(
            &format!("/api/admin/academic-years/{x}/merge"),
            json!({ "into_id": x }),
            f.a,
        )
        .await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "same_year"));
    let r = f
        .post(
            &format!("/api/admin/academic-years/{x}/merge"),
            json!({ "into_id": Uuid::new_v4() }),
            f.a,
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "year_not_found")
    );
    let r = f
        .post(
            &format!("/api/admin/academic-years/{}/merge", Uuid::new_v4()),
            json!({ "into_id": z }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    // She leaves one: the merge goes through.
    assert!(f
        .post(&format!("/api/series/{rz}/leave"), json!({}), st)
        .await
        .status
        .is_success());
    let r = f
        .post(
            &format!("/api/admin/academic-years/{x}/merge"),
            json!({ "into_id": z }),
            f.ps,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["courses_moved"], json!(1));
    assert_eq!(r.json["year"]["id"], json!(z.to_string()));
    let (yid, text): (Uuid, String) =
        sqlx::query_as("SELECT academic_year_id, academic_year FROM courses WHERE id = $1")
            .bind(cx)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!((yid, text), (z, yz.clone()));
    let gone: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM academic_years WHERE id = $1")
        .bind(x)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(gone, 0);
    let seat_year: Option<Uuid> =
        sqlx::query_scalar("SELECT academic_year_id FROM enrollments WHERE room_id = $1")
            .bind(rx)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(seat_year, Some(z));
    assert_eq!(f.audit_count("academic_year_merged", Some(z)).await, 1);
    clean(&f.pool).await;
}

/// Course totals: `teachers_total` as before with one open course; with more
/// than one, those invited to this course or with a series in it.
/// `series_pending_approval`.
#[tokio::test]
async fn t_course_totals() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.approval_on().await;
    let y = year_text();
    let p = f.preparing("سورة مريم", &y).await;
    f.series(p, f.t1, f.t1, 0, 9 * 60, false).await;
    f.series(p, f.t1, f.t1, 1, 9 * 60, false).await;
    f.series(p, f.a, f.t3, 2, 9 * 60, false).await;
    let all_teachers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'teacher'")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f.get(&format!("/api/admin/courses/{p}"), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let total = r.json["totals"]["teachers_total"].as_i64().unwrap();
    assert!(
        total >= all_teachers,
        "one open course: every أميرة ({total} vs {all_teachers})"
    );
    assert_eq!(r.json["totals"]["series_pending_approval"], json!(2));
    // A second open course: invited or teaching here.
    f.preparing("سورة الحج", &y).await;
    sqlx::query(
        "INSERT INTO course_invitations (course_id, teacher_id, first_sent_at, last_sent_at, sent_count) \
         VALUES ($1, $2, NOW(), NOW(), 1)",
    )
    .bind(p)
    .bind(f.t2.id)
    .execute(&f.pool)
    .await
    .unwrap();
    let r = f.get(&format!("/api/admin/courses/{p}"), f.a).await;
    assert_eq!(
        r.json["totals"]["teachers_total"],
        json!(3),
        "t1, t3 with series, t2 invited: {}",
        r.text
    );
    clean(&f.pool).await;
}

/// Phase R (plan M8a): a student's open course carries `earlier_year`, the
/// latest earlier year in which she held an approved seat in a course it was
/// copied from (followed back through `cloned_from_id`); null when she did
/// not, or for a course not copied; absent for staff.
#[tokio::test]
async fn t_open_courses_earlier_year() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (y_old, y_mid, y_new) = (year_text(), year_text(), year_text());
    // Last-but-one year: her seat in «سورة مريم».
    let old = f.open_course("سورة مريم", &y_old).await;
    let room = f.series(old, f.a, f.t1, 0, 600, false).await;
    let st = f.student().await;
    let r = f
        .post(&format!("/api/series/{room}/subscribe"), json!({}), st)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    // Then the course and its copy of last year end; this year's copies it.
    let mid = f.open_course("سورة مريم", &y_mid).await;
    let now = Utc::now();
    for (c, years) in [(old, 2), (mid, 1)] {
        sqlx::query(
            "UPDATE courses SET registration_opens_at = $2, registration_closes_at = $3, \
             teaching_starts_on = $4, teaching_ends_on = $5 WHERE id = $1",
        )
        .bind(c)
        .bind(now - Duration::days(365 * years + 30))
        .bind(now - Duration::days(365 * years + 20))
        .bind(today() - Duration::days(365 * years + 10))
        .bind(today() - Duration::days(365 * years - 50))
        .execute(&f.pool)
        .await
        .unwrap();
    }
    let new = f.open_course("سورة مريم", &y_new).await;
    let fresh = f.open_course("سورة يس", &y_new).await;
    for (c, from) in [(mid, old), (new, mid)] {
        sqlx::query("UPDATE courses SET cloned_from_id = $2 WHERE id = $1")
            .bind(c)
            .bind(from)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    let entry = |r: &Reply, course: Uuid| -> Value {
        r.json["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == json!(course))
            .unwrap_or_else(|| panic!("{course} not open: {}", r.text))
            .clone()
    };
    let r = f.get("/api/courses/open", st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(entry(&r, new)["earlier_year"], json!(y_old), "{}", r.text);
    assert_eq!(entry(&r, fresh)["earlier_year"], Value::Null);
    let other = f.student().await;
    let r = f.get("/api/courses/open", other).await;
    assert_eq!(entry(&r, new)["earlier_year"], Value::Null);
    let r = f.get("/api/courses/open", f.a).await;
    assert!(entry(&r, new).get("earlier_year").is_none(), "{}", r.text);
    clean(&f.pool).await;
}
