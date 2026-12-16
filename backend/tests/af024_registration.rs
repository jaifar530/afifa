// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase C: student registration (study phase 2; R11, R15-R17, R20,
//! D12-D16, D22, D23; notes B3, B4, B10).
//!
//! Fixture: admin A; supervisors S1 (over T1) and S2 (over T2); teachers T1
//! and T2 at institution X, T3 with no supervisor; students made per test.
//! Every series is added by the admin (confirmed at once, every week
//! generated), so the default capacity of the course (15) applies.
//!
//! Courses are global (two that overlap are refused), so every test here
//! holds one lock and starts by deleting every course and course series.
//! Concurrency tests send real concurrent HTTP requests (`tokio::spawn` on a
//! multi-thread runtime) against one pool.
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Utc};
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
    s1: U,
    s2: U,
    t1: U,
    t2: U,
    t3: U,
    inst_x: String,
    place_x: Uuid,
}

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM courses").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM app_settings WHERE starts_with(key, 'role.')").execute(pool).await.unwrap();
}

async fn user(pool: &PgPool, role: &'static str) -> U {
    let (id, _) = insert_password_user(pool, role, PW).await;
    U { id, role }
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let mut cfg = default_config();
        cfg.notifications_enabled = true;
        let app = app(state(pool.clone(), cfg.clone()));
        let a = user(&pool, "admin").await;
        let s1 = user(&pool, "supervisor").await;
        let s2 = user(&pool, "supervisor").await;
        let t1 = user(&pool, "teacher").await;
        let t2 = user(&pool, "teacher").await;
        let t3 = user(&pool, "teacher").await;
        for (t, s) in [(t1, s1), (t2, s2)] {
            sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
                .bind(t.id)
                .bind(s.id)
                .execute(&pool)
                .await
                .unwrap();
        }
        let inst_x = format!("af24c_{}", &Uuid::new_v4().simple().to_string()[..8]);
        sqlx::query("INSERT INTO institutions (code, name_ar, kind) VALUES ($1, $2, 'university')")
            .bind(&inst_x)
            .bind(format!("جامعة {inst_x}"))
            .execute(&pool)
            .await
            .unwrap();
        for t in [t1, t2] {
            sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
                .bind(t.id)
                .bind(&inst_x)
                .execute(&pool)
                .await
                .unwrap();
        }
        let place_x: Uuid =
            sqlx::query_scalar("INSERT INTO places (institution_code, name_ar) VALUES ($1, 'القاعة ٣') RETURNING id")
                .bind(&inst_x)
                .fetch_one(&pool)
                .await
                .unwrap();
        Some(Fx { pool, cfg, app, a, s1, s2, t1, t2, t3, inst_x, place_x })
    }

    /// A student who finished the profile step: she has an institution
    /// (`inst_x`, no e-mail domains, so the university check does not apply).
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

    /// A student with no institution at all (never finished the profile step).
    async fn bare_student(&self) -> U {
        user(&self.pool, "student").await
    }

    async fn students(&self, n: usize) -> Vec<U> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.student().await);
        }
        out
    }

    fn token(&self, u: U) -> String {
        maqraa::auth::jwt::create_token(u.id, u.role, &self.cfg.jwt_secret).unwrap()
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, u: U) -> Reply {
        let bearer = format!("Bearer {}", self.token(u));
        call(&self.app, method, uri, body, &[("authorization", &bearer), ("x-real-ip", "10.24.3.1")]).await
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

    async fn delete(&self, uri: &str, u: U) -> Reply {
        self.req(Method::DELETE, uri, None, u).await
    }

    /// A published course, written directly; teaching from day 10 for 8 weeks.
    async fn course_at(&self, opens: DateTime<Utc>, closes: DateTime<Utc>) -> Uuid {
        let today = Utc::now().date_naive();
        let starts = today + Duration::days(10);
        let ends = starts + Duration::days(55);
        sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at) \
             VALUES ('سورة مريم', '2026/2027', 'Asia/Muscat', $1, $2, $3, $4, NOW()) RETURNING id",
        )
        .bind(opens)
        .bind(closes)
        .bind(starts)
        .bind(ends)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Registration open now (since an hour, for five days).
    async fn open_course(&self) -> Uuid {
        let now = Utc::now();
        self.course_at(now - Duration::hours(1), now + Duration::days(5)).await
    }

    async fn set_window(&self, course: Uuid, opens: DateTime<Utc>, closes: DateTime<Utc>) {
        sqlx::query("UPDATE courses SET registration_opens_at = $2, registration_closes_at = $3 WHERE id = $1")
            .bind(course)
            .bind(opens)
            .bind(closes)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn close_window(&self, course: Uuid) {
        let now = Utc::now();
        self.set_window(course, now - Duration::days(3), now - Duration::minutes(1)).await;
    }

    /// A confirmed series of `teacher`, added by the admin.
    async fn series(&self, course: Uuid, teacher: U, weekday: i16, start: i16, in_person: bool) -> Uuid {
        let mut body = json!({ "teacher_id": teacher.id, "weekday": weekday, "start_minute": start,
                               "delivery_mode": if in_person { "in_person" } else { "online" } });
        if in_person {
            body["place_id"] = json!(self.place_x);
        }
        let r = self.post(&format!("/api/courses/{course}/series"), body, self.a).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        r.json["id"].as_str().unwrap().parse().unwrap()
    }

    async fn capacity(&self, room: Uuid, n: i32, by: U) -> Reply {
        self.put(&format!("/api/series/{room}/capacity"), json!({ "max_students": n }), by).await
    }

    async fn subscribe(&self, room: Uuid, s: U) -> Reply {
        self.post(&format!("/api/series/{room}/subscribe"), json!({}), s).await
    }

    async fn switch(&self, room: Uuid, s: U) -> Reply {
        self.post(&format!("/api/series/{room}/switch"), json!({}), s).await
    }

    async fn approved(&self, room: Uuid) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM enrollments WHERE room_id = $1 AND status = 'approved'")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// Her pending or approved rows in the course's series.
    async fn seats_in_course(&self, s: U, course: Uuid) -> Vec<Uuid> {
        sqlx::query_scalar(
            "SELECT e.room_id FROM enrollments e JOIN rooms r ON r.id = e.room_id \
             WHERE e.student_id = $1 AND r.course_id = $2 AND e.status IN ('pending', 'approved')",
        )
        .bind(s.id)
        .bind(course)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn status_in(&self, room: Uuid, s: U) -> Option<String> {
        sqlx::query_scalar("SELECT status FROM enrollments WHERE room_id = $1 AND student_id = $2")
            .bind(room)
            .bind(s.id)
            .fetch_optional(&self.pool)
            .await
            .unwrap()
    }

    async fn mails(&self, template: &str, u: U) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE template_key = $1 AND recipient_user_id = $2")
            .bind(template)
            .bind(u.id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// A free halaqah of `teacher` (no course), public and open.
    async fn free_room(&self, teacher: U, max: i32, requires_approval: bool) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO rooms (id, name, teacher_id, max_students, is_public, enrollment_open, requires_approval) \
             VALUES (gen_random_uuid(), 'حلقة حرة', $1, $2, true, true, $3) RETURNING id",
        )
        .bind(teacher.id)
        .bind(max)
        .bind(requires_approval)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn share_link(&self, room: Uuid, kind: &str, by: U, auto_approve: bool) -> String {
        let token = format!("af24c{}", Uuid::new_v4().simple());
        sqlx::query(
            "INSERT INTO share_links (token, target_type, target_id, created_by, auto_approve) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&token)
        .bind(kind)
        .bind(room)
        .bind(by.id)
        .bind(auto_approve)
        .execute(&self.pool)
        .await
        .unwrap();
        token
    }
}

fn code(r: &Reply) -> &str {
    r.json["code"].as_str().unwrap_or("")
}

/// Sends every request at once (spawned tasks on the multi-thread runtime)
/// and returns the replies in order.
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

/// 16 students race for 15 seats: exactly 15 get in and one is told
/// `series_full`; the supervisor raises the quota to 16 (never below the
/// count, never by the أميرة) and the last one enters.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn t_race_16_students_for_15_seats() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    let students = f.students(16).await;
    let replies = all_at_once(16, |i| {
        let f = f.clone();
        let s = students[i];
        async move { f.subscribe(room, s).await }
    })
    .await;
    let ok = replies.iter().filter(|r| r.status == StatusCode::CREATED).count();
    let full: Vec<&Reply> = replies.iter().filter(|r| code(r) == "series_full").collect();
    assert_eq!(ok, 15, "{:?}", replies.iter().map(|r| &r.text).collect::<Vec<_>>());
    assert_eq!(full.len(), 1);
    assert_eq!(full[0].status, StatusCode::CONFLICT);
    assert_eq!(f.approved(room).await, 15);
    let last = students[replies.iter().position(|r| code(r) == "series_full").unwrap()];

    // The أميرة cannot raise it; nobody can lower it below the count.
    let r = f.capacity(room, 16, f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "capacity_locked"), "{}", r.text);
    let r = f.capacity(room, 14, f.s1).await;
    assert_eq!(code(&r), "capacity_below_count", "{}", r.text);
    // Another supervisor: out of scope.
    let r = f.capacity(room, 16, f.s2).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    let r = f.capacity(room, 16, f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["max_students"], json!(16));
    let r = f.subscribe(room, last).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(f.approved(room).await, 16);
    // Full again: greyed on the page, refused.
    let late = f.student().await;
    let r = f.subscribe(room, late).await;
    assert_eq!(code(&r), "series_full");
    let page = f.get("/api/courses/current/series-choice", late).await;
    let row = &page.json["series"][0];
    assert_eq!(row["full"], json!(true), "{}", page.text);
    assert_eq!(row["seats_left"], json!(0));
    // Every seat is approved at once (no approval step) and confirmed by e-mail.
    assert_eq!(f.mails("series_subscribed", last).await, 1);
    let class: String = sqlx::query_scalar(
        "SELECT email_class FROM notifications WHERE template_key = 'series_subscribed' AND recipient_user_id = $1",
    )
    .bind(last.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(class, "change");
}

/// Outside the window: refused before (`registration_not_open`, with the
/// opening instant) and after (`registration_closed`), over HTTP and at the
/// exact boundary instants through the library (`now` moved).
#[tokio::test]
async fn t_window_before_after_and_exact_boundaries() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let now = Utc::now();
    let opens = now + Duration::days(2);
    let c = f.course_at(opens, now + Duration::days(9)).await;
    let room = f.series(c, f.t1, 0, 9 * 60, false).await;
    let s = f.student().await;
    let r = f.subscribe(room, s).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "registration_not_open"), "{}", r.text);
    assert!(r.json["opens_at"].is_string(), "{}", r.text);
    // The page shows the list read-only, with the opening date.
    let page = f.get("/api/courses/current/series-choice", s).await;
    assert_eq!(page.json["window"], json!("not_open"), "{}", page.text);
    assert_eq!(page.json["can_subscribe"], json!(false));
    assert_eq!(page.json["series"].as_array().unwrap().len(), 1);
    assert!(page.json["course"]["registration_opens_at"].is_string());

    f.close_window(c).await;
    let r = f.subscribe(room, s).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "registration_closed"), "{}", r.text);
    // The old join route and a share link answer the same.
    let r = f.post(&format!("/api/rooms/{room}/join"), json!({}), s).await;
    assert_eq!(code(&r), "registration_closed", "{}", r.text);
    let token = f.share_link(room, "halaqah", f.t1, false).await;
    let r = f.post(&format!("/api/share-links/{token}/accept"), json!({}), s).await;
    assert_eq!(code(&r), "registration_closed", "{}", r.text);
    assert_eq!(f.status_in(room, s).await, None);

    // Exact instants: opens at `registration_opens_at`, closes at
    // `registration_closes_at` (exclusive).
    f.set_window(c, Utc::now() + Duration::days(1), Utc::now() + Duration::days(4)).await;
    let micro = Duration::microseconds(1);
    let try_at = |s: U, at: DateTime<Utc>| {
        let pool = f.pool.clone();
        async move {
            let mut tx = pool.begin().await.unwrap();
            let r = maqraa::courses::registration::subscribe(&mut tx, s.id, room, "self_join", at).await;
            let out = match r {
                Ok(_) => "ok".to_string(),
                Err(maqraa::courses::registration::SeatError::Refused(x)) => x.code.to_string(),
                Err(e) => panic!("{e:?}"),
            };
            tx.commit().await.unwrap();
            out
        }
    };
    let (s1, s2, s3, s4) = (f.student().await, f.student().await, f.student().await, f.student().await);
    // Postgres keeps microseconds: the instants below are exact.
    let o: DateTime<Utc> = sqlx::query_scalar("SELECT registration_opens_at FROM courses WHERE id = $1")
        .bind(c)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let cl: DateTime<Utc> = sqlx::query_scalar("SELECT registration_closes_at FROM courses WHERE id = $1")
        .bind(c)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(try_at(s1, o - micro).await, "registration_not_open");
    assert_eq!(try_at(s1, o).await, "ok");
    assert_eq!(try_at(s2, cl - micro).await, "ok");
    assert_eq!(try_at(s3, cl).await, "registration_closed");
    assert_eq!(try_at(s4, cl + micro).await, "registration_closed");
}

/// A subscribed student's second subscribe is refused (another series:
/// `already_in_series` naming hers; the same: `already_enrolled`), also
/// through the old join route and a share link.
#[tokio::test]
async fn t_second_subscribe_refused() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let b = f.series(c, f.t2, 1, 17 * 60, false).await;
    let s = f.student().await;
    assert_eq!(f.subscribe(a, s).await.status, StatusCode::CREATED);
    let r = f.subscribe(b, s).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "already_in_series"), "{}", r.text);
    assert_eq!(r.json["series_id"], json!(a.to_string()));
    let r = f.subscribe(a, s).await;
    assert_eq!(code(&r), "already_enrolled", "{}", r.text);
    let r = f.post(&format!("/api/rooms/{b}/join"), json!({}), s).await;
    assert_eq!(code(&r), "already_in_series", "{}", r.text);
    let token = f.share_link(b, "invite", f.t2, true).await;
    let r = f.post(&format!("/api/share-links/{token}/accept"), json!({}), s).await;
    assert_eq!(code(&r), "already_in_series", "{}", r.text);
    assert_eq!(f.seats_in_course(s, c).await, vec![a]);
}

/// The same student sends two subscribes to two different series at the
/// same moment: exactly one seat (ten rounds).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t_two_subscribes_at_once_one_seat() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let b = f.series(c, f.t2, 1, 17 * 60, false).await;
    f.capacity(a, 50, f.a).await;
    f.capacity(b, 50, f.a).await;
    for _ in 0..10 {
        let s = f.student().await;
        let rooms = [a, b];
        let replies = all_at_once(2, |i| {
            let f = f.clone();
            let room = rooms[i];
            async move { f.subscribe(room, s).await }
        })
        .await;
        let mut got: Vec<(StatusCode, String)> = replies.iter().map(|r| (r.status, code(r).to_string())).collect();
        got.sort();
        assert_eq!(
            got,
            vec![(StatusCode::CREATED, String::new()), (StatusCode::CONFLICT, "already_in_series".into())],
            "{:?}",
            replies.iter().map(|r| &r.text).collect::<Vec<_>>()
        );
        assert_eq!(f.seats_in_course(s, c).await.len(), 1);
    }
}

/// A switch frees the old seat at once (another student takes it), is one
/// step (never two, never none), and is confirmed by e-mail.
#[tokio::test]
async fn t_switch_frees_the_old_seat() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let b = f.series(c, f.t2, 1, 17 * 60, true).await;
    f.capacity(a, 1, f.a).await;
    let (x, y) = (f.student().await, f.student().await);
    assert_eq!(f.subscribe(a, x).await.status, StatusCode::CREATED);
    assert_eq!(code(&f.subscribe(a, y).await), "series_full");
    // Fix pass 1 (finding 2): one seat mail an hour per student; the
    // subscription took it, so move it an hour back to see the switch mail.
    sqlx::query("UPDATE mail_throttle SET last_at = last_at - interval '1 hour' WHERE throttle_key = $1")
        .bind(format!("seat_mail:{}", x.id))
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.switch(b, x).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["left_room_id"], json!(a.to_string()));
    assert_eq!(f.seats_in_course(x, c).await, vec![b]);
    let via: String = sqlx::query_scalar("SELECT enrolled_via FROM enrollments WHERE room_id = $1 AND student_id = $2")
        .bind(b)
        .bind(x.id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(via, "series_switch");
    // Her attendance rows moved with her.
    let left_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM session_attendance sa JOIN sessions s ON s.id = sa.session_id \
         WHERE s.room_id = $1 AND sa.student_id = $2",
    )
    .bind(a)
    .bind(x.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(left_rows, 0);
    let new_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM session_attendance sa JOIN sessions s ON s.id = sa.session_id \
         WHERE s.room_id = $1 AND sa.student_id = $2",
    )
    .bind(b)
    .bind(x.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(new_rows > 0);
    // The freed seat is taken at once.
    assert_eq!(f.subscribe(a, y).await.status, StatusCode::CREATED);
    assert_eq!(f.mails("series_switched", x).await, 1);
    let body: String = sqlx::query_scalar(
        "SELECT body_text FROM notifications WHERE template_key = 'series_switched' AND recipient_user_id = $1",
    )
    .bind(x.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(body.contains("القاعة ٣"), "the place of the in-person series: {body}");
    // To her own series, or with no series: refused.
    assert_eq!(code(&f.switch(b, x).await), "already_enrolled");
    let z = f.student().await;
    assert_eq!(code(&f.switch(b, z).await), "not_in_series");
    // Outside the window: refused, she stays.
    f.close_window(c).await;
    let r = f.switch(a, x).await;
    assert_eq!(code(&r), "registration_closed", "{}", r.text);
    assert_eq!(f.seats_in_course(x, c).await, vec![b]);
}

/// A switch to a full series is refused and she keeps her seat.
#[tokio::test]
async fn t_switch_to_full_keeps_her_seat() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let b = f.series(c, f.t2, 1, 17 * 60, false).await;
    f.capacity(b, 1, f.a).await;
    let (x, y) = (f.student().await, f.student().await);
    assert_eq!(f.subscribe(a, x).await.status, StatusCode::CREATED);
    assert_eq!(f.subscribe(b, y).await.status, StatusCode::CREATED);
    let r = f.switch(b, x).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "series_full"), "{}", r.text);
    assert_eq!(f.seats_in_course(x, c).await, vec![a]);
    assert_eq!(f.approved(b).await, 1);
    assert_eq!(f.mails("series_switched", x).await, 0);
}

/// A switch and a subscribe race for the last seat: exactly one gets it; a
/// switch that lost leaves her where she was (ten rounds).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t_switch_and_subscribe_race_for_the_last_seat() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    f.capacity(a, 100, f.a).await;
    for round in 0..10 {
        // AF-046 phase B2: an hour apart each round (rounds 7-9 reuse a
        // weekday, and two of her series may not share an hour).
        let b = f.series(c, f.t2, round % 7, 6 * 60 + round * 60, false).await;
        f.capacity(b, 1, f.a).await;
        let (x, y) = (f.student().await, f.student().await);
        assert_eq!(f.subscribe(a, x).await.status, StatusCode::CREATED);
        let replies = all_at_once(2, |i| {
            let f = f.clone();
            async move {
                if i == 0 {
                    f.switch(b, x).await
                } else {
                    f.subscribe(b, y).await
                }
            }
        })
        .await;
        let wins = replies.iter().filter(|r| r.status.is_success()).count();
        assert_eq!(wins, 1, "{:?}", replies.iter().map(|r| &r.text).collect::<Vec<_>>());
        assert!(replies.iter().any(|r| code(r) == "series_full"));
        assert_eq!(f.approved(b).await, 1);
        let xs = f.seats_in_course(x, c).await;
        assert_eq!(xs.len(), 1);
        if replies[0].status.is_success() {
            assert_eq!(xs, vec![b]);
            assert!(f.seats_in_course(y, c).await.is_empty());
        } else {
            assert_eq!(xs, vec![a], "a switch that lost leaves her where she was");
            assert_eq!(f.seats_in_course(y, c).await, vec![b]);
        }
    }
}

/// Staff add: a student who already has a series → `already_in_series`
/// with her series and enrolment (the pointer to «نقل»); late students after
/// the window by the admin and a مشرفة in scope; capacity applies; the أميرة
/// does not add; a draft is not a target.
#[tokio::test]
async fn t_staff_add_rules() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let a2 = f.series(c, f.t1, 2, 18 * 60, false).await;
    let b = f.series(c, f.t2, 1, 17 * 60, false).await;
    let s = f.student().await;
    let add = |room: Uuid, s: U, by: U| {
        let f = f.clone();
        async move { f.post(&format!("/api/rooms/{room}/enrollments"), json!({ "student_id": s.id }), by).await }
    };
    assert_eq!(f.subscribe(a, s).await.status, StatusCode::CREATED);
    let mine: Uuid = sqlx::query_scalar("SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2")
        .bind(a)
        .bind(s.id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = add(b, s, f.a).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "already_in_series"), "{}", r.text);
    assert_eq!(r.json["series_id"], json!(a.to_string()));
    assert_eq!(r.json["enrollment_id"], json!(mine.to_string()));
    assert!(r.json["message"].as_str().unwrap().contains("نقل"));
    let r = add(a, s, f.a).await;
    assert_eq!(code(&r), "duplicate_enrollment", "{}", r.text);
    // Her supervisor (S1 sees her: she is in T1's series) is refused the same way.
    let r = add(a2, s, f.s1).await;
    assert_eq!(code(&r), "already_in_series", "{}", r.text);

    // After the window: late students.
    f.close_window(c).await;
    let late = f.student().await;
    let r = add(b, late, f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    // The أميرة does not add students to a course series.
    let late2 = f.student().await;
    let r = add(a, late2, f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "teacher_enroll_forbidden"), "{}", r.text);
    // A مشرفة adds a student of her scope; one she cannot see is 404.
    let r = add(a2, late2, f.s1).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    // S2 sees `late` (in T2's series b); she cannot add her to a second one.
    let b2 = f.series(c, f.t2, 3, 10 * 60, false).await;
    let r = add(b2, late, f.s2).await;
    assert_eq!(code(&r), "already_in_series", "{}", r.text);
    // Capacity applies to staff.
    f.capacity(a2, 1, f.a).await;
    assert_eq!(add(a2, late2, f.a).await.status, StatusCode::CREATED);
    let late3 = f.student().await;
    let r = add(a2, late3, f.a).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "series_full"), "{}", r.text);
    // A draft series is no target.
    let draft: Uuid = sqlx::query_scalar(
        "INSERT INTO rooms (id, name, teacher_id, course_id, series_state, series_weekday, series_start_minute, \
         series_duration_minutes) VALUES (gen_random_uuid(), 'مسودة', $1, $2, 'draft', 4, 600, 60) RETURNING id",
    )
    .bind(f.t3.id)
    .bind(c)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let r = add(draft, late3, f.a).await;
    assert_eq!(code(&r), "series_not_confirmed", "{}", r.text);
    // Read-only once the course is finished.
    sqlx::query("UPDATE courses SET archived_at = NOW() WHERE id = $1").bind(c).execute(&f.pool).await.unwrap();
    let r = add(b, late3, f.a).await;
    assert_eq!(code(&r), "course_read_only", "{}", r.text);
}

/// AF-019 move keeps one series: inside a course a move swaps her seat;
/// into a series of a course where she holds another seat it is refused;
/// a full target is `series_full`; after the window staff still move.
#[tokio::test]
async fn t_move_keeps_one_series() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let a2 = f.series(c, f.t1, 2, 18 * 60, false).await;
    let s = f.student().await;
    assert_eq!(f.subscribe(a, s).await.status, StatusCode::CREATED);
    let enrolment = |room: Uuid, s: U| {
        let pool = f.pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2")
                .bind(room)
                .bind(s.id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    f.close_window(c).await;
    // After the window her مشرفة moves her (both series of her أميرة T1).
    let e = enrolment(a, s).await;
    let r = f.post(&format!("/api/rooms/{a}/enrollments/{e}/move"), json!({ "to_room_id": a2 }), f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.seats_in_course(s, c).await, vec![a2]);
    // From a free halaqah into a course series while she holds a seat there.
    let free = f.free_room(f.t1, 20, false).await;
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
        .bind(free)
        .bind(s.id)
        .execute(&f.pool)
        .await
        .unwrap();
    let e_free = enrolment(free, s).await;
    let r = f.post(&format!("/api/rooms/{free}/enrollments/{e_free}/move"), json!({ "to_room_id": a }), f.a).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "already_in_series"), "{}", r.text);
    assert_eq!(r.json["series_id"], json!(a2.to_string()));
    assert_eq!(f.status_in(free, s).await.as_deref(), Some("approved"), "nothing moved");
    // A full course target.
    f.capacity(a, 1, f.a).await;
    let other = f.student().await;
    let r = f.post(&format!("/api/rooms/{a}/enrollments"), json!({ "student_id": other.id }), f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let e2 = enrolment(a2, s).await;
    let r = f.post(&format!("/api/rooms/{a2}/enrollments/{e2}/move"), json!({ "to_room_id": a }), f.a).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "series_full"), "{}", r.text);
    assert_eq!(f.seats_in_course(s, c).await, vec![a2]);
    // Out of a course series into a free halaqah: allowed (free rooms are not counted).
    let free2 = f.free_room(f.t1, 20, false).await;
    let r = f.post(&format!("/api/rooms/{a2}/enrollments/{e2}/move"), json!({ "to_room_id": free2 }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(f.seats_in_course(s, c).await.is_empty());
}

/// A share link and the old join route on a course series follow the rules:
/// no approval (even a teacher's link), one series, window; her own series'
/// link still opens it after the window. A direct add on a course room too
/// (see `t_staff_add_rules`).
#[tokio::test]
async fn t_share_link_and_join_on_a_course_series() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let b = f.series(c, f.t2, 1, 17 * 60, false).await;
    let (x, y) = (f.student().await, f.student().await);
    let link_a = f.share_link(a, "halaqah", f.t1, false).await;
    let r = f.post(&format!("/api/share-links/{link_a}/accept"), json!({}), x).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["enrollment_status"], json!("approved"));
    assert_eq!(r.json["joined"], json!(true));
    assert_eq!(f.mails("series_subscribed", x).await, 1);
    // A link of another series: one series only.
    let link_b = f.share_link(b, "invite", f.t2, true).await;
    let r = f.post(&format!("/api/share-links/{link_b}/accept"), json!({}), x).await;
    assert_eq!(code(&r), "already_in_series", "{}", r.text);
    // The old join route is a subscribe.
    let r = f.post(&format!("/api/rooms/{b}/join"), json!({}), y).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["status"], json!("approved"));
    // A session link of the series.
    let session: Uuid = sqlx::query_scalar("SELECT id FROM sessions WHERE room_id = $1 ORDER BY scheduled_at LIMIT 1")
        .bind(a)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let link_s = f.share_link(session, "session", f.t1, false).await;
    let r = f.post(&format!("/api/share-links/{link_s}/accept"), json!({}), y).await;
    assert_eq!(code(&r), "already_in_series", "{}", r.text);
    // After the window her own link still opens her series.
    f.close_window(c).await;
    let r = f.post(&format!("/api/share-links/{link_a}/accept"), json!({}), x).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["enrollment_status"], json!("approved"));
    assert_eq!(r.json["joined"], json!(false));
}

/// Approval of a pending row cannot create a second seat: the index refuses
/// a second active row in the course whatever writes it, its violation is
/// answered `already_in_series` (never a 500), and the approval itself counts
/// the seats under the lock.
#[tokio::test]
async fn t_approval_of_pending_row_cannot_create_a_second() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let b = f.series(c, f.t2, 1, 17 * 60, false).await;
    let x = f.student().await;
    // A pending row in A (made by hand: a course series has no approval step).
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'pending')")
        .bind(a)
        .bind(x.id)
        .execute(&f.pool)
        .await
        .unwrap();
    let course_id: Option<Uuid> =
        sqlx::query_scalar("SELECT course_id FROM enrollments WHERE room_id = $1 AND student_id = $2")
            .bind(a)
            .bind(x.id)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(course_id, Some(c), "the trigger fills enrollments.course_id");
    // A second active row in the course, by hand: the index refuses it.
    let err = sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
        .bind(b)
        .bind(x.id)
        .execute(&f.pool)
        .await
        .unwrap_err();
    let db = err.as_database_error().unwrap();
    assert_eq!(db.code().as_deref(), Some("23505"));
    assert_eq!(db.constraint(), Some("enrollments_one_series_per_course"));
    match maqraa::courses::registration::map_unique(err, maqraa::courses::registration::Asker::Staff) {
        maqraa::courses::registration::SeatError::Refused(r) => assert_eq!(r.code, "already_in_series"),
        other => panic!("{other:?}"),
    }
    // Every API path answers already_in_series while the pending row stands.
    assert_eq!(code(&f.subscribe(b, x).await), "already_in_series");
    let r = f.post(&format!("/api/rooms/{b}/enrollments"), json!({ "student_id": x.id }), f.a).await;
    assert_eq!(code(&r), "already_in_series", "{}", r.text);
    // Updating a rejected row in B back to pending: refused too.
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'rejected')")
        .bind(b)
        .bind(x.id)
        .execute(&f.pool)
        .await
        .unwrap();
    let err = sqlx::query("UPDATE enrollments SET status = 'pending' WHERE room_id = $1 AND student_id = $2")
        .bind(b)
        .bind(x.id)
        .execute(&f.pool)
        .await
        .unwrap_err();
    assert_eq!(err.as_database_error().unwrap().constraint(), Some("enrollments_one_series_per_course"));
    // The approval of her one pending row works, under the rules.
    let pending: Uuid =
        sqlx::query_scalar("SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2")
            .bind(a)
            .bind(x.id)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    f.capacity(a, 1, f.a).await;
    let y = f.student().await;
    assert_eq!(f.subscribe(a, y).await.status, StatusCode::CREATED);
    let r = f.put(&format!("/api/rooms/{a}/enrollments/{pending}/approve"), json!({}), f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "series_full"), "{}", r.text);
    f.capacity(a, 2, f.a).await;
    let r = f.put(&format!("/api/rooms/{a}/enrollments/{pending}/approve"), json!({}), f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.seats_in_course(x, c).await, vec![a]);
    let r = f.put(&format!("/api/rooms/{a}/enrollments/{pending}/approve"), json!({}), f.t1).await;
    assert_eq!(code(&r), "not_pending", "{}", r.text);
    // A room that joins a course later: its enrolments follow (second trigger).
    let free = f.free_room(f.t3, 10, false).await;
    let z = f.student().await;
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
        .bind(free)
        .bind(z.id)
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE rooms SET course_id = $2, series_state = 'confirmed', series_weekday = 0, \
         series_start_minute = 600, series_duration_minutes = 60 WHERE id = $1",
    )
    .bind(free)
    .bind(c)
    .execute(&f.pool)
    .await
    .unwrap();
    let followed: Option<Uuid> = sqlx::query_scalar("SELECT course_id FROM enrollments WHERE room_id = $1")
        .bind(free)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(followed, Some(c));
}

/// Rooms outside any مقرر keep today's behaviour exactly: approval step,
/// `room_full`, several at once, the old leave, share links, and a student
/// with a course series still joins a free halaqah.
#[tokio::test]
async fn t_free_rooms_unchanged() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let with_approval = f.free_room(f.t3, 1, true).await;
    let open = f.free_room(f.t3, 1, false).await;
    let open2 = f.free_room(f.t3, 5, false).await;
    let (x, y) = (f.student().await, f.student().await);
    assert_eq!(f.subscribe(a, x).await.status, StatusCode::CREATED);
    let r = f.post(&format!("/api/rooms/{with_approval}/join"), json!({}), x).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["status"], json!("pending"));
    let r = f.post(&format!("/api/rooms/{open}/join"), json!({}), x).await;
    assert_eq!(r.json["status"], json!("approved"), "{}", r.text);
    let r = f.post(&format!("/api/rooms/{open2}/join"), json!({}), x).await;
    assert_eq!(r.json["status"], json!("approved"), "{}", r.text);
    let r = f.post(&format!("/api/rooms/{open}/join"), json!({}), y).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "room_full"), "{}", r.text);
    let r = f.post(&format!("/api/rooms/{open}/join"), json!({}), x).await;
    assert_eq!(code(&r), "already_enrolled");
    // Free rooms carry no course and send no series mail.
    let nulls: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM enrollments WHERE student_id = $1 AND course_id IS NULL",
    )
    .bind(x.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(nulls, 3);
    assert_eq!(f.mails("series_subscribed", x).await, 1, "only the course series");
    // The new routes refuse a free room; the old leave works as before.
    let r = f.subscribe(open2, y).await;
    assert_eq!(code(&r), "not_a_series", "{}", r.text);
    let r = f.delete(&format!("/api/rooms/{open2}/my-enrollment"), x).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    let r = f.delete(&format!("/api/rooms/{open2}/my-enrollment"), x).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    // A link with approval still asks for it.
    let token = f.share_link(with_approval, "halaqah", f.t3, false).await;
    let r = f.post(&format!("/api/share-links/{token}/accept"), json!({}), y).await;
    assert_eq!(r.json["enrollment_status"], json!("pending"), "{}", r.text);
    // Staff add and move between free rooms: unchanged codes.
    let r = f.post(&format!("/api/rooms/{open}/enrollments"), json!({ "student_id": y.id }), f.a).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "room_full"), "{}", r.text);
    let r = f.post(&format!("/api/rooms/{open2}/enrollments"), json!({ "student_id": y.id }), f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let r = f.post(&format!("/api/rooms/{open2}/enrollments"), json!({ "student_id": y.id }), f.a).await;
    assert_eq!(code(&r), "duplicate_enrollment", "{}", r.text);
    let e: Uuid = sqlx::query_scalar("SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2")
        .bind(open2)
        .bind(y.id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f.post(&format!("/api/rooms/{open2}/enrollments/{e}/move"), json!({ "to_room_id": open }), f.a).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "room_full"), "{}", r.text);
}

/// She leaves inside the window (the seat is free at once); outside it only
/// staff remove her.
#[tokio::test]
async fn t_leave_inside_the_window_only() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let (x, y) = (f.student().await, f.student().await);
    assert_eq!(f.subscribe(a, x).await.status, StatusCode::CREATED);
    let r = f.post(&format!("/api/series/{a}/leave"), json!({}), x).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert!(f.seats_in_course(x, c).await.is_empty());
    assert_eq!(f.subscribe(a, x).await.status, StatusCode::CREATED);
    assert_eq!(f.subscribe(a, y).await.status, StatusCode::CREATED);
    f.close_window(c).await;
    let r = f.post(&format!("/api/series/{a}/leave"), json!({}), x).await;
    assert_eq!(code(&r), "registration_closed", "{}", r.text);
    let r = f.delete(&format!("/api/rooms/{a}/my-enrollment"), x).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "registration_closed"), "{}", r.text);
    assert_eq!(f.seats_in_course(x, c).await, vec![a]);
    // Staff still remove.
    let e: Uuid = sqlx::query_scalar("SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2")
        .bind(a)
        .bind(y.id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f.delete(&format!("/api/rooms/{a}/enrollments/{e}"), f.a).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    // Only students use the seat routes.
    let r = f.subscribe(a, f.t2).await;
    assert_eq!(code(&r), "students_only");
}

/// A student whose university e-mail check is pending cannot subscribe or
/// switch (phase A's gate); the page says so.
#[tokio::test]
async fn t_university_check_pending_refused() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    sqlx::query(
        "INSERT INTO app_settings (key, value) VALUES ('university_email_check', 'true'::jsonb) \
         ON CONFLICT (key) DO UPDATE SET value = 'true'::jsonb",
    )
    .execute(&f.pool)
    .await
    .unwrap();
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let b = f.series(c, f.t2, 1, 17 * 60, false).await;
    let inst = format!("af24cu_{}", &Uuid::new_v4().simple().to_string()[..8]);
    sqlx::query("INSERT INTO institutions (code, name_ar, kind, email_domains) VALUES ($1, $3, 'university', $2)")
        .bind(&inst)
        .bind(vec![format!("{inst}.edu.om").replace('_', "-")])
        .bind(format!("جامعة {inst}"))
        .execute(&f.pool)
        .await
        .unwrap();
    let s = f.student().await;
    assert_eq!(f.subscribe(a, s).await.status, StatusCode::CREATED, "not pending yet");
    sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
        .bind(s.id)
        .bind(&inst)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.switch(b, s).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "university_email_required"), "{}", r.text);
    let p = f.student().await;
    sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
        .bind(p.id)
        .bind(&inst)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.subscribe(a, p).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "university_email_required"), "{}", r.text);
    let r = f.post(&format!("/api/rooms/{b}/join"), json!({}), p).await;
    assert_eq!(code(&r), "university_email_required", "{}", r.text);
    let page = f.get("/api/courses/current/series-choice", p).await;
    assert_eq!(page.json["university_email_required"], json!(true), "{}", page.text);
    assert_eq!(page.json["can_subscribe"], json!(false));
    assert!(f.seats_in_course(p, c).await.is_empty());
}

/// Walk fix: while the check is on, a student who never chose an institution
/// (she skipped the website's profile step and called the API) cannot join a
/// course series, by any route; once she has one without domains she can,
/// and the check off lets her in as before.
#[tokio::test]
async fn t_no_institution_refused_while_check_on() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let set_check = |on: bool| {
        let pool = f.pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO app_settings (key, value) VALUES ('university_email_check', to_jsonb($1::bool)) \
                 ON CONFLICT (key) DO UPDATE SET value = to_jsonb($1::bool)",
            )
            .bind(on)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    set_check(true).await;
    let c = f.open_course().await;
    let a = f.series(c, f.t1, 6, 20 * 60, false).await;
    let p = f.bare_student().await;
    // Review 3 (finding 4): a rejected row in that series is no exemption.
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'rejected')")
        .bind(a)
        .bind(p.id)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.subscribe(a, p).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "institution_required"), "{}", r.text);
    let r = f.post(&format!("/api/rooms/{a}/join"), json!({}), p).await;
    assert_eq!(code(&r), "institution_required", "{}", r.text);
    assert!(f.seats_in_course(p, c).await.is_empty());
    // The choose page says so and offers no «اشتراك» (review 3, finding 2).
    let page = f.get("/api/courses/current/series-choice", p).await;
    assert_eq!(page.json["institution_required"], json!(true), "{}", page.text);
    assert_eq!(page.json["can_subscribe"], json!(false));

    // The check off: the old behaviour.
    set_check(false).await;
    assert_eq!(f.subscribe(a, p).await.status, StatusCode::CREATED);
    set_check(true).await;

    // With an institution that has no domains (B1a) she joins.
    let q = f.bare_student().await;
    let inst = format!("af24nd_{}", &Uuid::new_v4().simple().to_string()[..8]);
    sqlx::query("INSERT INTO institutions (code, name_ar, kind, email_domains) VALUES ($1, $2, 'university', '{}')")
        .bind(&inst)
        .bind(format!("جهة {inst}"))
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1").bind(q.id).bind(&inst).execute(&f.pool).await.unwrap();
    assert_eq!(f.subscribe(a, q).await.status, StatusCode::CREATED);
}

/// «اختاري حلقتك»: every filter alone and combined, the time band in the
/// course zone around midnight, a draft not listed, her series pinned (not in
/// the list, filters do not hide it), seats left, and what she may do in each
/// window.
#[tokio::test]
async fn t_choice_page_filters_and_state() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    sqlx::query("UPDATE users SET name = 'آمنة البلوشية' WHERE id = $1").bind(f.t1.id).execute(&f.pool).await.unwrap();
    sqlx::query("UPDATE users SET name = 'مريم الحارثية' WHERE id = $1").bind(f.t2.id).execute(&f.pool).await.unwrap();
    sqlx::query("UPDATE users SET name = 'سارة الهنائية' WHERE id = $1").bind(f.t3.id).execute(&f.pool).await.unwrap();
    let c = f.open_course().await;
    // Sunday 23:30 online (T1), Monday 00:15 online (T1), Tuesday 13:00
    // حضوري (T2, institution X), Wednesday 09:00 online (T2), Thursday 17:00
    // online (T3), full.
    let late = f.series(c, f.t1, 6, 23 * 60 + 30, false).await;
    let midnight = f.series(c, f.t1, 0, 15, false).await;
    let in_person = f.series(c, f.t2, 1, 13 * 60, true).await;
    let morning = f.series(c, f.t2, 2, 9 * 60, false).await;
    let full = f.series(c, f.t3, 3, 17 * 60, false).await;
    f.capacity(full, 1, f.a).await;
    let filler = f.student().await;
    assert_eq!(f.subscribe(full, filler).await.status, StatusCode::CREATED);
    // A draft (no sessions, invisible).
    sqlx::query(
        "INSERT INTO rooms (id, name, teacher_id, course_id, series_state, series_weekday, series_start_minute, \
         series_duration_minutes) VALUES (gen_random_uuid(), 'مسودة', $1, $2, 'draft', 4, 600, 60)",
    )
    .bind(f.t3.id)
    .bind(c)
    .execute(&f.pool)
    .await
    .unwrap();
    let s = f.student().await;
    let ids = |r: &Reply| -> Vec<String> {
        r.json["series"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect()
    };
    let page = |q: &str| {
        let f = f.clone();
        let q = q.to_string();
        async move {
            let r = f.get(&format!("/api/courses/current/series-choice{q}"), s).await;
            assert_eq!(r.status, StatusCode::OK, "{q}: {}", r.text);
            r
        }
    };
    let all = page("").await;
    assert_eq!(all.json["window"], json!("open"));
    assert_eq!(all.json["can_subscribe"], json!(true));
    assert_eq!(all.json["can_switch"], json!(false));
    assert_eq!(all.json["total"], json!(5));
    // Sunday first, then by time: Sunday 23:30, Monday 00:15, Tuesday, Wednesday, Thursday.
    assert_eq!(
        ids(&all),
        [late, midnight, in_person, morning, full].iter().map(Uuid::to_string).collect::<Vec<_>>()
    );
    let row = &all.json["series"][2];
    assert_eq!(row["teacher_name"], json!("مريم الحارثية"));
    assert_eq!(row["delivery_mode"], json!("in_person"));
    assert_eq!(row["place_name"], json!("القاعة ٣"));
    assert_eq!(row["institution_code"], json!(f.inst_x));
    assert_eq!(row["timezone"], json!("Asia/Muscat"));
    assert_eq!(row["seats_left"], json!(15));
    assert!(row["next_session_at"].is_string());
    assert_eq!(all.json["series"][4]["full"], json!(true));
    assert_eq!(all.json["institutions"].as_array().unwrap().len(), 1);

    let one = |r: &Reply| ids(r).len();
    assert_eq!(ids(&page("?days=6").await), vec![late.to_string()]);
    assert_eq!(one(&page("?days=0,1").await), 2);
    assert_eq!(ids(&page("?band=morning").await), vec![midnight.to_string(), morning.to_string()]);
    assert_eq!(ids(&page("?band=afternoon").await), vec![in_person.to_string()]);
    assert_eq!(ids(&page("?band=evening").await), vec![late.to_string(), full.to_string()]);
    // From-to over midnight: 23:00 to 00:30 takes Sunday 23:30 and Monday 00:15.
    assert_eq!(ids(&page("?from=23:00&to=00:30").await), vec![late.to_string(), midnight.to_string()]);
    assert_eq!(ids(&page("?from=09:00&to=13:00").await), vec![in_person.to_string(), morning.to_string()]);
    assert_eq!(ids(&page("?mode=in_person").await), vec![in_person.to_string()]);
    assert_eq!(one(&page("?mode=online").await), 4);
    // The institution of the أميرة (T3 has none).
    assert_eq!(one(&page(&format!("?institution={}", f.inst_x)).await), 4);
    assert_eq!(one(&page("?institution=none_such").await), 0);
    // Name search folds the letter forms (آمنة ← امنه).
    assert_eq!(one(&page("?q=%D8%A7%D9%85%D9%86%D9%87").await), 2);
    assert_eq!(one(&page("?hide_full=true").await), 4);
    // Combined.
    assert_eq!(ids(&page("?band=evening&hide_full=true").await), vec![late.to_string()]);
    assert_eq!(
        ids(&page("?days=1,2&mode=online&from=08:00&to=10:00").await),
        vec![morning.to_string()]
    );
    let r = f.get("/api/courses/current/series-choice?band=night", s).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_filter"));

    // Subscribed: her series pinned, out of the list, not filtered away.
    assert_eq!(f.subscribe(in_person, s).await.status, StatusCode::CREATED);
    let mine = page("?mode=online").await;
    assert_eq!(mine.json["mine"]["id"], json!(in_person.to_string()));
    assert_eq!(mine.json["mine"]["place_name"], json!("القاعة ٣"));
    assert_eq!(mine.json["my_status"], json!("approved"));
    assert!(!ids(&mine).contains(&in_person.to_string()));
    assert_eq!(mine.json["can_subscribe"], json!(false));
    assert_eq!(mine.json["can_switch"], json!(true));
    assert_eq!(mine.json["can_leave"], json!(true));
    assert_eq!(mine.json["total"], json!(4));

    // After the window: her series only.
    f.close_window(c).await;
    let closed = page("").await;
    assert_eq!(closed.json["window"], json!("closed"));
    assert_eq!(closed.json["series"], json!([]));
    assert_eq!(closed.json["mine"]["id"], json!(in_person.to_string()));
    assert_eq!(closed.json["can_switch"], json!(false));
    assert_eq!(closed.json["can_leave"], json!(false));

    // Staff see the list without a seat of their own; no course: null.
    let staff = f.get("/api/courses/current/series-choice", f.t1).await;
    assert_eq!(staff.json["is_student"], json!(false), "{}", staff.text);
    clean(&f.pool).await;
    let none = page("").await;
    assert_eq!(none.json["course"], Value::Null);
    assert_eq!(none.json["series"], json!([]));
}

/// Migrations 075 and 076 apply again without error and change nothing (a
/// rollback and redeploy may run them twice).
#[tokio::test]
async fn t_migrations_075_076_run_twice() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM enrollments").fetch_one(&f.pool).await.unwrap();
    for sql in [
        include_str!("../migrations/075_one_series_per_student.sql"),
        include_str!("../migrations/076_series_switch.sql"),
    ] {
        sqlx::raw_sql(sql).execute(&f.pool).await.unwrap();
    }
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM enrollments").fetch_one(&f.pool).await.unwrap();
    assert_eq!(before, after);
    let unique: bool = sqlx::query_scalar(
        "SELECT indisunique FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid \
         WHERE c.relname = 'enrollments_one_series_per_course'",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(unique);
}
