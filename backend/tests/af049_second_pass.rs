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
             plan_status) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(st.id)
        .bind(r.room)
        .bind(r.teacher)
        .bind(r.surah)
        .bind(r.from)
        .bind(r.to)
        .bind(r.grade)
        .bind(r.plan)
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
    f.add(going, rec(Some(r1), f.t1, 67, 1, 5).graded("good"))
        .await;
    f.add(going, rec(Some(r1), f.t1, 67, 6, 12).plan("completed"))
        .await;
    f.add(going, rec(Some(r1), f.t1, 67, 13, 20).plan("planned"))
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
