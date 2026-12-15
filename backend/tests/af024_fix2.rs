// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 fix pass 2: one test per finding of review pass 2 (phase E: change
//! requests, new year), named `fNN_…` after the finding number. Each failed on
//! the tree before the fix.
//!
//! Fixture (as `af024_requests.rs`): admin A; supervisors S1 (over T1) and S2
//! (over T2); teachers T1, T2 at institution X (with one place), T3 with no
//! supervisor; students made per test. Most tests use a مقرر whose teaching
//! starts on a Sunday (as in Oman), so its course weeks run Sunday to
//! Saturday, and whose registration is open now (the HTTP rules read the real
//! clock). Series are added by the admin (confirmed at once).
//!
//! Courses are global, so every test holds one lock and starts by deleting
//! every course and course series. Needs `TEST_DATABASE_URL`; without it the
//! tests pass without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike, Utc, Weekday};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";
const MUSCAT: chrono_tz::Tz = chrono_tz::Asia::Muscat;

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
    sqlx::query("UPDATE users SET email_verified_at = NOW() WHERE id = $1").bind(id).execute(pool).await.unwrap();
    U { id, role }
}

fn code(r: &Reply) -> &str {
    r.json["code"].as_str().unwrap_or("")
}

fn id_of(r: &Reply) -> Uuid {
    r.json["id"].as_str().unwrap_or_else(|| panic!("no id: {}", r.text)).parse().unwrap()
}

/// The local date of an instant in Muscat.
fn day(at: DateTime<Utc>) -> NaiveDate {
    at.with_timezone(&MUSCAT).date_naive()
}

fn muscat(date: NaiveDate, minute: i16) -> DateTime<Utc> {
    MUSCAT
        .from_local_datetime(&date.and_hms_opt((minute / 60) as u32, (minute % 60) as u32, 0).unwrap())
        .single()
        .unwrap()
        .with_timezone(&Utc)
}

fn minute_of(at: DateTime<Utc>) -> i16 {
    let l = at.with_timezone(&MUSCAT);
    (l.hour() * 60 + l.minute()) as i16
}

type Sessions = Vec<(Uuid, DateTime<Utc>, Option<i32>, String)>;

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
        let inst_x = Self::institution(&pool).await;
        for t in [t1, t2, t3] {
            sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
                .bind(t.id)
                .bind(&inst_x)
                .execute(&pool)
                .await
                .unwrap();
        }
        let place_x = Self::place(&pool, &inst_x).await;
        Some(Fx { pool, cfg, app, a, s1, t1, t2, t3, inst_x, place_x })
    }

    async fn institution(pool: &PgPool) -> String {
        let code = format!("af24g_{}", &Uuid::new_v4().simple().to_string()[..8]);
        sqlx::query("INSERT INTO institutions (code, name_ar, kind) VALUES ($1, $2, 'university')")
            .bind(&code)
            .bind(format!("جامعة {code}"))
            .execute(pool)
            .await
            .unwrap();
        code
    }

    async fn place(pool: &PgPool, inst: &str) -> Uuid {
        sqlx::query_scalar("INSERT INTO places (institution_code, name_ar) VALUES ($1, 'القاعة ٥') RETURNING id")
            .bind(inst)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// A student who finished the profile step: she has an institution
    /// (`inst_x`, no e-mail domains), as joining a course series needs one
    /// while the university check is on.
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
        call(&self.app, method, uri, body, &[("authorization", &bearer), ("x-real-ip", "10.24.6.1")]).await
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

    /// A published مقرر; teaching from `starts` for 8 weeks (56 days).
    async fn course(&self, opens: DateTime<Utc>, closes: DateTime<Utc>, starts: NaiveDate) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at) \
             VALUES ('سورة مريم', '2026/2027', 'Asia/Muscat', $1, $2, $3, $4, NOW()) RETURNING id",
        )
        .bind(opens)
        .bind(closes)
        .bind(starts)
        .bind(starts + Duration::days(55))
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Registration open now; teaching from the first Sunday at least 10
    /// days away, so its course weeks run Sunday to Saturday.
    async fn sunday_course(&self) -> (Uuid, NaiveDate) {
        let now = Utc::now();
        let mut start = day(now) + Duration::days(10);
        while start.weekday() != Weekday::Sun {
            start += Duration::days(1);
        }
        (self.course(now - Duration::hours(1), now + Duration::days(5), start).await, start)
    }

    async fn teaching_dates(&self, course: Uuid) -> (NaiveDate, NaiveDate) {
        sqlx::query_as("SELECT teaching_starts_on, teaching_ends_on FROM courses WHERE id = $1")
            .bind(course)
            .fetch_one(&self.pool)
            .await
            .unwrap()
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
        id_of(&r)
    }

    async fn sessions_of(&self, room: Uuid) -> Sessions {
        sqlx::query_as(
            "SELECT id, scheduled_at, sequence_no, status::text FROM sessions WHERE room_id = $1 \
             ORDER BY scheduled_at, id",
        )
        .bind(room)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn session(&self, id: Uuid) -> (DateTime<Utc>, String) {
        sqlx::query_as("SELECT scheduled_at, status::text FROM sessions WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn enrol(&self, room: Uuid, student: U) {
        sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
            .bind(room)
            .bind(student.id)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn mails(&self, template: &str, u: U) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE template_key = $1 AND recipient_user_id = $2")
            .bind(template)
            .bind(u.id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// The decider's in-app entry of one request: (unread, read).
    async fn entry(&self, u: U, request: Uuid) -> (i64, i64) {
        sqlx::query_as(
            "SELECT COUNT(*) FILTER (WHERE read_at IS NULL), COUNT(*) FILTER (WHERE read_at IS NOT NULL) \
             FROM in_app_notifications WHERE kind = 'change_request' AND user_id = $1 AND dedupe_key = $2",
        )
        .bind(u.id)
        .bind(format!("change_request:{request}"))
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn status_of(&self, request: Uuid) -> String {
        sqlx::query_scalar("SELECT status FROM session_change_requests WHERE id = $1")
            .bind(request)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn switch(&self, key: &str, on: bool) {
        let r = self.put("/api/admin/role-settings", json!({ "key": key, "enabled": on }), self.a).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }

    async fn ask_time(&self, session: Uuid, date: NaiveDate, minute: i16, by: U) -> Reply {
        self.post(
            &format!("/api/sessions/{session}/change-requests"),
            json!({ "kind": "time", "proposed_date": date, "proposed_start_minute": minute, "reason": "سفر عائلي" }),
            by,
        )
        .await
    }

    async fn ask_cancel(&self, session: Uuid, by: U) -> Reply {
        self.post(
            &format!("/api/sessions/{session}/change-requests"),
            json!({ "kind": "cancel", "reason": "مرض" }),
            by,
        )
        .await
    }

    async fn ask_series(&self, room: Uuid, weekday: i16, minute: i16, by: U) -> Reply {
        self.post(
            &format!("/api/series/{room}/change-requests"),
            json!({ "proposed_weekday": weekday, "proposed_start_minute": minute, "reason": "تغيّر جدول المحاضرات" }),
            by,
        )
        .await
    }

    async fn approve(&self, request: Uuid, by: U) -> Reply {
        self.post(&format!("/api/change-requests/{request}/approve"), json!({}), by).await
    }

    async fn reject(&self, request: Uuid, note: &str, by: U) -> Reply {
        self.post(&format!("/api/change-requests/{request}/reject"), json!({ "note": note }), by).await
    }

    async fn withdraw(&self, request: Uuid, by: U) -> Reply {
        self.post(&format!("/api/change-requests/{request}/withdraw"), json!({}), by).await
    }

    /// A حلقة added outside the weekly slot (as a staff route may leave one).
    async fn extra_session(&self, room: Uuid, at: DateTime<Utc>) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, recurrence_group_id) \
             VALUES ($1, $2, 60, $1) RETURNING id",
        )
        .bind(room)
        .bind(at)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Pairs of حلقات of a room (not cancelled) whose times overlap.
    async fn overlaps(&self, room: Uuid) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM sessions a JOIN sessions b ON b.room_id = a.room_id AND a.id < b.id \
             WHERE a.room_id = $1 AND a.status::text <> 'cancelled' AND b.status::text <> 'cancelled' \
             AND a.scheduled_at < b.scheduled_at + make_interval(mins => b.duration_minutes) \
             AND b.scheduled_at < a.scheduled_at + make_interval(mins => a.duration_minutes)",
        )
        .bind(room)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn schedule_change(&self, course: Uuid, apply: bool, body: Value) -> Reply {
        let what = if apply { "apply" } else { "preview" };
        self.post(&format!("/api/admin/courses/{course}/schedule-change/{what}"), body, self.a).await
    }
}

/// The counts of a schedule-change answer.
fn counts(r: &Reply) -> (i64, i64, i64) {
    (
        r.json["added"].as_i64().unwrap_or(-1),
        r.json["cancelled"].as_i64().unwrap_or(-1),
        r.json["changed"].as_i64().unwrap_or(-1),
    )
}

/// Sends every request at once (spawned tasks) and returns the replies.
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

/// Finding 1 (high). R3: this Sunday's حلقة moved to the Monday after
/// (approved); a schedule change that changes nothing changes nothing (it
/// used to re-create the Sunday, renumber the Monday and cancel next week's).
/// A one-time move stays inside its own course week. R5: after a series move
/// that kept one Sunday (its Tuesday is in a break), the same no-op keeps it.
#[tokio::test]
async fn f01_approved_moves_survive_a_schedule_change() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (c, start) = f.sunday_course().await;
    let (_, ends) = f.teaching_dates(c).await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    let st = f.student().await;
    f.enrol(room, st).await;
    let ss = f.sessions_of(room).await;
    assert_eq!(ss.len(), 8);

    // R3: week 3's Sunday → its Monday, approved.
    let (w3, w3_at, _, _) = ss[2].clone();
    let r = f.ask_time(w3, day(w3_at) + Duration::days(1), 20 * 60, f.t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let r = f.approve(id_of(&r), f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let before = f.sessions_of(room).await;
    let mails = f.mails("session_cancelled", st).await + f.mails("series_retimed", st).await;
    let same = json!({ "teaching_starts_on": start, "teaching_ends_on": ends, "breaks": [] });
    let r = f.schedule_change(c, false, same.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(counts(&r), (0, 0, 0), "nothing changes after a one-time move: {}", r.text);
    let r = f.schedule_change(c, true, same).await;
    assert_eq!(counts(&r), (0, 0, 0), "{}", r.text);
    assert_eq!(f.sessions_of(room).await, before, "nothing re-created, renumbered or cancelled");
    assert_eq!(f.mails("session_cancelled", st).await + f.mails("series_retimed", st).await, mails);

    // A one-time move stays inside its own course week (Sunday..Saturday).
    let (w4, w4_at, _, _) = ss[3].clone();
    let r = f.ask_time(w4, day(w4_at) + Duration::days(7), 20 * 60, f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "proposed_outside_week"), "{}", r.text);
    let r = f.ask_time(w4, day(w4_at) - Duration::days(1), 20 * 60, f.t1).await;
    assert_eq!(code(&r), "proposed_outside_week", "{}", r.text);
    let r = f.ask_time(w4, day(w4_at) + Duration::days(6), 20 * 60, f.t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "its own Saturday: {}", r.text);
    assert_eq!(f.withdraw(id_of(&r), f.t1).await.status, StatusCode::OK);

    // R5: a one-day break on week 6's Tuesday; the series moves Sunday →
    // Tuesday 18:00: week 6's Sunday stays (by design), and so does week 3's
    // Monday (placed by the earlier request).
    let tuesday6 = start + Duration::days(35 + 2);
    sqlx::query("INSERT INTO course_breaks (course_id, starts_on, ends_on, label) VALUES ($1, $2, $2, 'عيد')")
        .bind(c)
        .bind(tuesday6)
        .execute(&f.pool)
        .await
        .unwrap();
    f.switch("teacher_change_series_time", true).await;
    let r = f.ask_series(room, 1, 18 * 60, f.t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let r = f.approve(id_of(&r), f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let before = f.sessions_of(room).await;
    let at = |id: Uuid| before.iter().find(|s| s.0 == id).unwrap().1;
    assert_eq!(at(ss[5].0), ss[5].1, "week 6's Sunday kept: its Tuesday is in the break");
    assert_eq!(day(at(w3)), day(w3_at) + Duration::days(1), "week 3 kept the Monday it was moved to");
    let with_break = json!({ "teaching_starts_on": start, "teaching_ends_on": ends,
                             "breaks": [{ "starts_on": tuesday6, "ends_on": tuesday6, "label": "عيد" }] });
    let r = f.schedule_change(c, false, with_break.clone()).await;
    assert_eq!(counts(&r), (0, 0, 0), "nothing changes after a series move: {}", r.text);
    let r = f.schedule_change(c, true, with_break).await;
    assert_eq!(counts(&r), (0, 0, 0), "{}", r.text);
    assert_eq!(f.sessions_of(room).await, before);
    // A real change still works: a break over week 3's Monday cancels it
    // like any other حلقة, and the week is not re-created.
    let monday3 = day(at(w3));
    let r = f
        .schedule_change(
            c,
            true,
            json!({ "teaching_starts_on": start, "teaching_ends_on": ends,
                    "breaks": [{ "starts_on": tuesday6, "ends_on": tuesday6 }, { "starts_on": monday3, "ends_on": monday3 }] }),
        )
        .await;
    assert_eq!((counts(&r).0, counts(&r).1), (0, 1), "{}", r.text);
    assert_eq!(f.session(w3).await.1, "cancelled");
    // Review 3 (finding 1): the same change applied again does nothing.
    let same = json!({ "teaching_starts_on": start, "teaching_ends_on": ends,
                       "breaks": [{ "starts_on": tuesday6, "ends_on": tuesday6 }, { "starts_on": monday3, "ends_on": monday3 }] });
    let r = f.schedule_change(c, false, same.clone()).await;
    assert_eq!(counts(&r), (0, 0, 0), "preview of the same change: {}", r.text);
    let r = f.schedule_change(c, true, same).await;
    assert_eq!(counts(&r), (0, 0, 0), "the same change applied twice: {}", r.text);
    // That break removed again: week 3 gets its حلقة back (on the series'
    // day), as for any week a break had taken.
    let r = f.schedule_change(c, true, with_break_again(start, ends, tuesday6)).await;
    assert_eq!((counts(&r).0, counts(&r).1), (1, 0), "{}", r.text);
}

fn with_break_again(start: NaiveDate, ends: NaiveDate, day: NaiveDate) -> Value {
    json!({ "teaching_starts_on": start, "teaching_ends_on": ends, "breaks": [{ "starts_on": day, "ends_on": day }] })
}

/// Finding 2 (medium). R1: a one-time move onto another حلقة of the series
/// is refused when asking (400) and again at approval (409), with the
/// حلقة's own duration (back to back is fine).
#[tokio::test]
async fn f02_one_time_move_onto_another_halqa_refused() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (c, _) = f.sunday_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    let ss = f.sessions_of(room).await;
    let (w3, w3_at, _, _) = ss[2].clone();
    let monday = day(w3_at) + Duration::days(1);
    f.extra_session(room, muscat(monday, 20 * 60)).await;
    let r = f.ask_time(w3, monday, 20 * 60 + 30, f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "proposed_collides"), "{}", r.text);
    let r = f.ask_time(w3, monday, 19 * 60 + 1, f.t1).await;
    assert_eq!(code(&r), "proposed_collides", "ends inside the other: {}", r.text);
    let r = f.ask_time(w3, monday, 21 * 60, f.t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "back to back: {}", r.text);
    let q = id_of(&r);
    // Another حلقة lands there before the decision.
    f.extra_session(room, muscat(monday, 21 * 60 + 30)).await;
    let r = f.approve(q, f.s1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "proposed_collides"), "{}", r.text);
    assert_eq!(f.status_of(q).await, "pending");
    assert_eq!(f.session(w3).await.0, w3_at, "the حلقة did not move");
    assert_eq!(f.overlaps(room).await, 0);
}

/// Finding 3 (medium). R2: two حلقات in one course week (the admin moved
/// week 2's onto week 1's Monday 18:00). A series move to Monday 18:30 would
/// stack them: refused at approval (409). A move to Monday 18:00 keeps week
/// 1's Sunday where it is (the slot is taken) and moves the rest; no two
/// حلقات overlap.
#[tokio::test]
async fn f03_series_move_never_stacks_two_halaqat() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (c, _) = f.sunday_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    f.switch("teacher_change_series_time", true).await;
    let ss = f.sessions_of(room).await;
    let (w1, w1_at, _, _) = ss[0].clone();
    let w2 = ss[1].0;
    let monday1 = day(w1_at) + Duration::days(1);
    let r = f.ask_series(room, 0, 18 * 60 + 30, f.t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let q1 = id_of(&r);
    let r = f.put(&format!("/api/sessions/{w2}"), json!({ "scheduled_at": muscat(monday1, 18 * 60) }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.approve(q1, f.s1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "proposed_collides"), "{}", r.text);
    assert_eq!(f.overlaps(room).await, 0);
    assert_eq!(f.status_of(q1).await, "pending");
    assert_eq!(f.withdraw(q1, f.t1).await.status, StatusCode::OK);
    // Asking it again is refused at once.
    let r = f.ask_series(room, 0, 18 * 60 + 30, f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "proposed_collides"), "{}", r.text);

    let r = f.ask_series(room, 0, 18 * 60, f.t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let r = f.approve(id_of(&r), f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.overlaps(room).await, 0, "no two حلقات on one slot");
    assert_eq!(f.session(w1).await.0, w1_at, "week 1's Sunday kept: its Monday is taken");
    assert_eq!(f.session(w2).await.0, muscat(monday1, 18 * 60));
    let moved = f.sessions_of(room).await.into_iter().filter(|s| s.1.with_timezone(&MUSCAT).weekday() == Weekday::Mon).count();
    assert_eq!(moved, 7, "week 2's (already there) and weeks 3-8");
}

/// Finding 4 (medium). R4: with `supervisor_manage` off the مشرفة no longer
/// decides (her list still shows the requests, read-only, decided by the
/// admins; new requests go to the admins). A series request asked while
/// `teacher_change_series_time` was on is not approved once it is off
/// (`switch_off`); it stays pending and can be rejected or withdrawn.
#[tokio::test]
async fn f04_decisions_follow_the_switches() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (c, _) = f.sunday_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    let ss = f.sessions_of(room).await;
    let q1 = id_of(&f.ask_cancel(ss[1].0, f.t1).await);
    f.switch("supervisor_manage", false).await;
    let r = f.approve(q1, f.s1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "permission_disabled"), "{}", r.text);
    let r = f.reject(q1, "لا", f.s1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let r = f.get("/api/change-requests", f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let mine = r.json.as_array().unwrap();
    assert_eq!(mine.len(), 1, "{}", r.text);
    assert_eq!((mine[0]["can_decide"].clone(), mine[0]["decider"].clone()), (json!(false), json!("admins")));
    let r = f.get("/api/me/change-requests", f.t1).await;
    assert_eq!(r.json[0]["decider"], json!("admins"));
    let q2 = id_of(&f.ask_cancel(ss[2].0, f.t1).await);
    assert_eq!((f.entry(f.a, q2).await, f.entry(f.s1, q2).await), ((1, 0), (0, 0)), "new requests go to the admins");
    let r = f.approve(q1, f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    f.switch("supervisor_manage", true).await;
    let r = f.get("/api/change-requests", f.s1).await;
    let q2_view = r.json.as_array().unwrap().iter().find(|q| q["id"] == json!(q2.to_string())).unwrap().clone();
    assert_eq!((q2_view["can_decide"].clone(), q2_view["decider"].clone()), (json!(true), json!("supervisor")));

    // The series switch at approval.
    f.switch("teacher_change_series_time", true).await;
    let q3 = id_of(&f.ask_series(room, 1, 18 * 60, f.t1).await);
    f.switch("teacher_change_series_time", false).await;
    for w in [f.a, f.s1] {
        let r = f.approve(q3, w).await;
        assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "switch_off"), "{}", r.text);
    }
    assert_eq!(f.status_of(q3).await, "pending");
    let r = f.get("/api/change-requests", f.a).await;
    let v = r.json.as_array().unwrap().iter().find(|q| q["id"] == json!(q3.to_string())).unwrap().clone();
    assert_eq!((v["can_decide"].clone(), v["can_approve"].clone()), (json!(true), json!(false)), "{v}");
    assert_eq!(f.sessions_of(room).await.iter().filter(|s| s.1.with_timezone(&MUSCAT).weekday() == Weekday::Tue).count(), 0);
    let r = f.reject(q3, "الإدارة أوقفت نقل السلاسل", f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    f.switch("teacher_change_series_time", true).await;
    let q4 = id_of(&f.ask_series(room, 1, 18 * 60, f.t1).await);
    f.switch("teacher_change_series_time", false).await;
    assert_eq!(f.withdraw(q4, f.t1).await.status, StatusCode::OK);
}

/// Finding 5 (low). The decider sees what a series move does before
/// approving (what moves, what stays and why); the students' e-mail lists the
/// حلقات that keep their time.
#[tokio::test]
async fn f05_series_preview_and_kept_halaqat_in_the_mail() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (c, start) = f.sunday_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    let st = f.student().await;
    f.enrol(room, st).await;
    let ss = f.sessions_of(room).await;
    let tuesday4 = start + Duration::days(21 + 2);
    sqlx::query("INSERT INTO course_breaks (course_id, starts_on, ends_on) VALUES ($1, $2, $2)")
        .bind(c)
        .bind(tuesday4)
        .execute(&f.pool)
        .await
        .unwrap();
    f.switch("teacher_change_series_time", true).await;
    let q = id_of(&f.ask_series(room, 1, 18 * 60, f.t1).await);
    let r = f.get(&format!("/api/change-requests/{q}/preview"), f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let moves = r.json["moves"].as_array().unwrap();
    let kept = r.json["unchanged"].as_array().unwrap();
    assert_eq!(moves.len(), 7, "{}", r.text);
    assert_eq!(kept.len(), 1, "{}", r.text);
    assert_eq!(kept[0]["session_id"], json!(ss[3].0.to_string()));
    assert_eq!(kept[0]["reason"], json!("in_break"));
    assert_eq!(r.json["refusal"], Value::Null);
    assert_eq!(muscat(tuesday4 - Duration::days(7), 18 * 60), moves[2]["to"].as_str().unwrap().parse::<DateTime<Utc>>().unwrap());
    // The asker and other users do not see the decider's preview.
    let r = f.get(&format!("/api/change-requests/{q}/preview"), f.t2).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);

    let r = f.approve(q, f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["applied_count"], json!(7));
    let text: String = sqlx::query_scalar(
        "SELECT body_text FROM notifications WHERE template_key = 'session_rescheduled' AND recipient_user_id = $1",
    )
    .bind(st.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(text.contains("الحلقة ٤"), "the kept حلقة is named: {text}");
    assert!(text.contains("تبقى"), "{text}");
}

/// The job clock of finding 6: ten minutes before an online حلقة (AF-036:
/// its reminder is stage B now; the 60-minute course reminder is gone).
async fn queue_reminder(f: &Fx, session_at: DateTime<Utc>, session: Uuid, student: U) -> Uuid {
    maqraa::notifications::reminders::run_stage_b(&f.pool, &f.cfg, session_at - Duration::minutes(10)).await.unwrap();
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT notification_id FROM reminder_claims WHERE kind = 'remind_b' AND session_id = $1 AND user_id = $2",
    )
    .bind(session)
    .bind(student.id)
    .fetch_optional(&f.pool)
    .await
    .unwrap()
    .flatten();
    let id = id.expect("a queued reminder linked to its claim");
    assert_eq!(notification_status(f, id).await, "queued");
    id
}

async fn notification_status(f: &Fx, id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM notifications WHERE id = $1").bind(id).fetch_one(&f.pool).await.unwrap()
}

/// Finding 6 (low). A reminder queued for a حلقة that then moves or is
/// cancelled (by request or by the old session routes) is dropped, also when
/// the budget held it.
#[tokio::test]
async fn f06_moved_or_cancelled_halqa_drops_its_queued_reminder() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (c, _) = f.sunday_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    let st = f.student().await;
    f.enrol(room, st).await;
    let ss = f.sessions_of(room).await;

    // Moved by an approved request (the reminder had been held by the budget).
    let (w2, w2_at, _, _) = ss[1].clone();
    let n = queue_reminder(&f, w2_at, w2, st).await;
    sqlx::query("UPDATE notifications SET held_at = NOW() WHERE id = $1").bind(n).execute(&f.pool).await.unwrap();
    let q = id_of(&f.ask_time(w2, day(w2_at) + Duration::days(1), 20 * 60, f.t1).await);
    assert_eq!(f.approve(q, f.s1).await.status, StatusCode::OK);
    assert_eq!(notification_status(&f, n).await, "dropped", "moved by request");

    // Cancelled by an approved request.
    let (w3, w3_at, _, _) = ss[2].clone();
    let n = queue_reminder(&f, w3_at, w3, st).await;
    let q = id_of(&f.ask_cancel(w3, f.t1).await);
    assert_eq!(f.approve(q, f.s1).await.status, StatusCode::OK);
    assert_eq!(notification_status(&f, n).await, "dropped", "cancelled by request");

    // The old session routes: moved, cancelled, deleted.
    let (w4, w4_at, _, _) = ss[3].clone();
    let n = queue_reminder(&f, w4_at, w4, st).await;
    let r = f.put(&format!("/api/sessions/{w4}"), json!({ "scheduled_at": w4_at + Duration::hours(1) }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(notification_status(&f, n).await, "dropped", "moved by the session route");
    let (w5, w5_at, _, _) = ss[4].clone();
    let n = queue_reminder(&f, w5_at, w5, st).await;
    let r = f.put(&format!("/api/sessions/{w5}"), json!({ "status": "cancelled" }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(notification_status(&f, n).await, "dropped", "cancelled by the session route");
    let (w6, w6_at, _, _) = ss[5].clone();
    let n = queue_reminder(&f, w6_at, w6, st).await;
    let r = f.delete(&format!("/api/sessions/{w6}"), f.a).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert_eq!(notification_status(&f, n).await, "dropped", "deleted by the session route");
    // A title change moves nothing: its reminder stays.
    let (w7, w7_at, _, _) = ss[6].clone();
    let n = queue_reminder(&f, w7_at, w7, st).await;
    let r = f.put(&format!("/api/sessions/{w7}"), json!({ "title": "سورة مريم ١-١٠" }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(notification_status(&f, n).await, "queued");
}

/// Finding 7 (low). On a finished (read-only) مقرر a pending request can
/// still be withdrawn or rejected (approving stays refused); `run-jobs`
/// closes as `expired` a pending request whose مقرر finished or whose حلقة
/// started, marks the deciders' entries read, and her list says so.
#[tokio::test]
async fn f07_pending_requests_can_always_be_closed() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (c, _) = f.sunday_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    let ss = f.sessions_of(room).await;
    let q1 = id_of(&f.ask_cancel(ss[2].0, f.t1).await);
    let q2 = id_of(&f.ask_cancel(ss[3].0, f.t1).await);
    let q3 = id_of(&f.ask_cancel(ss[4].0, f.t1).await);
    let now = Utc::now();
    let today = now.date_naive();
    sqlx::query(
        "UPDATE courses SET registration_opens_at = $2, registration_closes_at = $3, teaching_starts_on = $4, \
         teaching_ends_on = $5 WHERE id = $1",
    )
    .bind(c)
    .bind(now - Duration::days(80))
    .bind(now - Duration::days(70))
    .bind(today - Duration::days(60))
    .bind(today - Duration::days(3))
    .execute(&f.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE sessions SET scheduled_at = scheduled_at - interval '90 days' WHERE room_id = $1")
        .bind(room)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.withdraw(q1, f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "withdraw on a finished مقرر: {}", r.text);
    let r = f.approve(q2, f.s1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "course_read_only"), "{}", r.text);
    let r = f.get("/api/change-requests", f.s1).await;
    let v = r.json.as_array().unwrap().iter().find(|q| q["id"] == json!(q2.to_string())).unwrap().clone();
    assert_eq!((v["can_decide"].clone(), v["can_approve"].clone()), (json!(true), json!(false)), "{v}");
    let r = f.reject(q2, "انتهى المقرر", f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "reject on a finished مقرر: {}", r.text);
    assert_eq!(f.entry(f.s1, q3).await, (1, 0));
    maqraa::notifications::run_jobs(&f.pool, &f.cfg, Utc::now()).await.unwrap();
    assert_eq!(f.status_of(q3).await, "expired");
    assert_eq!(f.entry(f.s1, q3).await, (0, 1), "the decider's entry is closed");
    let r = f.get("/api/me/change-requests", f.t1).await;
    let v = r.json.as_array().unwrap().iter().find(|q| q["id"] == json!(q3.to_string())).unwrap().clone();
    assert_eq!((v["status"].clone(), v["can_withdraw"].clone()), (json!("expired"), json!(false)));
    let r = f.approve(q3, f.a).await;
    assert_eq!(code(&r), "request_not_pending");

    // A running مقرر: the request on a حلقة that started expires; the one on
    // a future حلقة stays pending.
    clean(&f.pool).await;
    let (c, _) = f.sunday_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    let ss = f.sessions_of(room).await;
    let started = id_of(&f.ask_cancel(ss[0].0, f.t1).await);
    let future = id_of(&f.ask_cancel(ss[1].0, f.t1).await);
    sqlx::query("UPDATE sessions SET scheduled_at = NOW() - interval '1 hour' WHERE id = $1")
        .bind(ss[0].0)
        .execute(&f.pool)
        .await
        .unwrap();
    maqraa::notifications::run_jobs(&f.pool, &f.cfg, Utc::now()).await.unwrap();
    assert_eq!((f.status_of(started).await.as_str(), f.status_of(future).await.as_str()), ("expired", "pending"));
    let _ = c;
}

/// Finding 8 (low). The clone copies the أميرة's current institution and
/// flags a draft whose institution changed; `confirm` checks the place
/// against her institution of now.
#[tokio::test]
async fn f08_clone_and_confirm_use_her_current_institution() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let now = Utc::now();
    let src = f.sunday_course().await.0;
    f.series(src, f.t1, 1, 17 * 60, true).await;
    f.series(src, f.t2, 2, 17 * 60, true).await;
    let inst_y = Fx::institution(&f.pool).await;
    let place_y = Fx::place(&f.pool, &inst_y).await;
    // T2 changed institution over the summer.
    sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1").bind(f.t2.id).bind(&inst_y).execute(&f.pool).await.unwrap();
    let next = json!({
        "name_ar": "سورة الكهف", "academic_year": "2027/2028",
        "registration_opens_at": now + Duration::days(200), "registration_closes_at": now + Duration::days(210),
        "teaching_starts_on": now.date_naive() + Duration::days(220), "teaching_ends_on": now.date_naive() + Duration::days(300),
    });
    let r = f.post(&format!("/api/admin/courses/{src}/clone"), next, f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let new_id = id_of(&r);
    let changed = r.json["institution_changed"].as_array().unwrap_or_else(|| panic!("{}", r.text));
    assert_eq!(changed.len(), 1, "{}", r.text);
    assert_eq!(changed[0]["teacher_id"], json!(f.t2.id.to_string()));
    let draft_of = |t: U| {
        let pool = f.pool.clone();
        async move {
            sqlx::query_as::<_, (Uuid, Option<String>)>(
                "SELECT id, institution_code FROM rooms WHERE course_id = $1 AND teacher_id = $2",
            )
            .bind(new_id)
            .bind(t.id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let (d2, inst2) = draft_of(f.t2).await;
    assert_eq!(inst2.as_deref(), Some(inst_y.as_str()), "her institution of now");
    let (d1, inst1) = draft_of(f.t1).await;
    assert_eq!(inst1.as_deref(), Some(f.inst_x.as_str()));
    let r = f.post(&format!("/api/series/{d2}/confirm"), json!({}), f.a).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "place_not_allowed"), "X's hall: {}", r.text);
    let r = f.put(&format!("/api/series/{d2}"), json!({ "place_id": place_y }), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.post(&format!("/api/series/{d2}/confirm"), json!({}), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // T1 changes institution after the clone: confirm checks against now.
    sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1").bind(f.t1.id).bind(&inst_y).execute(&f.pool).await.unwrap();
    let r = f.post(&format!("/api/series/{d1}/confirm"), json!({}), f.a).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "place_not_allowed"), "{}", r.text);
    let _ = f.t3;
}

/// Finding 9 (low). At most 10 requests per أميرة per Muscat day (asked,
/// whatever became of them): the eleventh is `429 too_many_requests`, also
/// when two arrive at once on two series; another أميرة is not affected.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f09_at_most_ten_requests_a_day() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (c, _) = f.sunday_course().await;
    let r1 = f.series(c, f.t1, 6, 20 * 60, false).await;
    let r2 = f.series(c, f.t1, 2, 20 * 60, false).await;
    let s1 = f.sessions_of(r1).await;
    let s2 = f.sessions_of(r2).await;
    for i in 0..9 {
        let r = f.ask_cancel(s1[0].0, f.t1).await;
        assert_eq!(r.status, StatusCode::CREATED, "request {}: {}", i + 1, r.text);
        assert_eq!(f.withdraw(id_of(&r), f.t1).await.status, StatusCode::OK);
    }
    let (a, b) = (s1[1].0, s2[1].0);
    let replies = all_at_once(2, |i| {
        let f = f.clone();
        async move { f.ask_cancel(if i == 0 { a } else { b }, f.t1).await }
    })
    .await;
    assert_eq!(replies.iter().filter(|r| r.status == StatusCode::CREATED).count(), 1, "{:?}", replies.iter().map(|r| &r.text).collect::<Vec<_>>());
    let refused = replies.iter().find(|r| r.status != StatusCode::CREATED).unwrap();
    assert_eq!((refused.status, code(refused)), (StatusCode::TOO_MANY_REQUESTS, "too_many_requests"), "{}", refused.text);
    let r = f.ask_time(s2[2].0, day(s2[2].1) + Duration::days(1), 600, f.t1).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{}", r.text);
    f.switch("teacher_change_series_time", true).await;
    let r = f.ask_series(r2, 3, 600, f.t1).await;
    assert_eq!(code(&r), "too_many_requests", "{}", r.text);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_change_requests WHERE requested_by = $1")
        .bind(f.t1.id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(n, 10);
    let r3 = f.series(c, f.t3, 3, 20 * 60, false).await;
    let r = f.ask_cancel(f.sessions_of(r3).await[0].0, f.t3).await;
    assert_eq!(r.status, StatusCode::CREATED, "another أميرة: {}", r.text);
}

/// Finding 10 (note). Control and bidi characters are refused in the reason
/// and in a decision note (`invalid_text`); a line break typed in the reason
/// box is kept as a space.
#[tokio::test]
async fn f10_reason_and_note_refuse_control_and_bidi_characters() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let (c, _) = f.sunday_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    let ss = f.sessions_of(room).await;
    for bad in ["سفر\u{202E}عائلي", "\u{2066}مرض", "x\u{0007}y", "a\u{200F}b"] {
        let r = f
            .post(&format!("/api/sessions/{}/change-requests", ss[1].0), json!({ "kind": "cancel", "reason": bad }), f.t1)
            .await;
        assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{bad:?}: {}", r.text);
    }
    let r = f
        .post(&format!("/api/sessions/{}/change-requests", ss[1].0), json!({ "kind": "cancel", "reason": "مرض\nشديد" }), f.t1)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["reason"], json!("مرض شديد"));
    let q = id_of(&r);
    let r = f.reject(q, "\u{202B}لا", f.s1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    let r = f.post(&format!("/api/change-requests/{q}/approve"), json!({ "note": "حسنًا\u{2069}" }), f.s1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    assert_eq!(f.status_of(q).await, "pending");
    let r = f.post(&format!("/api/change-requests/{q}/approve"), json!({ "note": "حسنًا،\nبالتوفيق" }), f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["decision_note"], json!("حسنًا، بالتوفيق"));
    let _ = minute_of(ss[1].1);
}
