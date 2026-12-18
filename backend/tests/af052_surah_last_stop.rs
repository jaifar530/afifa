// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-052 fix 5: `surah_last_stop` on each row of
//! `GET /api/rooms/{id}/student-memory`.
//!
//! The row's `last_stop` is her newest graded or completed recitation in the
//! room, of any سورة. When that one is outside the مقرر's سورة the website
//! could not start the next turn after her place in the سورة, so each row
//! now also carries `surah_last_stop`: the same rule filtered to the سورة of
//! the series' مقرر, with the same shape (`{surah, ayah_end, at}`). It is
//! null in a free حلقة, under a مقرر with no سورة, and while she has none.
//! Who may read the address is unchanged, and only this room's recitations
//! count (as `last_stop`).
//!
//! Courses are global, so every test holds one lock and starts and ends by
//! deleting every course and course series (as the AF-049 suites do).
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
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
    /// The مشرفة of `t1` (not of `t2`).
    sup: U,
    t1: U,
    t2: U,
}

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM courses")
        .execute(pool)
        .await
        .unwrap();
}

async fn user(pool: &PgPool, role: &'static str) -> U {
    let (id, _) = insert_password_user(pool, role, PW).await;
    U { id, role }
}

fn year_name() -> String {
    format!("af052-{}", &Uuid::new_v4().simple().to_string()[..10])
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let cfg = default_config();
        let app = app(state(pool.clone(), cfg.clone()));
        let a = user(&pool, "admin").await;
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
            sup,
            t1,
            t2,
        })
    }

    async fn student(&self) -> U {
        user(&self.pool, "student").await
    }

    async fn get(&self, uri: &str, u: U) -> Reply {
        let token = maqraa::auth::jwt::create_token(u.id, u.role, &self.cfg.jwt_secret).unwrap();
        let bearer = format!("Bearer {token}");
        call(
            &self.app,
            Method::GET,
            uri,
            None,
            &[("authorization", &bearer), ("x-real-ip", "10.52.5.1")],
        )
        .await
    }

    /// A published مقرر made by SQL in a year of its own, teaching now.
    async fn course(&self, surah: Option<i16>) -> Uuid {
        let now = Utc::now();
        let opens = now - Duration::days(20);
        sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, \
             registration_closes_at, teaching_starts_on, teaching_ends_on, published_at, surah) \
             VALUES ('مقرر', $1, 'Asia/Muscat', $2, $3, $4, $5, NOW(), $6) RETURNING id",
        )
        .bind(year_name())
        .bind(opens)
        .bind(opens + Duration::days(7))
        .bind((now - Duration::days(5)).date_naive())
        .bind((now + Duration::days(60)).date_naive())
        .bind(surah)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// A confirmed series of `teacher` in `course`.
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

    async fn seat(&self, room: Uuid, st: U) {
        sqlx::query(
            "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
        )
        .bind(room)
        .bind(st.id)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// One recitation of `st` in `room`, `minutes_ago` minutes before now.
    #[allow(clippy::too_many_arguments)]
    async fn add(
        &self,
        st: U,
        room: Uuid,
        teacher: U,
        surah: i32,
        (from, to): (i32, i32),
        grade: Option<&str>,
        plan: Option<&str>,
        minutes_ago: i32,
    ) {
        sqlx::query(
            "INSERT INTO recitations (student_id, room_id, teacher_id, surah, ayah_start, ayah_end, grade, \
             plan_status, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW() - make_interval(mins => $9::int))",
        )
        .bind(st.id)
        .bind(room)
        .bind(teacher.id)
        .bind(surah)
        .bind(from)
        .bind(to)
        .bind(grade)
        .bind(plan)
        .bind(minutes_ago)
        .execute(&self.pool)
        .await
        .unwrap();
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
}

/// `(surah, ayah_end)` of a stop, or `None` when it is null.
fn stop(v: &Value) -> Option<(i64, i64)> {
    if v.is_null() {
        return None;
    }
    Some((
        v["surah"].as_i64().unwrap(),
        v["ayah_end"].as_i64().unwrap(),
    ))
}

#[tokio::test]
async fn surah_last_stop_follows_the_course_surah() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    clean(&f.pool).await;

    // A مقرر of سورة الملك (67, 30 آيات) and a series of t1.
    let course = f.course(Some(67)).await;
    let room = f.series(course, f.t1).await;

    // In the سورة up to 12, then a newer graded one in البقرة: the room's
    // `last_stop` is البقرة, `surah_last_stop` stays on الملك 12.
    let outside = f.student().await;
    f.seat(room, outside).await;
    f.add(outside, room, f.t1, 67, (1, 5), Some("excellent"), None, 50)
        .await;
    f.add(
        outside,
        room,
        f.t1,
        67,
        (6, 12),
        None,
        Some("completed"),
        40,
    )
    .await;
    f.add(outside, room, f.t1, 2, (1, 20), Some("good"), None, 10)
        .await;
    // A newer planned (ungraded) row in the سورة never counts.
    f.add(outside, room, f.t1, 67, (13, 20), None, Some("planned"), 5)
        .await;
    // An ungraded, unplanned row in the سورة never counts either.
    f.add(outside, room, f.t1, 67, (21, 25), None, None, 3)
        .await;
    // Her recitation of the سورة in another room (a free حلقة of t1) does
    // not count in this room (the scope of `last_stop`).
    let free = f.free_room(f.t1).await;
    f.seat(free, outside).await;
    f.add(outside, free, f.t1, 67, (1, 29), Some("excellent"), None, 1)
        .await;

    let m = f.memory(room, outside, f.t1).await;
    assert_eq!(stop(&m["last_stop"]), Some((2, 20)), "{m}");
    assert_eq!(stop(&m["surah_last_stop"]), Some((67, 12)), "{m}");
    assert!(m["surah_last_stop"]["at"].is_string(), "{m}");
    println!(
        "[af052-memory-outside] {}",
        serde_json::to_string_pretty(&m).unwrap()
    );

    // Her last one inside the سورة: both keys name it.
    let inside = f.student().await;
    f.seat(room, inside).await;
    f.add(inside, room, f.t1, 67, (1, 8), Some("good"), None, 5)
        .await;
    let m = f.memory(room, inside, f.t1).await;
    assert_eq!(stop(&m["last_stop"]), Some((67, 8)), "{m}");
    assert_eq!(stop(&m["surah_last_stop"]), Some((67, 8)), "{m}");
    assert_eq!(m["last_stop"]["at"], m["surah_last_stop"]["at"], "{m}");

    // Only outside the سورة, or only planned rows: null (the key is there).
    let only_other = f.student().await;
    f.seat(room, only_other).await;
    f.add(only_other, room, f.t1, 2, (1, 5), Some("good"), None, 5)
        .await;
    f.add(only_other, room, f.t1, 67, (1, 5), None, Some("planned"), 2)
        .await;
    let m = f.memory(room, only_other, f.t1).await;
    assert_eq!(stop(&m["last_stop"]), Some((2, 5)), "{m}");
    assert!(m.get("surah_last_stop").is_some(), "{m}");
    assert!(m["surah_last_stop"].is_null(), "{m}");

    // A fresh student: both null.
    let fresh = f.student().await;
    f.seat(room, fresh).await;
    let m = f.memory(room, fresh, f.t1).await;
    assert!(m["last_stop"].is_null(), "{m}");
    assert!(m["surah_last_stop"].is_null(), "{m}");

    // Her مشرفة and the admin read the same figures.
    for viewer in [f.sup, f.a] {
        let m = f.memory(room, outside, viewer).await;
        assert_eq!(stop(&m["surah_last_stop"]), Some((67, 12)), "{m}");
    }

    // Scope as today: another أميرة and another مشرفة are refused.
    let r = f
        .get(&format!("/api/rooms/{room}/student-memory"), f.t2)
        .await;
    assert!(
        matches!(r.status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
        "{} {}",
        r.status,
        r.text
    );
    let other_sup = user(&f.pool, "supervisor").await;
    let r = f
        .get(&format!("/api/rooms/{room}/student-memory"), other_sup)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    let r = f
        .get(&format!("/api/rooms/{room}/student-memory"), outside)
        .await;
    assert!(
        matches!(r.status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND),
        "{} {}",
        r.status,
        r.text
    );

    clean(&f.pool).await;
}

#[tokio::test]
async fn surah_last_stop_is_null_without_a_course_surah() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    clean(&f.pool).await;

    // A free حلقة: null even with graded recitations.
    let free = f.free_room(f.t1).await;
    let st = f.student().await;
    f.seat(free, st).await;
    f.add(st, free, f.t1, 67, (1, 10), Some("excellent"), None, 5)
        .await;
    let m = f.memory(free, st, f.t1).await;
    assert_eq!(stop(&m["last_stop"]), Some((67, 10)), "{m}");
    assert!(m.get("surah_last_stop").is_some(), "{m}");
    assert!(m["surah_last_stop"].is_null(), "{m}");

    // A مقرر with no سورة: null.
    let course = f.course(None).await;
    let room = f.series(course, f.t1).await;
    let st = f.student().await;
    f.seat(room, st).await;
    f.add(st, room, f.t1, 67, (1, 10), Some("good"), None, 5)
        .await;
    let m = f.memory(room, st, f.t1).await;
    assert_eq!(stop(&m["last_stop"]), Some((67, 10)), "{m}");
    assert!(m.get("surah_last_stop").is_some(), "{m}");
    assert!(m["surah_last_stop"].is_null(), "{m}");

    clean(&f.pool).await;
}
