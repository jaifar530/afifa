// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-046 phase B1: several مقررات in one academic year (build notes 1.1-1.3).
//!
//! - migration 098 (the year key, years made from the texts, the year of each
//!   seat, the stop on two seats in one year), each on a database of its own
//!   migrated up to 097 and given prepared rows, then 098 run twice;
//! - the years API, a course's year by id or by text, a course moved to
//!   another year;
//! - the course settings and `courses.parallel`;
//! - `GET /api/courses/open`, the series choice per course, the tie-break of
//!   the current course;
//! - one seat per student per academic year on subscribe, switch, staff add,
//!   approve and move; the switch across courses; two requests at once;
//! - `course_id` and `course_name` on the rows, the filters, the launch e-mail.
//!
//! Courses are global, so every test holds one lock and starts by deleting
//! every course and course series (as the AF-024 suites do), and resets the
//! three course settings. Needs `TEST_DATABASE_URL`; without it the tests pass
//! without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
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
    s1: U,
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
    format!("af046-{}", &Uuid::new_v4().simple().to_string()[..10])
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
        let t1 = user(&pool, "teacher").await;
        let t2 = user(&pool, "teacher").await;
        let t3 = user(&pool, "teacher").await;
        for t in [t1, t2] {
            sqlx::query(
                "INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)",
            )
            .bind(t.id)
            .bind(s1.id)
            .execute(&pool)
            .await
            .unwrap();
        }
        let inst_x = format!("af46_{}", &Uuid::new_v4().simple().to_string()[..8]);
        sqlx::query("INSERT INTO institutions (code, name_ar, kind) VALUES ($1, $2, 'university')")
            .bind(&inst_x)
            .bind(format!("جامعة {inst_x}"))
            .execute(&pool)
            .await
            .unwrap();
        for t in [t1, t2, t3] {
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
            &[("authorization", &bearer), ("x-real-ip", "10.46.1.1")],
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
    /// text by migration 098's insert trigger); teaching from day 10 for 8
    /// weeks.
    async fn course(
        &self,
        name: &str,
        year: &str,
        opens: DateTime<Utc>,
        closes: DateTime<Utc>,
    ) -> Uuid {
        let today = Utc::now().date_naive();
        let starts = today + Duration::days(10);
        let ends = starts + Duration::days(55);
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

    /// Registration open now (since an hour, for five days).
    async fn open_course(&self, name: &str, year: &str) -> Uuid {
        let now = Utc::now();
        self.course(
            name,
            year,
            now - Duration::hours(1),
            now + Duration::days(5),
        )
        .await
    }

    async fn close_window(&self, course: Uuid) {
        let now = Utc::now();
        sqlx::query("UPDATE courses SET registration_opens_at = $2, registration_closes_at = $3 WHERE id = $1")
            .bind(course)
            .bind(now - Duration::days(3))
            .bind(now - Duration::minutes(1))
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

    /// A confirmed series of `teacher`, added by the admin.
    async fn series(&self, course: Uuid, teacher: U, weekday: i16, start: i16) -> Uuid {
        let body = json!({ "teacher_id": teacher.id, "weekday": weekday, "start_minute": start,
                           "delivery_mode": "online" });
        let r = self
            .post(&format!("/api/courses/{course}/series"), body, self.a)
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        r.json["id"].as_str().unwrap().parse().unwrap()
    }

    async fn subscribe(&self, room: Uuid, s: U) -> Reply {
        self.post(&format!("/api/series/{room}/subscribe"), json!({}), s)
            .await
    }

    async fn switch(&self, room: Uuid, s: U) -> Reply {
        self.post(&format!("/api/series/{room}/switch"), json!({}), s)
            .await
    }

    /// Her pending or approved rows over every series of the year.
    async fn seats_in_year(&self, s: U, year: Uuid) -> Vec<Uuid> {
        sqlx::query_scalar(
            "SELECT e.room_id FROM enrollments e WHERE e.student_id = $1 AND e.academic_year_id = $2 \
             AND e.status IN ('pending', 'approved')",
        )
        .bind(s.id)
        .bind(year)
        .fetch_all(&self.pool)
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

    async fn enrollment(&self, room: Uuid, s: U) -> Uuid {
        sqlx::query_scalar("SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2")
            .bind(room)
            .bind(s.id)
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
}

fn code(r: &Reply) -> &str {
    r.json["code"]
        .as_str()
        .unwrap_or_else(|| r.json["error"].as_str().unwrap_or(""))
}

fn id_of(r: &Reply) -> Uuid {
    r.json["id"].as_str().unwrap().parse().unwrap()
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

// ------------------------------------------------------------------ migration 098

/// The inputs both key functions are compared on.
const KEY_INPUTS: &[&str] = &[
    "1448",
    "١٤٤٨هـ",
    "1448 هـ",
    " 1448 ",
    "١٤٤٨ ه",
    "۱۴۴۸",
    "1447-1448",
    "١٤٤٧ - ١٤٤٨",
    "1447\u{00A0}-\u{2003}1448",
    "2026/2027",
    "AY 2026",
    "Année 2026",
    "ههه",
    "هـ1448",
    "ـــ",
    "\t1449\n",
];

/// `courses::years::key` and the SQL function `academic_year_key` agree.
#[tokio::test]
async fn t_year_key_rust_equals_sql() {
    let Some(pool) = test_pool().await else {
        return;
    };
    for input in KEY_INPUTS {
        let sql: String = sqlx::query_scalar("SELECT academic_year_key($1)")
            .bind(input)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(maqraa::courses::years::key(input), sql, "{input:?}");
    }
    assert_eq!(maqraa::courses::years::key("١٤٤٨هـ"), "1448");
    assert_eq!(maqraa::courses::years::key("١٤٤٧ - ١٤٤٨"), "1447-1448");
}

/// A database of its own, migrated up to (not including) 098.
async fn db_before_098() -> Option<(PgPool, String)> {
    let url = std::env::var("TEST_DATABASE_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())?;
    let server = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .expect("connect");
    let name = format!("af046_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {name}"))
        .execute(&server)
        .await
        .expect("create database");
    server.close().await;
    let base = url.rsplit_once('/').expect("database in the URL").0;
    let pool = PgPoolOptions::new()
        .max_connections(3)
        .connect(&format!("{base}/{name}"))
        .await
        .expect("connect");
    let mut m = sqlx::migrate!("./migrations");
    m.migrations = std::borrow::Cow::Owned(
        m.migrations
            .iter()
            .filter(|x| x.version < 98)
            .cloned()
            .collect(),
    );
    m.run(&pool).await.expect("migrations up to 097");
    Some((pool, name))
}

async fn drop_db(pool: PgPool, name: &str) {
    pool.close().await;
    let url = std::env::var("TEST_DATABASE_URL").unwrap();
    let server = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    sqlx::query(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"))
        .execute(&server)
        .await
        .unwrap();
}

const MIGRATION_098: &str = include_str!("../migrations/098_academic_years.sql");

/// Rows as an older server left them: users, courses with a year text, a
/// series per course, seats.
async fn old_user(pool: &PgPool, role: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (id, name, email, password_hash, role) VALUES (gen_random_uuid(), 'u', $1, 'x', $2::user_role) \
         RETURNING id",
    )
    .bind(unique_email(role))
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn old_course(pool: &PgPool, year: &str, created_days_ago: i64) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on, created_at) \
         VALUES ('مقرر', $1, NOW(), NOW() + interval '5 days', CURRENT_DATE + 10, CURRENT_DATE + 60, \
         NOW() - make_interval(days => $2::int)) RETURNING id",
    )
    .bind(year)
    .bind(created_days_ago as i32)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn old_series(pool: &PgPool, course: Uuid, teacher: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO rooms (id, name, teacher_id, max_students, course_id, series_state, series_weekday, \
         series_start_minute, series_duration_minutes) \
         VALUES (gen_random_uuid(), 'سلسلة', $1, 15, $2, 'confirmed', 6, 1200, 60) RETURNING id",
    )
    .bind(teacher)
    .bind(course)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn old_seat(pool: &PgPool, room: Uuid, student: Uuid) {
    sqlx::query(
        "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
    )
    .bind(room)
    .bind(student)
    .execute(pool)
    .await
    .unwrap();
}

/// 098 on a database with courses «1448» (oldest), «١٤٤٨هـ» (one year with
/// it) and «1449» (another), run twice: two years, named after the oldest
/// text; every course and seat carries its year; a free halaqah's seat has
/// none; the index refuses a second seat in a year; the insert trigger gives
/// a course written with the text only its year.
#[tokio::test]
async fn t_migration_098_makes_years_and_runs_twice() {
    let Some((pool, name)) = db_before_098().await else {
        return;
    };
    let teacher = old_user(&pool, "teacher").await;
    let student = old_user(&pool, "student").await;
    let c1 = old_course(&pool, "1448", 30).await;
    let c2 = old_course(&pool, "١٤٤٨هـ", 10).await;
    let c3 = old_course(&pool, "1449", 5).await;
    let r1 = old_series(&pool, c1, teacher).await;
    let r2 = old_series(&pool, c2, teacher).await;
    let r3 = old_series(&pool, c3, teacher).await;
    let free: Uuid = sqlx::query_scalar(
        "INSERT INTO rooms (id, name, teacher_id, max_students) VALUES (gen_random_uuid(), 'حرة', $1, 10) RETURNING id",
    )
    .bind(teacher)
    .fetch_one(&pool)
    .await
    .unwrap();
    old_seat(&pool, r1, student).await;
    old_seat(&pool, r3, student).await;
    old_seat(&pool, free, student).await;

    sqlx::raw_sql(MIGRATION_098)
        .execute(&pool)
        .await
        .expect("first run");
    sqlx::raw_sql(MIGRATION_098)
        .execute(&pool)
        .await
        .expect("second run");

    let years: Vec<(String, String)> =
        sqlx::query_as("SELECT name, name_key FROM academic_years ORDER BY name_key")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        years,
        vec![
            ("1448".into(), "1448".into()),
            ("1449".into(), "1449".into())
        ]
    );
    let year = |c: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>("SELECT academic_year_id FROM courses WHERE id = $1")
                .bind(c)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    let (y1, y2, y3) = (year(c1).await, year(c2).await, year(c3).await);
    assert_eq!(y1, y2, "«1448» and «١٤٤٨هـ» are one year");
    assert_ne!(y1, y3);
    let nullable: String = sqlx::query_scalar(
        "SELECT is_nullable FROM information_schema.columns WHERE table_name = 'courses' AND column_name = 'academic_year_id'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(nullable, "NO");
    let seat_year = |room: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Option<Uuid>>(
                "SELECT academic_year_id FROM enrollments WHERE room_id = $1 AND student_id = $2",
            )
            .bind(room)
            .bind(student)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(seat_year(r1).await, Some(y1));
    assert_eq!(seat_year(r3).await, Some(y3));
    assert_eq!(seat_year(free).await, None, "a free halaqah has no year");

    // The index: a second seat in year 1448 (series of «١٤٤٨هـ») is refused.
    let err = sqlx::query(
        "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'pending')",
    )
    .bind(r2)
    .bind(student)
    .execute(&pool)
    .await
    .unwrap_err();
    assert!(maqraa::courses::years::is_one_seat_violation(&err), "{err}");
    // A rejected row does not count.
    sqlx::query(
        "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'rejected')",
    )
    .bind(r2)
    .bind(student)
    .execute(&pool)
    .await
    .unwrap();

    // The insert trigger: «1449 هـ» finds year 1449; «1450» makes one.
    let c4 = old_course(&pool, "1449 هـ", 0).await;
    assert_eq!(year(c4).await, y3);
    let c5 = old_course(&pool, "1450", 0).await;
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM academic_years")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 3);
    let y5 = year(c5).await;
    // A course moved to another year carries its seats along (trigger on
    // courses); a series moved to another course too (075's follow trigger
    // fires ours).
    sqlx::query("UPDATE courses SET academic_year_id = $2 WHERE id = $1")
        .bind(c3)
        .bind(y5)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(seat_year(r3).await, Some(y5));
    sqlx::query("UPDATE rooms SET course_id = $2 WHERE id = $1")
        .bind(r3)
        .bind(c4)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(seat_year(r3).await, Some(y3));
    drop_db(pool, &name).await;
}

/// 098 stops, deleting nothing, when a student holds two seats in one year
/// (here in «1448» and «١٤٤٨هـ», the same key); the message names the count
/// and the pre-check query.
#[tokio::test]
async fn t_migration_098_stops_on_two_seats_in_a_year() {
    let Some((pool, name)) = db_before_098().await else {
        return;
    };
    let teacher = old_user(&pool, "teacher").await;
    let student = old_user(&pool, "student").await;
    let c1 = old_course(&pool, "1448", 30).await;
    let c2 = old_course(&pool, "١٤٤٨هـ", 10).await;
    let r1 = old_series(&pool, c1, teacher).await;
    let r2 = old_series(&pool, c2, teacher).await;
    old_seat(&pool, r1, student).await;
    old_seat(&pool, r2, student).await;
    let err = sqlx::raw_sql(MIGRATION_098)
        .execute(&pool)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("AF-046: 1 student(s) hold two pending or approved seats"),
        "{err}"
    );
    assert!(
        err.contains("SELECT e.student_id, c.academic_year, COUNT(*) FROM enrollments e"),
        "{err}"
    );
    let seats: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM enrollments")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(seats, 2, "nothing deleted");
    let table: Option<String> = sqlx::query_scalar("SELECT to_regclass('academic_years')::text")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(table, None, "the whole migration rolled back");
    // Staff decide: one seat goes, and 098 then runs (twice).
    sqlx::query("DELETE FROM enrollments WHERE room_id = $1")
        .bind(r2)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(MIGRATION_098)
        .execute(&pool)
        .await
        .expect("after the fix");
    sqlx::raw_sql(MIGRATION_098)
        .execute(&pool)
        .await
        .expect("again");
    drop_db(pool, &name).await;
}

// ------------------------------------------------------------------ years

/// The years API: list (newest first, figures), create (`409 year_exists` on
/// a key that exists, `400 invalid_name`), rename (texts follow, key clash
/// refused); مشرفة المنصة too; a teacher is refused.
#[tokio::test]
async fn t_years_api() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let tag = &Uuid::new_v4().simple().to_string()[..6];
    let older = format!("{tag}-1447");
    let newer = format!("{tag}-1448");
    let r = f
        .post("/api/admin/academic-years", json!({ "name": older }), f.a)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let y_old = id_of(&r);
    assert_eq!(r.json["name"], json!(older));
    let r = f
        .post(
            "/api/admin/academic-years",
            json!({ "name": format!(" {newer} ") }),
            f.ps,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let y_new = id_of(&r);
    assert_eq!(r.json["name"], json!(newer), "trimmed");
    // Same key, other spelling: refused with the id.
    let arabic = format!("{tag}-١٤٤٨ هـ");
    let r = f
        .post("/api/admin/academic-years", json!({ "name": arabic }), f.a)
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "year_exists");
    assert_eq!(r.json["id"], json!(y_new.to_string()));
    for bad in [
        json!({}),
        json!({ "name": "" }),
        json!({ "name": "x".repeat(41) }),
        json!({ "name": "a\u{202E}b" }),
    ] {
        let r = f.post("/api/admin/academic-years", bad.clone(), f.a).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad} {}", r.text);
    }
    let r = f.get("/api/admin/academic-years", f.t1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = f
        .post("/api/admin/academic-years", json!({ "name": "x" }), f.s1)
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    // A course in the newer year, with a seat.
    let c = f.open_course("سورة مريم", &newer).await;
    assert_eq!(f.year_of(c).await, y_new);
    let room = f.series(c, f.t1, 6, 20 * 60).await;
    let st = f.student().await;
    assert_eq!(f.subscribe(room, st).await.status, StatusCode::CREATED);
    let r = f.get("/api/admin/academic-years", f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let list = r.json.as_array().unwrap();
    let pos = |id: Uuid| {
        list.iter()
            .position(|y| y["id"] == json!(id.to_string()))
            .unwrap()
    };
    assert!(pos(y_new) < pos(y_old), "newest first: {}", r.text);
    let row = &list[pos(y_new)];
    assert_eq!(row["courses_count"], json!(1));
    assert_eq!(row["series_count"], json!(1));
    assert_eq!(row["enrolled_count"], json!(1));
    assert!(row["created_at"].is_string());

    // Rename: the course text follows; the year's own key in another
    // spelling is fine; another year's key is refused.
    let renamed = format!("{tag}-١٤٤٨");
    let r = f
        .put(
            &format!("/api/admin/academic-years/{y_new}"),
            json!({ "name": renamed }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.get(&format!("/api/admin/courses/{c}"), f.a).await;
    assert_eq!(r.json["academic_year"], json!(renamed));
    assert_eq!(r.json["academic_year_id"], json!(y_new.to_string()));
    let r = f
        .put(
            &format!("/api/admin/academic-years/{y_new}"),
            json!({ "name": older }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(code(&r), "year_exists");
    assert_eq!(r.json["id"], json!(y_old.to_string()));
    let r = f
        .put(
            &format!("/api/admin/academic-years/{}", Uuid::new_v4()),
            json!({ "name": "nothing-here" }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    clean(&f.pool).await;
}

fn course_body(name: &str, opens: DateTime<Utc>) -> Value {
    let starts = (opens + Duration::days(14)).date_naive();
    json!({
        "name_ar": name,
        "registration_opens_at": opens,
        "registration_closes_at": opens + Duration::days(7),
        "teaching_starts_on": starts,
        "teaching_ends_on": starts + Duration::days(60),
    })
}

/// A course names its year by id or by text (matched by key, a new year only
/// when none matches); neither → `400 year_required`; an unknown id → `400
/// year_not_found`; the answer carries `academic_year_id` and the text is the
/// year's name. Clone takes the year the same way.
#[tokio::test]
async fn t_course_year_by_id_or_text() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    f.set_setting("courses.parallel", json!(true)).await;
    let tag = &Uuid::new_v4().simple().to_string()[..6];
    let r = f
        .post(
            "/api/admin/academic-years",
            json!({ "name": format!("{tag}-1448") }),
            f.a,
        )
        .await;
    let y = id_of(&r);
    let opens = Utc::now() + Duration::days(30);

    let mut b = course_body("سورة مريم", opens);
    b["academic_year_id"] = json!(y);
    let r = f.post("/api/admin/courses", b, f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["academic_year_id"], json!(y.to_string()));
    assert_eq!(r.json["academic_year"], json!(format!("{tag}-1448")));
    let c1 = id_of(&r);

    // The old client: text in another spelling of the same key.
    let mut b = course_body("سورة الحج", opens);
    b["academic_year"] = json!(format!("{tag}-١٤٤٨هـ"));
    let r = f.post("/api/admin/courses", b, f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(
        r.json["academic_year_id"],
        json!(y.to_string()),
        "matched by key"
    );
    assert_eq!(
        r.json["academic_year"],
        json!(format!("{tag}-1448")),
        "the year's name"
    );

    // A text that matches nothing makes a year.
    let mut b = course_body("سورة الأنبياء", opens);
    b["academic_year"] = json!(format!("{tag}-1449"));
    let r = f.post("/api/admin/courses", b, f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let y2: Uuid = r.json["academic_year_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_ne!(y2, y);

    let r = f
        .post("/api/admin/courses", course_body("بلا عام", opens), f.a)
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(code(&r), "year_required");
    let mut b = course_body("عام مجهول", opens);
    b["academic_year_id"] = json!(Uuid::new_v4());
    let r = f.post("/api/admin/courses", b, f.a).await;
    assert_eq!(code(&r), "year_not_found", "{}", r.text);

    // Update by id: the text follows.
    let r = f
        .put(
            &format!("/api/admin/courses/{c1}"),
            json!({ "academic_year_id": y2 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["academic_year"], json!(format!("{tag}-1449")));
    // Update by text.
    let r = f
        .put(
            &format!("/api/admin/courses/{c1}"),
            json!({ "academic_year": format!("{tag}-1448") }),
            f.a,
        )
        .await;
    assert_eq!(
        r.json["academic_year_id"],
        json!(y.to_string()),
        "{}",
        r.text
    );

    // Clone: by id; without a year refused.
    let mut b = course_body("سورة مريم ٢", opens + Duration::days(400));
    let r = f
        .post(&format!("/api/admin/courses/{c1}/clone"), b.clone(), f.a)
        .await;
    assert_eq!(code(&r), "year_required", "{}", r.text);
    b["academic_year_id"] = json!(y2);
    let r = f
        .post(&format!("/api/admin/courses/{c1}/clone"), b, f.a)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["academic_year_id"], json!(y2.to_string()));
    clean(&f.pool).await;
}

/// Moving a course to another year that would give a student two seats in
/// one year: `409 two_seats_in_year` with `count`; nothing changes. Without
/// such a student the move goes through and the seats follow.
#[tokio::test]
async fn t_course_move_to_year_refused_on_two_seats() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    // Both courses run in the same weeks (an update checks the overlap).
    f.set_setting("courses.parallel", json!(true)).await;
    let (ya, yb) = (year_text(), year_text());
    let a = f.open_course("سورة مريم", &ya).await;
    let b = f.open_course("سورة الحج", &yb).await;
    let ra = f.series(a, f.t1, 6, 20 * 60).await;
    let rb = f.series(b, f.t2, 1, 18 * 60).await;
    let (s1, s2, s3) = (f.student().await, f.student().await, f.student().await);
    for s in [s1, s2] {
        assert_eq!(f.subscribe(ra, s).await.status, StatusCode::CREATED);
        assert_eq!(
            f.subscribe(rb, s).await.status,
            StatusCode::CREATED,
            "two years: both seats"
        );
    }
    assert_eq!(f.subscribe(rb, s3).await.status, StatusCode::CREATED);
    let year_b = f.year_of(b).await;
    let r = f
        .put(
            &format!("/api/admin/courses/{a}"),
            json!({ "academic_year_id": year_b }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "two_seats_in_year");
    assert_eq!(r.json["count"], json!(2));
    assert_ne!(f.year_of(a).await, year_b);
    // Free one student's seats in A: still one.
    for s in [s1, s2] {
        sqlx::query("DELETE FROM enrollments WHERE room_id = $1 AND student_id = $2")
            .bind(ra)
            .bind(s.id)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    let s4 = f.student().await;
    assert_eq!(f.subscribe(ra, s4).await.status, StatusCode::CREATED);
    let r = f
        .put(
            &format!("/api/admin/courses/{a}"),
            json!({ "academic_year": yb }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.year_of(a).await, year_b);
    assert_eq!(
        f.seats_in_year(s4, year_b).await,
        vec![ra],
        "her seat follows the course"
    );
    clean(&f.pool).await;
}

// ------------------------------------------------------------------ settings

/// The course settings: defaults; the super admin changes all three (one
/// audit row per changed key); مشرفة المنصة changes the limit and the
/// approval but a body touching `parallel_courses` is refused whole; bad
/// values `400 invalid_setting` with `field`; others refused.
#[tokio::test]
async fn t_course_settings() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let uri = "/api/admin/course-settings";
    let r = f.get(uri, f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        r.json,
        json!({ "parallel_courses": false, "teacher_course_limit": 1, "series_approval": false, "can_change_parallel": true })
    );
    let r = f.get(uri, f.ps).await;
    assert_eq!(r.json["can_change_parallel"], json!(false), "{}", r.text);
    for u in [f.s1, f.t1] {
        assert_eq!(f.get(uri, u).await.status, StatusCode::FORBIDDEN);
        assert_eq!(
            f.put(uri, json!({ "teacher_course_limit": 2 }), u)
                .await
                .status,
            StatusCode::FORBIDDEN
        );
    }
    let audits = |key: &'static str| {
        let pool = f.pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM audit_log WHERE action = 'setting_changed' AND target_label = $1 \
                 AND at > NOW() - interval '5 minutes'",
            )
            .bind(key)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let before = (
        audits("courses.parallel").await,
        audits("courses.teacher_course_limit").await,
    );

    // Platform staff: parallel refused whole (the limit is not written either).
    let r = f
        .put(
            uri,
            json!({ "parallel_courses": true, "teacher_course_limit": 3 }),
            f.ps,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "app_settings_required");
    assert_eq!(f.get(uri, f.a).await.json["teacher_course_limit"], json!(1));
    let r = f
        .put(
            uri,
            json!({ "teacher_course_limit": 3, "series_approval": true }),
            f.ps,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["teacher_course_limit"], json!(3));
    assert_eq!(r.json["series_approval"], json!(true));
    assert_eq!(r.json["approved_now"], json!(0));

    for (body, field) in [
        (json!({ "teacher_course_limit": 0 }), "teacher_course_limit"),
        (
            json!({ "teacher_course_limit": 11 }),
            "teacher_course_limit",
        ),
        (
            json!({ "teacher_course_limit": "2" }),
            "teacher_course_limit",
        ),
        (json!({ "parallel_courses": "on" }), "parallel_courses"),
        (json!({ "series_approval": 1 }), "series_approval"),
    ] {
        let r = f.put(uri, body.clone(), f.a).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(code(&r), "invalid_setting");
        assert_eq!(r.json["field"], json!(field));
    }

    // The super admin: parallel on; an unchanged value writes no audit row.
    let r = f.put(uri, json!({ "parallel_courses": true, "teacher_course_limit": 3, "series_approval": false }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["parallel_courses"], json!(true));
    assert_eq!(audits("courses.parallel").await, before.0 + 1);
    assert_eq!(
        audits("courses.teacher_course_limit").await,
        before.1 + 1,
        "3 again: no second row"
    );
    let row: Value = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'setting_changed' AND target_label = 'courses.parallel' \
         ORDER BY at DESC LIMIT 1",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        json!({ "key": "courses.parallel", "from": false, "to": true })
    );
    clean(&f.pool).await;
}

/// `courses.parallel` off: a second course whose period meets another's is
/// refused (`course_overlap`), as today; on: accepted (create, update,
/// clone, unarchive and calendar change share the check).
#[tokio::test]
async fn t_parallel_switch_skips_overlap() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let opens = Utc::now() + Duration::days(30);
    let mut b = course_body("سورة مريم", opens);
    b["academic_year"] = json!(y);
    let r = f.post("/api/admin/courses", b.clone(), f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let first = id_of(&r);
    b["name_ar"] = json!("سورة الحج");
    let r = f.post("/api/admin/courses", b.clone(), f.a).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "course_overlap");
    let mut clone = b.clone();
    clone["name_ar"] = json!("سورة الكهف");
    let r = f
        .post(
            &format!("/api/admin/courses/{first}/clone"),
            clone.clone(),
            f.a,
        )
        .await;
    assert_eq!(code(&r), "course_overlap", "{}", r.text);

    let r = f
        .put(
            "/api/admin/course-settings",
            json!({ "parallel_courses": true }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.post("/api/admin/courses", b.clone(), f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let second = id_of(&r);
    assert_eq!(f.year_of(second).await, f.year_of(first).await);
    let r = f
        .post(&format!("/api/admin/courses/{first}/clone"), clone, f.a)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let cloned = id_of(&r);
    let r = f
        .put(
            &format!("/api/admin/courses/{second}"),
            json!({ "registration_opens_at": opens + Duration::days(1) }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // AF-049 (D19): "one" is refused while a year holds two, so the second
    // course and the copy move to years of their own first (their periods
    // still meet the first course's).
    for c in [second, cloned] {
        let r = f
            .put(
                &format!("/api/admin/courses/{c}"),
                json!({ "academic_year": year_text() }),
                f.a,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }

    // Off again: the update of a course that meets another is refused.
    let r = f
        .put(
            "/api/admin/course-settings",
            json!({ "parallel_courses": false }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let r = f
        .put(
            &format!("/api/admin/courses/{second}"),
            json!({ "registration_opens_at": opens }),
            f.a,
        )
        .await;
    assert_eq!(code(&r), "course_overlap", "{}", r.text);
    clean(&f.pool).await;
}

// ------------------------------------------------------------------ open courses and choice

/// `GET /api/courses/open`: the open courses (published, not archived, not
/// finished) in order (opening, then name); the top-level settings; for a
/// student her seat and her seat in another course of the year; for an
/// أميرة her number of series. A draft, an archived and a finished course
/// are left out. `/api/courses/current` is the first (tie-break by name).
#[tokio::test]
async fn t_open_courses() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let now = Utc::now();
    let opens = now - Duration::hours(1);
    let closes = now + Duration::days(5);
    // Same opening instant: ordered by the Arabic name.
    let hajj = f.course("سورة الحج", &y, opens, closes).await;
    let anbiya = f.course("سورة الأنبياء", &y, opens, closes).await;
    let maryam = f
        .course("سورة مريم", &y, opens + Duration::minutes(1), closes)
        .await;
    let later = f
        .course(
            "سورة الكهف",
            &year_text(),
            now + Duration::days(20),
            now + Duration::days(25),
        )
        .await;
    let draft = f.course("مسودة", &y, opens, closes).await;
    sqlx::query("UPDATE courses SET published_at = NULL WHERE id = $1")
        .bind(draft)
        .execute(&f.pool)
        .await
        .unwrap();
    let archived = f.course("مؤرشف", &y, opens, closes).await;
    sqlx::query("UPDATE courses SET archived_at = NOW() WHERE id = $1")
        .bind(archived)
        .execute(&f.pool)
        .await
        .unwrap();
    let finished = f
        .course(
            "منتهٍ",
            &y,
            now - Duration::days(90),
            now - Duration::days(80),
        )
        .await;
    sqlx::query("UPDATE courses SET teaching_starts_on = CURRENT_DATE - 70, teaching_ends_on = CURRENT_DATE - 3 WHERE id = $1")
        .bind(finished)
        .execute(&f.pool)
        .await
        .unwrap();

    let r_h = f.series(hajj, f.t1, 6, 20 * 60).await;
    f.series(hajj, f.t1, 0, 18 * 60).await;
    f.series(anbiya, f.t2, 2, 17 * 60).await;
    let st = f.student().await;
    assert_eq!(f.subscribe(r_h, st).await.status, StatusCode::CREATED);

    let r = f.get("/api/courses/open", st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let ids: Vec<String> = r.json["courses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        ids,
        [anbiya, hajj, maryam, later]
            .map(|c| c.to_string())
            .to_vec(),
        "{}",
        r.text
    );
    assert_eq!(r.json["parallel_courses"], json!(false));
    assert_eq!(r.json["teacher_course_limit"], json!(1));
    assert_eq!(r.json["series_approval"], json!(false));
    assert!(r.json["now"].is_string());
    let by = |id: Uuid| {
        r.json["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == json!(id.to_string()))
            .unwrap()
            .clone()
    };
    let h = by(hajj);
    for k in [
        "name_ar",
        "name_en",
        "description_ar",
        "description_en",
        "academic_year_id",
        "academic_year",
        "state",
        "registration_opens_at",
        "registration_closes_at",
        "teaching_starts_on",
        "teaching_ends_on",
        "last_day_to_add",
        "teacher_add_closed",
        "series_count",
        "seats_free",
        "timezone",
        "default_duration_minutes",
        "my_seat",
        "year_seat",
    ] {
        assert!(h.get(k).is_some(), "{k} missing: {h}");
    }
    assert!(
        h.get("my_series_count").is_none(),
        "students get no series count"
    );
    assert_eq!(h["description_ar"], Value::Null);
    assert_eq!(h["state"], json!("registration"));
    assert_eq!(h["series_count"], json!(2));
    assert_eq!(h["seats_free"], json!(29));
    assert_eq!(h["my_seat"]["room_id"], json!(r_h.to_string()));
    assert_eq!(h["my_seat"]["status"], json!("approved"));
    assert_eq!(h["year_seat"], Value::Null);
    let a = by(anbiya);
    assert_eq!(a["my_seat"], Value::Null);
    assert_eq!(a["year_seat"]["course_id"], json!(hajj.to_string()));
    assert_eq!(a["year_seat"]["course_name"], json!("سورة الحج"));
    assert_eq!(a["year_seat"]["room_id"], json!(r_h.to_string()));
    assert_eq!(a["year_seat"]["status"], json!("approved"));
    assert!(a["year_seat"]["room_name"].is_string());
    assert_eq!(by(later)["year_seat"], Value::Null, "another year");
    assert_eq!(by(later)["state"], json!("preparing"));

    // The أميرة: her series per course; no seat keys.
    let r = f.get("/api/courses/open", f.t1).await;
    let c = r.json["courses"].as_array().unwrap();
    let mine = |id: Uuid| {
        c.iter()
            .find(|x| x["id"] == json!(id.to_string()))
            .unwrap()
            .clone()
    };
    assert_eq!(mine(hajj)["my_series_count"], json!(2));
    assert_eq!(mine(anbiya)["my_series_count"], json!(0));
    assert!(mine(hajj).get("my_seat").is_none());
    // The admin: neither.
    let r = f.get("/api/courses/open", f.a).await;
    assert!(
        r.json["courses"][0].get("my_series_count").is_none()
            && r.json["courses"][0].get("my_seat").is_none()
    );

    // The current course: the first open one (same instant: by name).
    let r = f.get("/api/courses/current", st).await;
    assert_eq!(
        r.json["course"]["id"],
        json!(anbiya.to_string()),
        "{}",
        r.text
    );
    assert_eq!(
        r.json["course"]["academic_year_id"],
        json!(f.year_of(anbiya).await.to_string())
    );
    clean(&f.pool).await;
}

/// The series choice per course: `GET /api/courses/{id}/series-choice` (404
/// for a course not open); `other_seat` and `can_move_here`; the old address
/// answers the course of her seat by default and takes `course_id`.
#[tokio::test]
async fn t_series_choice_per_course() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    let ra = f.series(a, f.t1, 6, 20 * 60).await;
    let rb = f.series(b, f.t2, 1, 18 * 60).await;
    let st = f.student().await;

    // No seat yet: the old address answers the first open course.
    let r = f.get("/api/courses/current/series-choice", st).await;
    assert_eq!(r.json["course"]["id"], json!(a.to_string()), "{}", r.text);
    assert_eq!(r.json["other_seat"], Value::Null);
    assert_eq!(r.json["can_move_here"], json!(false));
    assert_eq!(r.json["can_subscribe"], json!(true));

    assert_eq!(f.subscribe(rb, st).await.status, StatusCode::CREATED);
    // Default: the course of her seat.
    let r = f.get("/api/courses/current/series-choice", st).await;
    assert_eq!(r.json["course"]["id"], json!(b.to_string()), "{}", r.text);
    assert_eq!(r.json["mine"]["id"], json!(rb.to_string()));
    let r = f
        .get(
            &format!("/api/courses/current/series-choice?course_id={a}"),
            st,
        )
        .await;
    assert_eq!(r.json["course"]["id"], json!(a.to_string()), "{}", r.text);
    let r = f.get(&format!("/api/courses/{a}/series-choice"), st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["course"]["id"], json!(a.to_string()));
    assert_eq!(r.json["mine"], Value::Null);
    assert_eq!(r.json["other_seat"]["course_id"], json!(b.to_string()));
    assert_eq!(r.json["other_seat"]["room_id"], json!(rb.to_string()));
    assert_eq!(r.json["other_seat"]["course_name"], json!("سورة الحج"));
    assert_eq!(r.json["can_move_here"], json!(true));
    assert_eq!(r.json["can_subscribe"], json!(false), "one seat a year");
    assert_eq!(r.json["series"].as_array().unwrap().len(), 1);
    assert_eq!(r.json["series"][0]["id"], json!(ra.to_string()));
    // Her own course: no other seat.
    let r = f.get(&format!("/api/courses/{b}/series-choice"), st).await;
    assert_eq!(r.json["other_seat"], Value::Null);
    assert_eq!(r.json["can_switch"], json!(true));
    // Her course's window closed: she may not move to A herself.
    f.close_window(b).await;
    let r = f.get(&format!("/api/courses/{a}/series-choice"), st).await;
    assert_eq!(r.json["can_move_here"], json!(false));
    assert!(r.json["other_seat"].is_object());

    // Not open: 404 (draft, unknown).
    let draft = f.open_course("مسودة", &y).await;
    sqlx::query("UPDATE courses SET published_at = NULL WHERE id = $1")
        .bind(draft)
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(
        f.get(&format!("/api/courses/{draft}/series-choice"), st)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        f.get(
            &format!("/api/courses/{}/series-choice", Uuid::new_v4()),
            st
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        f.get(
            &format!("/api/courses/current/series-choice?course_id={draft}"),
            st
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    // Filters still checked.
    assert_eq!(
        f.get(&format!("/api/courses/{a}/series-choice?band=night"), st)
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    clean(&f.pool).await;
}

// ------------------------------------------------------------------ one seat per year

fn assert_other_course(r: &Reply, room: Uuid, course: Uuid, course_name: &str) {
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(r), "already_in_other_course", "{}", r.text);
    assert_eq!(r.json["room_id"], json!(room.to_string()), "{}", r.text);
    assert_eq!(r.json["course_id"], json!(course.to_string()));
    assert_eq!(r.json["course_name"], json!(course_name));
    assert!(r.json["room_name"].is_string());
}

/// Subscribe: refused in a second course of the year with her seat; a seat in
/// another year's course is allowed beside it.
#[tokio::test]
async fn t_seat_rule_subscribe_and_other_year() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    let next = f.open_course("سورة مريم", &year_text()).await;
    let ra = f.series(a, f.t1, 6, 20 * 60).await;
    let rb = f.series(b, f.t2, 1, 18 * 60).await;
    let rn = f.series(next, f.t3, 2, 9 * 60).await;
    let st = f.student().await;
    assert_eq!(f.subscribe(ra, st).await.status, StatusCode::CREATED);
    let r = f.subscribe(rb, st).await;
    assert_other_course(&r, ra, a, "سورة الأنبياء");
    assert!(r.json["message"].is_string());
    assert_eq!(f.approved(rb).await, 0);
    let r = f.subscribe(rn, st).await;
    assert_eq!(r.status, StatusCode::CREATED, "another year: {}", r.text);
    assert_eq!(f.seats_in_year(st, f.year_of(a).await).await, vec![ra]);
    clean(&f.pool).await;
}

/// Staff add (admin, مشرفة in scope): refused with her seat. Approve: the
/// state cannot arise (the index refuses a pending row beside her seat); a
/// pending row of hers in another year is approved.
#[tokio::test]
async fn t_seat_rule_staff_add_and_approve() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    let ra = f.series(a, f.t2, 6, 20 * 60).await;
    let rb = f.series(b, f.t1, 1, 18 * 60).await;
    let st = f.student().await;
    assert_eq!(f.subscribe(ra, st).await.status, StatusCode::CREATED);
    for by in [f.a, f.s1] {
        let r = f
            .post(
                &format!("/api/rooms/{rb}/enrollments"),
                json!({ "student_id": st.id }),
                by,
            )
            .await;
        assert_other_course(&r, ra, a, "سورة الأنبياء");
    }
    assert_eq!(f.approved(rb).await, 0);
    // The backstop: a pending row beside her seat cannot be written.
    let err = sqlx::query(
        "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'pending')",
    )
    .bind(rb)
    .bind(st.id)
    .execute(&f.pool)
    .await
    .unwrap_err();
    assert!(maqraa::courses::years::is_one_seat_violation(&err), "{err}");
    // A pending row in another year's course is approved beside her seat.
    let next = f.open_course("سورة مريم", &year_text()).await;
    let rn = f.series(next, f.t1, 2, 9 * 60).await;
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'pending')")
        .bind(rn)
        .bind(st.id)
        .execute(&f.pool)
        .await
        .unwrap();
    let e = f.enrollment(rn, st).await;
    let r = f
        .put(
            &format!("/api/rooms/{rn}/enrollments/{e}/approve"),
            json!({}),
            f.a,
        )
        .await;
    assert!(r.status.is_success(), "{}", r.text);
    assert_eq!(f.approved(rn).await, 1);
    clean(&f.pool).await;
}

/// The staff move across courses of one year: allowed, old seat freed,
/// `course_changed: true`; within one course `false`. A move into a course of
/// the year where she holds another seat (not the moved one) is refused.
#[tokio::test]
async fn t_seat_rule_move() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    let ra = f.series(a, f.t2, 6, 20 * 60).await;
    let ra2 = f.series(a, f.t2, 0, 20 * 60).await;
    let rb = f.series(b, f.t1, 1, 18 * 60).await;
    let st = f.student().await;
    assert_eq!(f.subscribe(ra, st).await.status, StatusCode::CREATED);
    let e = f.enrollment(ra, st).await;
    let r = f
        .post(
            &format!("/api/rooms/{ra}/enrollments/{e}/move"),
            json!({ "to_room_id": ra2 }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["course_changed"], json!(false));
    let e = f.enrollment(ra2, st).await;
    let r = f
        .post(
            &format!("/api/rooms/{ra2}/enrollments/{e}/move"),
            json!({ "to_room_id": rb }),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["course_changed"], json!(true));
    assert_eq!(
        f.seats_in_year(st, f.year_of(a).await).await,
        vec![rb],
        "old seat freed"
    );

    // A second student with a seat in B and one in a free halaqah: moving the
    // free one into A gives two seats in the year: refused.
    let st2 = f.student().await;
    assert_eq!(f.subscribe(rb, st2).await.status, StatusCode::CREATED);
    let free: Uuid = sqlx::query_scalar(
        "INSERT INTO rooms (id, name, teacher_id, max_students, is_public, enrollment_open) \
         VALUES (gen_random_uuid(), 'حلقة حرة', $1, 10, true, true) RETURNING id",
    )
    .bind(f.t1.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
    )
    .bind(free)
    .bind(st2.id)
    .execute(&f.pool)
    .await
    .unwrap();
    let e = f.enrollment(free, st2).await;
    let r = f
        .post(
            &format!("/api/rooms/{free}/enrollments/{e}/move"),
            json!({ "to_room_id": ra }),
            f.a,
        )
        .await;
    assert_other_course(&r, rb, b, "سورة الحج");
    sqlx::query("DELETE FROM rooms WHERE id = $1")
        .bind(free)
        .execute(&f.pool)
        .await
        .unwrap();
    clean(&f.pool).await;
}

/// The switch across the courses of one year: both windows open → one step,
/// old seat freed, counted as a seat change; a full target leaves her where
/// she was; her course's window closed → `registration_closed`; with no seat
/// in the year → `not_in_series` as before.
#[tokio::test]
async fn t_cross_course_switch() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    let ra = f.series(a, f.t2, 6, 20 * 60).await;
    let rb = f.series(b, f.t1, 1, 18 * 60).await;
    let rb_full = f.series(b, f.t1, 2, 18 * 60).await;
    sqlx::query("UPDATE rooms SET max_students = 1 WHERE id = $1")
        .bind(rb_full)
        .execute(&f.pool)
        .await
        .unwrap();
    let other = f.student().await;
    assert_eq!(
        f.subscribe(rb_full, other).await.status,
        StatusCode::CREATED
    );

    let st = f.student().await;
    let r = f.switch(rb, st).await;
    assert_eq!(code(&r), "not_in_series", "{}", r.text);
    assert_eq!(f.subscribe(ra, st).await.status, StatusCode::CREATED);
    let r = f.switch(rb_full, st).await;
    assert_eq!(code(&r), "series_full", "{}", r.text);
    let year = f.year_of(a).await;
    assert_eq!(f.seats_in_year(st, year).await, vec![ra], "she stays");
    let r = f.switch(rb, st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["left_room_id"], json!(ra.to_string()));
    assert_eq!(r.json["course_id"], json!(b.to_string()));
    assert_eq!(f.seats_in_year(st, year).await, vec![rb]);
    assert_eq!(f.approved(ra).await, 0);
    let changes: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM seat_changes WHERE student_id = $1")
            .bind(st.id)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(changes, 2, "subscribe + switch");
    let mails: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE template_key = 'series_switched' AND recipient_user_id = $1",
    )
    .bind(st.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(mails <= 1);

    // Back to A while her course B's window is closed: refused.
    f.close_window(b).await;
    let r = f.switch(ra, st).await;
    assert_eq!(code(&r), "registration_closed", "{}", r.text);
    assert_eq!(f.seats_in_year(st, year).await, vec![rb]);
    // A's window closed instead (B open again): the target's own refusal.
    let now = Utc::now();
    sqlx::query(
        "UPDATE courses SET registration_opens_at = $2, registration_closes_at = $3 WHERE id = $1",
    )
    .bind(b)
    .bind(now - Duration::hours(1))
    .bind(now + Duration::days(5))
    .execute(&f.pool)
    .await
    .unwrap();
    f.close_window(a).await;
    let r = f.switch(ra, st).await;
    assert_eq!(code(&r), "registration_closed", "{}", r.text);
    clean(&f.pool).await;
}

/// Six seat changes a day also count switches across courses.
#[tokio::test]
async fn t_cross_course_switch_counts_against_six_a_day() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    let ra = f.series(a, f.t2, 6, 20 * 60).await;
    let rb = f.series(b, f.t1, 1, 18 * 60).await;
    let st = f.student().await;
    assert_eq!(f.subscribe(ra, st).await.status, StatusCode::CREATED);
    for i in 0..5 {
        let to = if i % 2 == 0 { rb } else { ra };
        let r = f.switch(to, st).await;
        assert_eq!(r.status, StatusCode::OK, "switch {i}: {}", r.text);
    }
    let r = f.switch(ra, st).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{}", r.text);
    assert_eq!(code(&r), "too_many_seat_changes");
    clean(&f.pool).await;
}

/// Two requests at once for seats in two courses of one year: exactly one
/// seat; the other is told `already_in_other_course` (never a 500).
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn t_two_subscribes_at_once_give_one_seat() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    let ra = f.series(a, f.t2, 6, 20 * 60).await;
    let rb = f.series(b, f.t1, 1, 18 * 60).await;
    let year = f.year_of(a).await;
    for round in 0..5 {
        let st = f.student().await;
        let rooms = [ra, rb];
        let fx = f.clone();
        let replies = all_at_once(2, move |i| {
            let fx = fx.clone();
            let room = rooms[i];
            async move { fx.subscribe(room, st).await }
        })
        .await;
        let ok = replies
            .iter()
            .filter(|r| r.status == StatusCode::CREATED)
            .count();
        assert_eq!(
            ok, 1,
            "round {round}: {} / {}",
            replies[0].text, replies[1].text
        );
        let refused = replies
            .iter()
            .find(|r| r.status != StatusCode::CREATED)
            .unwrap();
        assert_eq!(code(refused), "already_in_other_course", "{}", refused.text);
        assert_eq!(f.seats_in_year(st, year).await.len(), 1);
    }
    // Staff add and the student at once, in the two courses.
    let st = f.student().await;
    let fx = f.clone();
    let replies = all_at_once(2, move |i| {
        let fx = fx.clone();
        async move {
            if i == 0 {
                fx.subscribe(ra, st).await
            } else {
                fx.post(
                    &format!("/api/rooms/{rb}/enrollments"),
                    json!({ "student_id": st.id }),
                    fx.a,
                )
                .await
            }
        }
    })
    .await;
    let ok = replies.iter().filter(|r| r.status.is_success()).count();
    assert_eq!(ok, 1, "{} / {}", replies[0].text, replies[1].text);
    assert!(replies
        .iter()
        .all(|r| r.status != StatusCode::INTERNAL_SERVER_ERROR));
    assert_eq!(f.seats_in_year(st, year).await.len(), 1);
    clean(&f.pool).await;
}

// ------------------------------------------------------------------ rows, filters, e-mail

/// `course_id` and `course_name` on the room list and room answers, session
/// answers, `attendance/open` rows, teaching reminders, change-request rows;
/// the `course_id` filters.
#[tokio::test]
async fn t_course_on_rows_and_filters() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let y = year_text();
    let a = f.open_course("سورة الأنبياء", &y).await;
    let b = f.open_course("سورة الحج", &y).await;
    // AF-046 phase B2: T1 teaches in both courses of the year, so the limit
    // of مقررات (default 1) is raised for this test.
    f.set_setting("courses.teacher_course_limit", json!(2)).await;
    let ra = f.series(a, f.t1, 6, 20 * 60).await;
    let rb = f.series(b, f.t1, 1, 18 * 60).await;

    // Rooms.
    let r = f
        .get(&format!("/api/rooms?course_id={a}&limit=100"), f.a)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let items = r.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", r.text);
    assert_eq!(items[0]["id"], json!(ra.to_string()));
    assert_eq!(items[0]["course_name"], json!("سورة الأنبياء"));
    let r = f.get(&format!("/api/rooms/{rb}"), f.t1).await;
    assert_eq!(r.json["course_id"], json!(b.to_string()), "{}", r.text);
    assert_eq!(r.json["course_name"], json!("سورة الحج"));

    // Sessions (generated weekly).
    let r = f
        .get(&format!("/api/sessions?room_id={rb}&limit=5"), f.t1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let s0 = &r.json["items"][0];
    assert_eq!(s0["course_id"], json!(b.to_string()), "{}", r.text);
    assert_eq!(s0["course_name"], json!("سورة الحج"));

    // An open sheet in each course: a past حلقة with a student row.
    let st = f.student().await;
    for room in [ra, rb] {
        let s: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, sequence_no) \
             VALUES ($1, NOW() - interval '2 days', 60, 99) RETURNING id",
        )
        .bind(room)
        .fetch_one(&f.pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended, status) VALUES ($1, $2, false, 'absent')")
            .bind(s)
            .bind(st.id)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    let r = f.get("/api/attendance/open", f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let mine: Vec<&Value> = r.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["room_id"] == json!(ra.to_string()) || i["room_id"] == json!(rb.to_string()))
        .collect();
    assert_eq!(mine.len(), 2, "{}", r.text);
    for i in &mine {
        let expected = if i["room_id"] == json!(ra.to_string()) {
            (a, "سورة الأنبياء")
        } else {
            (b, "سورة الحج")
        };
        assert_eq!(i["course_id"], json!(expected.0.to_string()));
        assert_eq!(i["course_name"], json!(expected.1));
    }
    let r = f
        .get(&format!("/api/attendance/open?course_id={b}"), f.a)
        .await;
    let items = r.json["items"].as_array().unwrap();
    assert!(
        !items.is_empty() && items.iter().all(|i| i["course_id"] == json!(b.to_string())),
        "{}",
        r.text
    );
    let r = f.get("/api/me/teaching-reminders", f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        r.json["open_attendance"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["course_name"].is_string()),
        "{}",
        r.text
    );
    // Untitled حلقات of the next 7 days carry the course too.
    sqlx::query("INSERT INTO sessions (room_id, scheduled_at, duration_minutes, sequence_no) VALUES ($1, NOW() + interval '2 days', 60, 98)")
        .bind(ra)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.get("/api/me/teaching-reminders", f.t1).await;
    let untitled = r.json["untitled"].as_array().unwrap();
    assert!(!untitled.is_empty(), "{}", r.text);
    assert!(untitled.iter().any(
        |u| u["course_id"] == json!(a.to_string()) && u["course_name"] == json!("سورة الأنبياء")
    ));

    // Change requests.
    for room in [ra, rb] {
        sqlx::query(
            "INSERT INTO session_change_requests (room_id, scope, kind, proposed_weekday, proposed_start_minute, reason, \
             requested_by) VALUES ($1, 'series', 'time', 3, 600, 'سبب', $2)",
        )
        .bind(room)
        .bind(f.t1.id)
        .execute(&f.pool)
        .await
        .unwrap();
    }
    let r = f.get("/api/change-requests?status=pending", f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let rows = r.json.as_array().unwrap();
    assert!(
        rows.iter()
            .any(|q| q["course_name"] == json!("سورة الأنبياء")),
        "{}",
        r.text
    );
    assert!(rows.iter().any(|q| q["course_name"] == json!("سورة الحج")));
    let r = f
        .get(
            &format!("/api/change-requests?status=pending&course_id={a}"),
            f.a,
        )
        .await;
    let rows = r.json.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{}", r.text);
    assert_eq!(rows[0]["course_id"], json!(a.to_string()));
    let r = f
        .get(&format!("/api/me/change-requests?course_id={b}"), f.t1)
        .await;
    let rows = r.json.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{}", r.text);
    assert_eq!(rows[0]["course_name"], json!("سورة الحج"));
    clean(&f.pool).await;
}

/// The launch e-mail: the link opens «أضيفي حلقاتكِ» at the course
/// (`/my-series?course=<id>`); the sentence about last year only for a
/// course copied from another (`cloned_from_id`).
#[tokio::test]
async fn t_launch_mail_link_and_sentence() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let now = Utc::now();
    let first = f
        .course(
            "سورة مريم",
            &year_text(),
            now + Duration::days(20),
            now + Duration::days(25),
        )
        .await;
    let copy = f
        .course(
            "سورة الحج",
            &year_text(),
            now + Duration::days(20),
            now + Duration::days(25),
        )
        .await;
    sqlx::query("UPDATE courses SET cloned_from_id = $2 WHERE id = $1")
        .bind(copy)
        .bind(first)
        .execute(&f.pool)
        .await
        .unwrap();
    let body = |course: Uuid| {
        let pool = f.pool.clone();
        let t = f.t3.id;
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT body_text FROM notifications n WHERE template_key = 'course_launch' AND recipient_user_id = $1 \
                 AND body_text LIKE '%' || $2 || '%' ORDER BY created_at DESC LIMIT 1",
            )
            .bind(t)
            .bind(course.to_string())
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    for c in [first, copy] {
        let r = f
            .post(
                &format!("/api/admin/courses/{c}/invitations"),
                json!({ "teacher_ids": [f.t3.id] }),
                f.a,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["sent"], json!(1), "{}", r.text);
    }
    let plain = body(first).await;
    assert!(
        plain.contains(&format!("/my-series?course={first}")),
        "{plain}"
    );
    assert!(!plain.contains("العام السابق"), "{plain}");
    let copied = body(copy).await;
    assert!(
        copied.contains(&format!("/my-series?course={copy}")),
        "{copied}"
    );
    assert!(copied.contains("العام السابق"), "{copied}");
    clean(&f.pool).await;
}
