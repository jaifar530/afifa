// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-049 phase B3, the second pass (plan 5.1 rows A4, S2, A5, WZ4; 4.3).
//!
//! - A4: the مقرر's `totals` add `surah_students`, `surah_done` and
//!   `surah_average_percent` (null without a سورة; the average null with no
//!   student); rows of another سورة, a free حلقة, another مقرر or a planned
//!   row never count. The query is timed on a مقرر with 60 students.
//! - S2: the series' students memory (`GET /api/rooms/{id}/student-memory`)
//!   and the مشرفة's page of an أميرة (`GET /api/supervision/teachers/{id}/
//!   students`) add `surah_furthest_ayah` and `surah_ayahs_total`, with the
//!   viewer's record scope (the same figure `course_focus` gives that viewer);
//!   who may read either address is unchanged.
//! - A5: the certificate fields `course_name`, `course_surah`,
//!   `academic_year`; the snapshot at issue; the الإنجاز pre-fill.
//! - WZ4: one in-site notice to the admins and مشرفات المنصة 30 days before
//!   the last teaching day.
//!
//! Courses are global, so every test holds one lock and starts and ends by
//! deleting every course and course series and resetting the course
//! settings (as the other AF-046 and AF-049 suites do). Needs
//! `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use std::time::Instant;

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
    /// The مشرفة of `t1` (not of `t2`).
    sup: U,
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
    /// `created_at` this many minutes before the database's `now()`, so an
    /// order between rows does not hang on consecutive `now()` values.
    minutes_ago: i32,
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
        minutes_ago: 0,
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

    fn ago(mut self, minutes: i32) -> Rec {
        self.minutes_ago = minutes;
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
        let sup = user(&pool, "supervisor").await;
        let t1 = user(&pool, "teacher").await;
        let t2 = user(&pool, "teacher").await;
        sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
            .bind(t1.id)
            .bind(sup.id)
            .execute(&pool)
            .await
            .unwrap();
        Some(Fx {
            pool,
            cfg,
            app,
            a,
            staff,
            sup,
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

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, u: U) -> Reply {
        let bearer = format!("Bearer {}", self.token(u));
        call(
            &self.app,
            method,
            uri,
            body,
            &[("authorization", &bearer), ("x-real-ip", "10.49.3.1")],
        )
        .await
    }

    async fn get(&self, uri: &str, u: U) -> Reply {
        self.req(Method::GET, uri, None, u).await
    }

    /// A مقرر made by SQL in a year of its own, published, teaching from
    /// five days ago for 60 days.
    async fn course(&self, name: &str, surah: Option<i16>) -> Uuid {
        let now = Utc::now();
        self.course_dated(
            name,
            surah,
            now - Duration::days(20),
            (now - Duration::days(5)).date_naive(),
            (now + Duration::days(60)).date_naive(),
        )
        .await
    }

    /// A published مقرر made by SQL in a year of its own with these dates
    /// (registration closes a week after it opens).
    async fn course_dated(
        &self,
        name: &str,
        surah: Option<i16>,
        opens: DateTime<Utc>,
        starts: NaiveDate,
        ends: NaiveDate,
    ) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, \
             registration_closes_at, teaching_starts_on, teaching_ends_on, published_at, surah) \
             VALUES ($1, $2, 'Asia/Muscat', $3, $4, $5, $6, NOW(), $7) RETURNING id",
        )
        .bind(name)
        .bind(year_name())
        .bind(opens)
        .bind(opens + Duration::days(7))
        .bind(starts)
        .bind(ends)
        .bind(surah)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn set_course(&self, course: Uuid, set: &str) {
        sqlx::query(&format!("UPDATE courses SET {set} WHERE id = $1"))
            .bind(course)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    /// A confirmed series of `teacher` in `course` (`halaqah_type` hifz, the
    /// column's default).
    async fn series(&self, course: Uuid, teacher: U) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, course_id, series_state, series_weekday, \
             series_start_minute, series_duration_minutes, requires_approval, is_public, website_listed, \
             timezone, max_students) \
             VALUES ($1, $2, $3, $4, 'confirmed', 6, 1200, 60, false, false, false, 'Asia/Muscat', 80)",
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

    async fn seat(&self, room: Uuid, st: U, status: &str) {
        sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, $3)")
            .bind(room)
            .bind(st.id)
            .bind(status)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn add(&self, st: U, r: Rec) {
        sqlx::query(
            "INSERT INTO recitations (student_id, room_id, teacher_id, surah, ayah_start, ayah_end, grade, \
             plan_status, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW() - make_interval(mins => $9::int))",
        )
        .bind(st.id)
        .bind(r.room)
        .bind(r.teacher)
        .bind(r.surah)
        .bind(r.from)
        .bind(r.to)
        .bind(r.grade)
        .bind(r.plan)
        .bind(r.minutes_ago)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// `totals` of `GET /api/admin/courses/{id}` as the admin.
    async fn totals(&self, course: Uuid) -> Value {
        let r = self
            .get(&format!("/api/admin/courses/{course}"), self.a)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json["totals"].clone()
    }

    /// The memory row of `st` in `room` as `viewer` (asserts 200).
    async fn memory(&self, room: Uuid, st: U, viewer: U) -> Value {
        let r = self
            .get(&format!("/api/rooms/{room}/student-memory"), viewer)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["student_id"] == json!(st.id))
            .unwrap_or_else(|| panic!("{} not in {}", st.id, r.text))
            .clone()
    }

    /// The row of `st` on the مشرفة's page of `teacher` as `viewer`.
    async fn teacher_row(&self, teacher: U, st: U, viewer: U) -> Value {
        let r = self
            .get(
                &format!("/api/supervision/teachers/{}/students", teacher.id),
                viewer,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(st.id))
            .unwrap_or_else(|| panic!("{} not in {}", st.id, r.text))
            .clone()
    }

    /// `course_focus.furthest_ayah` of `st` as `viewer`.
    async fn focus_furthest(&self, st: U, viewer: U) -> Value {
        let r = self
            .get(&format!("/api/students/{}/progress", st.id), viewer)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json["course_focus"]["furthest_ayah"].clone()
    }
}

/// `(surah_furthest_ayah, surah_ayahs_total)` of a row.
fn surah_pair(row: &Value) -> (Value, Value) {
    (
        row["surah_furthest_ayah"].clone(),
        row["surah_ayahs_total"].clone(),
    )
}

// ------------------------------------------------------------------------ A4

/// A مقرر with no سورة: the three keys are there and null, whatever its
/// students recited. With a سورة and no student: 0, 0, null.
#[tokio::test]
async fn t_a4_no_surah_and_no_student() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;

    let by_name = f.course("مقرر بالاسم", None).await;
    let room = f.series(by_name, f.t1).await;
    let st = f.student().await;
    f.seat(room, st, "approved").await;
    f.add(st, rec(Some(room), f.t1, 67, 1, 30).graded("good"))
        .await;
    let t = f.totals(by_name).await;
    for k in ["surah_students", "surah_done", "surah_average_percent"] {
        assert!(t.get(k).is_some(), "{k} missing: {t}");
        assert_eq!(t[k], Value::Null, "{k}: {t}");
    }
    // The older keys are untouched.
    assert_eq!(t["enrolled_total"], json!(1), "{t}");

    let empty = f.course("سورة الملك", Some(67)).await;
    f.series(empty, f.t1).await;
    let t = f.totals(empty).await;
    assert_eq!(t["surah_students"], json!(0), "{t}");
    assert_eq!(t["surah_done"], json!(0), "{t}");
    assert_eq!(t["surah_average_percent"], Value::Null, "{t}");
    println!(
        "[a4-no-surah] {}",
        serde_json::to_string_pretty(&f.totals(by_name).await).unwrap()
    );
    println!(
        "[a4-no-student] {}",
        serde_json::to_string_pretty(&t).unwrap()
    );
    clean(&f.pool).await;
}

/// Two students (one complete, one at 12 of 30): `surah_done` 1, average
/// 70. Not counted: another سورة, a free حلقة, another مقرر, a planned row,
/// a pending seat (not a student of the مقرر). Two series together; the
/// admin list carries the same figures.
#[tokio::test]
async fn t_a4_two_students() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;

    let c = f.course("سورة الملك", Some(67)).await;
    let r1 = f.series(c, f.t1).await;
    let r2 = f.series(c, f.t2).await;
    let other = f.course("سورة مريم", Some(19)).await;
    let r_other = f.series(other, f.t1).await;
    let free = f.free_room(f.t1).await;

    let done = f.student().await;
    let half = f.student().await;
    let pending = f.student().await;
    f.seat(r1, done, "approved").await;
    f.seat(r2, half, "approved").await;
    f.seat(r1, pending, "pending").await;

    // Complete: two series of the مقرر together (she recited 1-20 in r1 and
    // 15-30 in r2; overlap once).
    f.add(done, rec(Some(r1), f.t1, 67, 1, 20).graded("good"))
        .await;
    f.add(done, rec(Some(r2), f.t2, 67, 15, 30).plan("completed"))
        .await;
    // 12 of 30, plus rows that never count.
    f.add(half, rec(Some(r2), f.t2, 67, 1, 12).graded("excellent"))
        .await;
    f.add(half, rec(Some(r2), f.t2, 67, 13, 30).plan("planned"))
        .await;
    f.add(half, rec(Some(r2), f.t2, 19, 1, 98).graded("good"))
        .await;
    f.add(half, rec(Some(free), f.t1, 67, 13, 30).graded("good"))
        .await;
    f.add(half, rec(Some(r_other), f.t1, 67, 13, 30).graded("good"))
        .await;
    f.add(half, rec(None, f.t1, 67, 13, 30).graded("good"))
        .await;
    f.add(pending, rec(Some(r1), f.t1, 67, 1, 30).graded("good"))
        .await;

    let t = f.totals(c).await;
    assert_eq!(t["surah_students"], json!(2), "{t}");
    assert_eq!(t["surah_done"], json!(1), "{t}");
    assert_eq!(t["surah_average_percent"], json!(70), "{t}");
    println!(
        "[a4-two-students] {}",
        serde_json::to_string_pretty(&t).unwrap()
    );

    // The admin list: same figures for this مقرر, nulls for none.
    let r = f.get("/api/admin/courses", f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let row = r
        .json
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == json!(c))
        .unwrap()
        .clone();
    assert_eq!(row["totals"]["surah_done"], json!(1));
    assert_eq!(row["totals"]["surah_average_percent"], json!(70));
    // مشرفة المنصة reads them too (CoursesManage, unchanged).
    let r = f.get(&format!("/api/admin/courses/{c}"), f.staff).await;
    assert_eq!(r.json["totals"]["surah_students"], json!(2), "{}", r.text);

    // The other مقرر (سورة مريم) has one student-less series: 0 students.
    let t = f.totals(other).await;
    assert_eq!(t["surah_students"], json!(0), "{t}");
    clean(&f.pool).await;
}

/// The list stays fast: a مقرر with 60 students in four series, 25 rows
/// each (1,500 rows of its سورة and 300 of another). Prints the time of
/// the A4 query alone and of the whole `GET /api/admin/courses/{id}`.
#[tokio::test]
async fn t_a4_sixty_students_timing() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;

    let c = f.course("سورة البقرة", Some(2)).await;
    let mut rooms = Vec::new();
    for _ in 0..2 {
        rooms.push(f.series(c, f.t1).await);
        rooms.push(f.series(c, f.t2).await);
    }
    let mut ids = Vec::new();
    for i in 0..60 {
        let st = f.student().await;
        f.seat(rooms[i % 4], st, "approved").await;
        // rooms alternate t1, t2.
        ids.push((
            st.id,
            rooms[i % 4],
            if i % 2 == 0 { f.t1.id } else { f.t2.id },
        ));
    }
    // 25 graded rows of 10 آيات each per student in the سورة (the last ones
    // past آية 250 for half the students), and 5 of another سورة.
    sqlx::query(
        "INSERT INTO recitations (student_id, room_id, teacher_id, surah, ayah_start, ayah_end, grade) \
         SELECT s.sid, s.rid, s.tid, 2, g * 10 + 1 + (s.n % 2) * 30, g * 10 + 10 + (s.n % 2) * 30, 'good' \
         FROM UNNEST($1::uuid[], $2::uuid[], $3::uuid[]) WITH ORDINALITY AS s(sid, rid, tid, n), \
              generate_series(0, 24) AS g \
         UNION ALL \
         SELECT s.sid, s.rid, s.tid, 3, 1, 10, 'good' \
         FROM UNNEST($1::uuid[], $2::uuid[], $3::uuid[]) WITH ORDINALITY AS s(sid, rid, tid, n), \
              generate_series(0, 4) AS g",
    )
    .bind(ids.iter().map(|x| x.0).collect::<Vec<_>>())
    .bind(ids.iter().map(|x| x.1).collect::<Vec<_>>())
    .bind(ids.iter().map(|x| x.2).collect::<Vec<_>>())
    .execute(&f.pool)
    .await
    .unwrap();
    let rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM recitations WHERE room_id IN (SELECT id FROM rooms WHERE course_id = $1)",
    )
    .bind(c)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(rows, 1800);

    // Warm once, then the best of five.
    let mut query_ms = Vec::new();
    let mut s = None;
    for _ in 0..6 {
        let t0 = Instant::now();
        s = maqraa::courses::focus::surah_totals(&f.pool, c, Some(2))
            .await
            .unwrap();
        query_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let s = s.unwrap();
    // Half the students cover 1..250, the other half 31..280: 250 of 286.
    assert_eq!(s.students, 60);
    assert_eq!(s.done, 0);
    assert_eq!(s.average_percent, Some(87)); // 250 / 286 = 87.4%
    let mut get_ms = Vec::new();
    for _ in 0..6 {
        let t0 = Instant::now();
        let t = f.totals(c).await;
        get_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(t["surah_students"], json!(60));
    }
    let best = |v: &[f64]| v[1..].iter().cloned().fold(f64::INFINITY, f64::min);
    let worst = |v: &[f64]| v[1..].iter().cloned().fold(0.0, f64::max);
    println!(
        "[a4-timing] 60 students, 1800 rows: A4 query best {:.2} ms, worst {:.2} ms (first {:.2} ms); \
         GET /api/admin/courses/{{id}} best {:.2} ms, worst {:.2} ms",
        best(&query_ms),
        worst(&query_ms),
        query_ms[0],
        best(&get_ms),
        worst(&get_ms),
    );
    let plan: Vec<String> = sqlx::query_scalar(&format!(
        "EXPLAIN ANALYZE SELECT s.student_id, rec.ayah_start, rec.ayah_end \
         FROM (SELECT DISTINCT e.student_id FROM enrollments e JOIN rooms r ON r.id = e.room_id \
               WHERE r.course_id = $1 AND e.status = 'approved') s \
         LEFT JOIN recitations rec ON rec.student_id = s.student_id AND rec.surah = $2 AND {} \
              AND rec.room_id IN (SELECT sr.id FROM rooms sr WHERE sr.course_id = $1)",
        maqraa::courses::focus::RECITED
    ))
    .bind(c)
    .bind(2_i32)
    .fetch_all(&f.pool)
    .await
    .unwrap();
    println!("[a4-explain]\n{}", plan.join("\n"));
    clean(&f.pool).await;
}

// ------------------------------------------------------------------------ S2

/// The two answers in a course series of a مقرر with a سورة: the furthest
/// آية and the total; null furthest with nothing counted; a free حلقة and
/// a مقرر without a سورة give nulls. Who may read each address is as
/// before (another أميرة 403/404, a مشرفة out of scope 404, a teacher on
/// the مشرفة's page 403).
#[tokio::test]
async fn t_s2_memory_and_supervision_rows() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;

    let c = f.course("سورة الملك", Some(67)).await;
    let r1 = f.series(c, f.t1).await;
    let free = f.free_room(f.t1).await;
    let by_name = f.course("مقرر بالاسم", None).await;
    let r_name = f.series(by_name, f.t1).await;

    let going = f.student().await; // 1-5, 6-12, a planned 13-20, another سورة
    let fresh = f.student().await; // seated, nothing counted
    let in_free = f.student().await; // a free حلقة only
    let in_name = f.student().await; // a مقرر without a سورة
    f.seat(r1, going, "approved").await;
    f.seat(r1, fresh, "approved").await;
    f.seat(free, in_free, "approved").await;
    f.seat(r_name, in_name, "approved").await;
    // Times set apart, so the last stop (the latest counted row: الفاتحة)
    // does not hang on consecutive `now()` values.
    f.add(going, rec(Some(r1), f.t1, 67, 1, 5).graded("good").ago(30))
        .await;
    f.add(
        going,
        rec(Some(r1), f.t1, 67, 6, 12).plan("completed").ago(20),
    )
    .await;
    f.add(
        going,
        rec(Some(r1), f.t1, 67, 13, 20).plan("planned").ago(15),
    )
    .await;
    f.add(going, rec(Some(r1), f.t1, 1, 1, 7).graded("excellent"))
        .await;
    f.add(in_free, rec(Some(free), f.t1, 67, 1, 30).graded("good"))
        .await;
    f.add(in_name, rec(Some(r_name), f.t1, 67, 1, 30).graded("good"))
        .await;

    // The series' students memory, as its أميرة, her مشرفة and the admin.
    for viewer in [f.t1, f.sup, f.a] {
        let m = f.memory(r1, going, viewer).await;
        assert_eq!(surah_pair(&m), (json!(12), json!(30)), "{m}");
        // The older keys are unchanged: the last stop is the latest counted
        // row of this series (here the سورة الفاتحة row, added last).
        assert_eq!(m["last_stop"]["surah"], json!(1), "{m}");
        assert_eq!(m["next_target"]["ayah_start"], json!(13), "{m}");
        let m = f.memory(r1, fresh, viewer).await;
        assert_eq!(surah_pair(&m), (Value::Null, json!(30)), "{m}");
    }
    println!(
        "[s2-memory] {}",
        serde_json::to_string_pretty(&f.memory(r1, going, f.t1).await).unwrap()
    );
    println!(
        "[s2-memory-fresh] {}",
        serde_json::to_string_pretty(&f.memory(r1, fresh, f.t1).await).unwrap()
    );
    let m = f.memory(free, in_free, f.t1).await;
    assert_eq!(surah_pair(&m), (Value::Null, Value::Null), "{m}");
    assert!(m.get("surah_furthest_ayah").is_some(), "{m}");
    println!(
        "[s2-memory-free] {}",
        serde_json::to_string_pretty(&m).unwrap()
    );
    let m = f.memory(r_name, in_name, f.t1).await;
    assert_eq!(surah_pair(&m), (Value::Null, Value::Null), "{m}");

    // The مشرفة's page of the أميرة, as her مشرفة, the admin and مشرفة المنصة.
    for viewer in [f.sup, f.a, f.staff] {
        let row = f.teacher_row(f.t1, going, viewer).await;
        assert_eq!(surah_pair(&row), (json!(12), json!(30)), "{row}");
        assert!(row.get("surah_course_id").is_none(), "{row}");
        assert!(row["last_recitation_at"].is_string(), "{row}");
        let row = f.teacher_row(f.t1, fresh, viewer).await;
        assert_eq!(surah_pair(&row), (Value::Null, json!(30)), "{row}");
        let row = f.teacher_row(f.t1, in_free, viewer).await;
        assert_eq!(surah_pair(&row), (Value::Null, Value::Null), "{row}");
        let row = f.teacher_row(f.t1, in_name, viewer).await;
        assert_eq!(surah_pair(&row), (Value::Null, Value::Null), "{row}");
    }
    println!(
        "[s2-supervision] {}",
        serde_json::to_string_pretty(&f.teacher_row(f.t1, going, f.sup).await).unwrap()
    );

    // Scope as today.
    let r = f
        .get(&format!("/api/rooms/{r1}/student-memory"), f.t2)
        .await;
    assert!(
        matches!(r.status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
        "{} {}",
        r.status,
        r.text
    );
    let other_sup = user(&f.pool, "supervisor").await;
    let r = f
        .get(&format!("/api/rooms/{r1}/student-memory"), other_sup)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    let r = f
        .get(
            &format!("/api/supervision/teachers/{}/students", f.t1.id),
            other_sup,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    let r = f
        .get(
            &format!("/api/supervision/teachers/{}/students", f.t1.id),
            f.t1,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    clean(&f.pool).await;
}

/// The viewer's record scope narrows the figure exactly as it narrows
/// `course_focus.furthest_ayah` for the same viewer: a student who moved
/// from t2's series to t1's series of the same مقرر (1-20 with t2, 21-25
/// with t1). t1 and her مشرفة count t1's rows only, the admin every row;
/// a later row with t2 (26-28) shows to the admin and not to t1. The page
/// of the أميرة uses her seat with that أميرة (D16 order among several).
#[tokio::test]
async fn t_s2_scope_matches_course_focus() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;

    let c = f.course("سورة الملك", Some(67)).await;
    let r1 = f.series(c, f.t1).await;
    let r2 = f.series(c, f.t2).await;
    let st = f.student().await;
    f.seat(r1, st, "approved").await;
    // Her rows with t2 (before the move) and with t1.
    f.add(st, rec(Some(r2), f.t2, 67, 1, 20).graded("good"))
        .await;
    f.add(st, rec(Some(r1), f.t1, 67, 21, 25).graded("good"))
        .await;

    for viewer in [f.t1, f.sup, f.a] {
        let memory = f.memory(r1, st, viewer).await;
        let focus = f.focus_furthest(st, viewer).await;
        assert_eq!(memory["surah_furthest_ayah"], focus, "{memory}");
        assert_eq!(memory["surah_ayahs_total"], json!(30));
    }
    // The admin sees every row; t1's line ends where t1's rows end too,
    // because the furthest is the highest covered آية (25 in both cases).
    assert_eq!(
        f.memory(r1, st, f.a).await["surah_furthest_ayah"],
        json!(25)
    );
    assert_eq!(
        f.memory(r1, st, f.t1).await["surah_furthest_ayah"],
        json!(25)
    );

    // A row with t2 beyond t1's: t1 does not see it, the admin does.
    f.add(st, rec(Some(r2), f.t2, 67, 26, 28).graded("good"))
        .await;
    assert_eq!(
        f.memory(r1, st, f.t1).await["surah_furthest_ayah"],
        json!(25)
    );
    assert_eq!(f.focus_furthest(st, f.t1).await, json!(25));
    assert_eq!(
        f.memory(r1, st, f.a).await["surah_furthest_ayah"],
        json!(28)
    );
    assert_eq!(f.focus_furthest(st, f.a).await, json!(28));
    let row = f.teacher_row(f.t1, st, f.sup).await;
    assert_eq!(row["surah_furthest_ayah"], json!(25), "{row}");
    assert_eq!(
        row["surah_furthest_ayah"],
        f.focus_furthest(st, f.sup).await
    );
    let row = f.teacher_row(f.t1, st, f.a).await;
    assert_eq!(row["surah_furthest_ayah"], json!(28), "{row}");

    // Two seats with t1 (last year's مقرر and this year's): the page of the
    // أميرة uses the non-archived one whose teaching starts latest.
    let now = Utc::now();
    let last = f
        .course_dated(
            "سورة مريم",
            Some(19),
            now - Duration::days(400),
            (now - Duration::days(380)).date_naive(),
            (now - Duration::days(300)).date_naive(),
        )
        .await;
    let r_last = f.series(last, f.t1).await;
    let old = f.student().await;
    f.seat(r_last, old, "approved").await;
    f.seat(r1, old, "approved").await;
    f.add(old, rec(Some(r_last), f.t1, 19, 1, 98).graded("good"))
        .await;
    f.add(old, rec(Some(r1), f.t1, 67, 1, 3).graded("good"))
        .await;
    let row = f.teacher_row(f.t1, old, f.a).await;
    assert_eq!(surah_pair(&row), (json!(3), json!(30)), "{row}");
    // Once this year's مقرر is archived, the one not archived (last year's)
    // comes first.
    f.set_course(c, "archived_at = NOW()").await;
    let row = f.teacher_row(f.t1, old, f.a).await;
    assert_eq!(surah_pair(&row), (json!(98), json!(98)), "{row}");
    clean(&f.pool).await;
}

// ------------------------------------------------------------------------ A5

/// The three new fields are in the registry, after the halaqah's, and need
/// a course series (`requires: "course"`).
#[test]
fn t_a5_placeholders_listed() {
    use maqraa::certificates::doc::{placeholder, Requirement};
    let keys: Vec<&str> = maqraa::certificates::PLACEHOLDERS
        .iter()
        .map(|p| p.key)
        .collect();
    let at = |k: &str| keys.iter().position(|x| *x == k).unwrap();
    assert_eq!(at("course_name"), at("room_name") + 1);
    assert_eq!(at("course_surah"), at("room_name") + 2);
    assert_eq!(at("academic_year"), at("room_name") + 3);
    for (key, ar, en) in [
        ("course_name", "اسم المقرر", "Course name"),
        ("course_surah", "سورة المقرر", "Course surah"),
        ("academic_year", "العام الدراسي", "Academic year"),
    ] {
        let p = placeholder(key).unwrap();
        assert_eq!(p.requires, Some(Requirement::Course), "{key}");
        assert_eq!((p.label_ar, p.label_en), (ar, en), "{key}");
        assert!(!p.name && !p.date, "{key}");
    }
    let v = serde_json::to_value(maqraa::certificates::PLACEHOLDERS).unwrap();
    let listed: Vec<&Value> = v
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["requires"] == "course")
        .collect();
    println!(
        "[a5-placeholders] {}",
        serde_json::to_string_pretty(&listed).unwrap()
    );
    assert_eq!(listed.len(), 3);
}

/// A document with the three fields renders them isolated (FSI … PDI) with
/// no missing glyph; a block that is only `{{course_surah}}` with no value
/// (a free halaqah) renders empty without an error.
#[test]
fn t_a5_render_with_course_fields() {
    use maqraa::certificates::doc::{CertificateDoc, Values};
    use maqraa::certificates::layout::{FSI, PDI};
    use maqraa::certificates::render::{prepare, AssetMap, RenderInput};
    let doc = CertificateDoc::from_json(&json!({
        "v": 1,
        "page": { "width_mm": 297, "height_mm": 210 },
        "elements": [
            { "id": "a", "type": "text", "x": 20, "y": 20, "w": 257, "h": 40, "max_lines": 2,
              "text": "قد أتمّت {{achievement}} في {{course_name}} للعام الدراسي {{academic_year}}",
              "font": "Amiri", "size_pt": 20 },
            { "id": "b", "type": "text", "x": 20, "y": 80, "w": 257, "h": 20,
              "text": "{{course_surah}}", "font": "Amiri", "size_pt": 20 },
            { "id": "q", "type": "qr", "x": 20, "y": 150, "size": 26 }
        ]
    }))
    .unwrap();
    let values = Values::new()
        .with("achievement", "حفظ سورة الملك")
        .with("course_name", "مقرر سورة الملك")
        .with("course_surah", "سورة الملك")
        .with("academic_year", "1448هـ");
    let render = |values: &Values| {
        prepare(&RenderInput {
            doc: &doc,
            values,
            qr_url: "https://afifa.om/c/AF-SAMPL-E0000",
            assets: std::sync::Arc::new(AssetMap::new()),
        })
        .expect("prepare")
    };
    let p = render(&values);
    for e in &p.elements {
        assert!(e.missing_glyphs.is_empty(), "{e:?}");
        assert!(!e.overflow, "{e:?}");
    }
    let a: String = p.text_lines[0].1.concat();
    for v in ["حفظ سورة الملك", "مقرر سورة الملك", "1448هـ"] {
        assert!(a.contains(&format!("{FSI}{v}{PDI}")), "{v}: {a:?}");
    }
    let b: String = p.text_lines[1].1.concat();
    assert!(b.contains(&format!("{FSI}سورة الملك{PDI}")), "{b:?}");
    // A free halaqah: the course values are absent.
    let empty = Values::new().with("achievement", "حفظ جزء عمّ");
    let p = render(&empty);
    let a: String = p.text_lines[0].1.concat();
    assert!(a.contains("حفظ جزء عمّ"), "{a:?}");
    assert!(!a.contains("سورة الملك"), "{a:?}");
    for e in &p.elements {
        assert!(e.missing_glyphs.is_empty(), "{e:?}");
    }
}

/// Four-part name (AF-017): certificates need it.
async fn name_parts(pool: &PgPool, u: U) {
    sqlx::query(
        "UPDATE users SET first_name = 'فاطمة', second_name = 'سالم', third_name = 'حمد', \
         tribe_name = 'البوسعيدية' WHERE id = $1",
    )
    .bind(u.id)
    .execute(pool)
    .await
    .unwrap();
}

/// A published template of `kind` whose document prints the مقرر's fields
/// and the achievement.
async fn course_template(f: &Fx, kind: &str) -> Uuid {
    let doc = json!({
        "v": 1,
        "page": { "width_mm": 297, "height_mm": 210 },
        "elements": [
            { "id": "name", "type": "text", "x": 20, "y": 30, "w": 257, "h": 25,
              "text": "{{student_full_name}}", "size_pt": 26 },
            { "id": "ach", "type": "text", "x": 20, "y": 70, "w": 257, "h": 20,
              "text": "{{achievement}}", "size_pt": 18 },
            { "id": "course", "type": "text", "x": 20, "y": 100, "w": 257, "h": 20,
              "text": "{{course_name}} · {{course_surah}} · {{academic_year}}", "size_pt": 16 },
            { "id": "qr", "type": "qr", "x": 20, "y": 150, "size": 26 }
        ]
    });
    let r = f
        .req(
            Method::POST,
            "/api/certificate-templates",
            Some(json!({ "name": format!("af049 {kind}"), "kind": kind, "doc": doc })),
            f.a,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let id: Uuid = r.json["id"].as_str().unwrap().parse().unwrap();
    let p = f
        .req(
            Method::POST,
            &format!("/api/certificate-templates/{id}/publish"),
            Some(json!({})),
            f.a,
        )
        .await;
    assert_eq!(p.status, StatusCode::OK, "{}", p.text);
    id
}

/// An issue body for today (forced: the same certificate may be issued again).
fn issue_body(template: Uuid, room: Option<Uuid>, students: &[U], extra: Value) -> Value {
    let d = Utc::now()
        .with_timezone(&chrono_tz::Asia::Muscat)
        .date_naive();
    let (y, m, dd) = maqraa::certificates::hijri::gregorian_to_hijri(d);
    let mut b = json!({
        "template_id": template,
        "room_id": room,
        "issued_on": d,
        "hijri": { "y": y, "m": m, "d": dd },
        "students": students.iter().map(|s| json!({ "id": s.id })).collect::<Vec<_>>(),
        "force": true,
    });
    for (k, v) in extra.as_object().unwrap() {
        b[k] = v.clone();
    }
    b
}

impl Fx {
    async fn issue(&self, body: Value) -> Reply {
        self.req(Method::POST, "/api/certificates", Some(body), self.a)
            .await
    }

    /// `(achievement, snapshot values)` of a certificate.
    async fn cert(&self, id: &Value) -> (Option<String>, Value) {
        let id: Uuid = id.as_str().unwrap().parse().unwrap();
        sqlx::query_as("SELECT achievement, snapshot->'values' FROM certificates WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn halaqah_type(&self, room: Uuid, t: &str) {
        sqlx::query(&format!(
            "UPDATE rooms SET halaqah_type = '{t}'::halaqah_type WHERE id = $1"
        ))
        .bind(room)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// `achievement_default` of the first candidate of `room` for `template`.
    async fn prefill(&self, template: Uuid, room: Uuid) -> Value {
        let r = self
            .get(
                &format!(
                    "/api/certificates/issue-candidates?template_id={template}&room_id={room}"
                ),
                self.a,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let first = &r.json.as_array().unwrap()[0];
        assert!(first.get("achievement_default").is_some(), "{first}");
        first["achievement_default"].clone()
    }
}

/// The snapshot at issue: filled in a course series, empty in a free one;
/// the الإنجاز pre-fill for a حفظ series and another type; a typed
/// achievement (for all, or for one student) always wins; a مقرر with no
/// سورة prints its stored name and no سورة, and gets no pre-fill; without
/// a halaqah the template is refused `room_required` as for the room's
/// fields.
#[tokio::test]
async fn t_a5_snapshot_and_prefill() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;

    let c = f.course("سورة الملك", Some(67)).await;
    let year: String = sqlx::query_scalar("SELECT academic_year FROM courses WHERE id = $1")
        .bind(c)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let hifz = f.series(c, f.t1).await;
    let tilawa = f.series(c, f.t2).await;
    f.halaqah_type(tilawa, "tilawa").await;
    let free = f.free_room(f.t1).await;
    let by_name = f.course("مقرر الربيع", None).await;
    let r_name = f.series(by_name, f.t1).await;

    let (s1, s2, s3, s4, s5) = (
        f.student().await,
        f.student().await,
        f.student().await,
        f.student().await,
        f.student().await,
    );
    for s in [s1, s2, s3, s4, s5] {
        name_parts(&f.pool, s).await;
    }
    f.seat(hifz, s1, "approved").await;
    f.seat(hifz, s2, "approved").await;
    f.seat(tilawa, s3, "approved").await;
    f.seat(free, s4, "approved").await;
    f.seat(r_name, s5, "approved").await;

    let tpl = course_template(&f, "memorization").await;

    // حفظ series, nothing typed: «حفظ سورة الملك»; the snapshot has the مقرر.
    let r = f.issue(issue_body(tpl, Some(hifz), &[s1], json!({}))).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(
        r.json[0]["achievement"],
        json!("حفظ سورة الملك"),
        "{}",
        r.text
    );
    let (ach, values) = f.cert(&r.json[0]["id"]).await;
    assert_eq!(ach.as_deref(), Some("حفظ سورة الملك"));
    assert_eq!(values["course_name"], json!("مقرر سورة الملك"), "{values}");
    assert_eq!(values["course_surah"], json!("سورة الملك"), "{values}");
    assert_eq!(values["academic_year"], json!(year), "{values}");
    assert_eq!(values["achievement"], json!("حفظ سورة الملك"), "{values}");
    println!(
        "[a5-snapshot-values] {}",
        serde_json::to_string_pretty(&values).unwrap()
    );
    println!(
        "[a5-issued] {}",
        serde_json::to_string_pretty(&r.json[0]).unwrap()
    );

    // Another type: «مقرر سورة الملك».
    let r = f
        .issue(issue_body(tpl, Some(tilawa), &[s3], json!({})))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json[0]["achievement"], json!("مقرر سورة الملك"));

    // A typed achievement wins, for all and for one student.
    let r = f
        .issue(issue_body(
            tpl,
            Some(hifz),
            &[s1, s2],
            json!({ "achievement": "حفظ نصف السورة" }),
        ))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    for c in r.json.as_array().unwrap() {
        assert_eq!(c["achievement"], json!("حفظ نصف السورة"), "{c}");
    }
    let mut body = issue_body(tpl, Some(hifz), &[s1, s2], json!({}));
    body["students"][1]["achievement"] = json!("حفظ الآيات الأولى");
    let r = f.issue(body).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let by_student: std::collections::HashMap<String, Value> = r
        .json
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["student_id"].as_str().unwrap().to_string(),
                c["achievement"].clone(),
            )
        })
        .collect();
    assert_eq!(by_student[&s1.id.to_string()], json!("حفظ سورة الملك"));
    assert_eq!(by_student[&s2.id.to_string()], json!("حفظ الآيات الأولى"));

    // A free halaqah: no pre-fill (the template asks for an achievement) and
    // the مقرر's fields stay empty.
    let r = f.issue(issue_body(tpl, Some(free), &[s4], json!({}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(
        r.json["error"],
        json!("certificate_field_required"),
        "{}",
        r.text
    );
    let r = f
        .issue(issue_body(
            tpl,
            Some(free),
            &[s4],
            json!({ "achievement": "حفظ جزء عمّ" }),
        ))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let (_, values) = f.cert(&r.json[0]["id"]).await;
    for k in ["course_name", "course_surah", "academic_year"] {
        assert!(values.get(k).is_none(), "{k}: {values}");
    }
    assert_eq!(values["room_name"], json!("حلقة حرة"), "{values}");
    println!(
        "[a5-snapshot-free] {}",
        serde_json::to_string_pretty(&values).unwrap()
    );

    // A مقرر made by name, no سورة: its name as stored, no سورة, the year;
    // no pre-fill.
    let r = f
        .issue(issue_body(tpl, Some(r_name), &[s5], json!({})))
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    let r = f
        .issue(issue_body(
            tpl,
            Some(r_name),
            &[s5],
            json!({ "achievement": "إتمام المقرر" }),
        ))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let (_, values) = f.cert(&r.json[0]["id"]).await;
    assert_eq!(values["course_name"], json!("مقرر الربيع"), "{values}");
    assert!(values.get("course_surah").is_none(), "{values}");
    assert!(values["academic_year"].is_string(), "{values}");

    // No halaqah (the admin's single issue): refused as for the room's fields.
    let r = f
        .issue(issue_body(
            tpl,
            None,
            &[s1],
            json!({ "achievement": "x y" }),
        ))
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.json["error"], json!("room_required"), "{}", r.text);
    assert_eq!(r.json["reason"], json!("template"), "{}", r.text);

    // The issue preview runs the same plan (with the pre-fill).
    let r = f
        .req(
            Method::POST,
            "/api/certificates/preview",
            Some(issue_body(tpl, Some(hifz), &[s1], json!({}))),
            f.a,
        )
        .await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "{}",
        &r.text[..r.text.len().min(300)]
    );

    // The candidates carry the same text for the issue form; an attendance
    // template gets «مقرر …» also in a حفظ series («قد حضرت …»).
    assert_eq!(f.prefill(tpl, hifz).await, json!("حفظ سورة الملك"));
    assert_eq!(f.prefill(tpl, tilawa).await, json!("مقرر سورة الملك"));
    assert_eq!(f.prefill(tpl, free).await, Value::Null);
    assert_eq!(f.prefill(tpl, r_name).await, Value::Null);
    let attendance = course_template(&f, "attendance").await;
    assert_eq!(f.prefill(attendance, hifz).await, json!("مقرر سورة الملك"));
    let r = f
        .get(
            &format!("/api/certificates/issue-candidates?template_id={tpl}&room_id={hifz}"),
            f.a,
        )
        .await;
    println!(
        "[a5-candidate] {}",
        serde_json::to_string_pretty(&r.json[0]).unwrap()
    );
    clean(&f.pool).await;
}

// ----------------------------------------------------------------------- WZ4

impl Fx {
    /// Runs the course jobs with the clock at `now`.
    async fn run_jobs(&self, now: DateTime<Utc>) -> usize {
        maqraa::notifications::course_jobs::run(&self.pool, &self.cfg, now)
            .await
            .unwrap()
            .next_year_in_app
    }

    /// `(count, read, created_at)` of `u`'s set-up notices of `course`.
    async fn next_year(&self, u: U, course: Uuid) -> (i64, bool, Option<DateTime<Utc>>) {
        sqlx::query_as(
            "SELECT COUNT(*)::bigint, bool_or(read_at IS NOT NULL) IS TRUE, MAX(created_at) \
             FROM in_app_notifications WHERE user_id = $1 AND kind = 'course_next_year' \
             AND payload->>'course_id' = $2::text",
        )
        .bind(u.id)
        .bind(course)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }
}

/// 09:00 in Muscat (05:00 UTC) on `ends` + `days`.
fn muscat_nine(ends: NaiveDate, days: i64) -> DateTime<Utc> {
    (ends + Duration::days(days))
        .and_hms_opt(5, 0, 0)
        .unwrap()
        .and_utc()
}

/// The notice on a moved clock: 31 days before the last teaching day none;
/// 30 days before (from midnight Muscat, still the 31st day before in UTC)
/// one for the admin and for مشرفة المنصة, none for a مشرفة or an أميرة;
/// run twice and later, still one, and a read one stays read with its
/// time; nothing after the last teaching day; not for an archived or an
/// unpublished مقرر; not when another year has a newer مقرر (a draft too);
/// a later مقرر of the same year does not stop it.
#[tokio::test]
async fn t_wz4_next_year_notice() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;

    let now = Utc::now();
    let ends = (now + Duration::days(200)).date_naive();
    let c = f
        .course_dated(
            "سورة الملك",
            Some(67),
            now + Duration::days(10),
            (now + Duration::days(30)).date_naive(),
            ends,
        )
        .await;
    let year: String = sqlx::query_scalar("SELECT academic_year FROM courses WHERE id = $1")
        .bind(c)
        .fetch_one(&f.pool)
        .await
        .unwrap();

    // 31 days before: none, at 09:00 and at 23:59 Muscat.
    f.run_jobs(muscat_nine(ends, -31)).await;
    f.run_jobs(muscat_nine(ends, -31) + Duration::minutes(14 * 60 + 59))
        .await;
    for u in [f.a, f.staff] {
        assert_eq!(f.next_year(u, c).await.0, 0, "{u:?}");
    }

    // Midnight Muscat of the 30th day before (20:00 UTC the day before).
    let first = muscat_nine(ends, -31) + Duration::hours(15);
    assert!(f.run_jobs(first).await >= 2);
    for u in [f.a, f.staff] {
        let (n, read, at) = f.next_year(u, c).await;
        assert_eq!((n, read, at), (1, false, Some(first)), "{u:?}");
    }
    for u in [f.sup, f.t1] {
        assert_eq!(f.next_year(u, c).await.0, 0, "{u:?}");
    }
    let row: (Value, String) = sqlx::query_as(
        "SELECT payload, kind FROM in_app_notifications WHERE user_id = $1 AND kind = 'course_next_year' \
         AND payload->>'course_id' = $2::text",
    )
    .bind(f.a.id)
    .bind(c)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        row.0,
        json!({
            "course_id": c,
            "course_name": "سورة الملك",
            "surah": 67,
            "academic_year": year,
            "teaching_ends_on": ends,
            "link": format!("/admin/courses/setup?from={c}"),
        })
    );
    // The list answer, as the website reads it.
    let r = f.get("/api/me/notifications?limit=5", f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let entry = r.json["items"]
        .as_array()
        .or_else(|| r.json.as_array())
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "course_next_year")
        .unwrap_or_else(|| panic!("{}", r.text))
        .clone();
    println!(
        "[wz4-entry] {}",
        serde_json::to_string_pretty(&entry).unwrap()
    );

    // Twice, and on later days: still one; a read entry stays read.
    f.run_jobs(first).await;
    sqlx::query(
        "UPDATE in_app_notifications SET read_at = $3 WHERE user_id = $1 AND kind = 'course_next_year' \
         AND payload->>'course_id' = $2::text",
    )
    .bind(f.a.id)
    .bind(c)
    .bind(first + Duration::hours(1))
    .execute(&f.pool)
    .await
    .unwrap();
    // (Per user: other tests of this binary may add staff users meanwhile.)
    f.run_jobs(muscat_nine(ends, -10)).await;
    f.run_jobs(muscat_nine(ends, 0)).await;
    assert_eq!(f.next_year(f.a, c).await, (1, true, Some(first)));
    assert_eq!(f.next_year(f.staff, c).await, (1, false, Some(first)));
    // A مشرفة المنصة who joins inside the window gets it at the next run.
    let late = user(&f.pool, "platform_staff").await;
    assert!(f.run_jobs(muscat_nine(ends, -5)).await >= 1);
    assert_eq!(f.next_year(late, c).await.0, 1);
    clean(&f.pool).await;

    // After the last teaching day: nothing for a مقرر that was not notified
    // (alone in the database, so only the window decides).
    let after = f
        .course_dated(
            "سورة مريم",
            Some(19),
            now,
            (now + Duration::days(20)).date_naive(),
            ends,
        )
        .await;
    f.run_jobs(muscat_nine(ends, 1)).await;
    f.run_jobs(muscat_nine(ends, 40)).await;
    assert_eq!(f.next_year(f.a, after).await.0, 0);
    f.run_jobs(muscat_nine(ends, 0)).await;
    assert_eq!(f.next_year(f.a, after).await.0, 1);
    clean(&f.pool).await;

    // Archived, and not published: none.
    let archived = f
        .course_dated(
            "سورة الحج",
            Some(22),
            now,
            (now + Duration::days(20)).date_naive(),
            ends,
        )
        .await;
    f.set_course(archived, "archived_at = NOW()").await;
    let draft = f
        .course_dated(
            "سورة النور",
            Some(24),
            now,
            (now + Duration::days(20)).date_naive(),
            ends,
        )
        .await;
    f.set_course(draft, "published_at = NULL").await;
    f.run_jobs(muscat_nine(ends, -30)).await;
    assert_eq!(f.next_year(f.a, archived).await.0, 0);
    assert_eq!(f.next_year(f.a, draft).await.0, 0);
    clean(&f.pool).await;

    // A newer مقرر in another year (a draft): none. Archived, it no longer
    // stops the notice.
    let this = f
        .course_dated(
            "سورة الملك",
            Some(67),
            now,
            (now + Duration::days(20)).date_naive(),
            ends,
        )
        .await;
    let next = f
        .course_dated(
            "سورة يس",
            Some(36),
            now + Duration::days(220),
            ends + Duration::days(60),
            ends + Duration::days(300),
        )
        .await;
    f.set_course(next, "published_at = NULL").await;
    f.run_jobs(muscat_nine(ends, -30)).await;
    assert_eq!(f.next_year(f.a, this).await.0, 0);
    // The draft itself is not published: none.
    assert_eq!(f.next_year(f.a, next).await.0, 0);
    f.set_course(next, "archived_at = NOW()").await;
    f.run_jobs(muscat_nine(ends, -29)).await;
    assert_eq!(f.next_year(f.a, this).await.0, 1);
    clean(&f.pool).await;

    // A later مقرر in the same year (only possible under "several") does not
    // stop the notice.
    let first_c = f
        .course_dated(
            "سورة الملك",
            Some(67),
            now,
            (now + Duration::days(20)).date_naive(),
            ends,
        )
        .await;
    let same_year = f
        .course_dated(
            "سورة يس",
            Some(36),
            now + Duration::days(30),
            (now + Duration::days(60)).date_naive(),
            ends + Duration::days(60),
        )
        .await;
    sqlx::query(
        "UPDATE courses SET academic_year = o.academic_year, academic_year_id = o.academic_year_id \
         FROM courses o WHERE courses.id = $1 AND o.id = $2",
    )
    .bind(same_year)
    .bind(first_c)
    .execute(&f.pool)
    .await
    .unwrap();
    f.run_jobs(muscat_nine(ends, -30)).await;
    assert_eq!(f.next_year(f.a, first_c).await.0, 1);
    clean(&f.pool).await;
}
