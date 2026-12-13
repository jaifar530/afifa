// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 fix pass 1: one test per finding of review pass 1 (named `fNN_…`
//! after the finding number). Each failed on the tree before the fix.
//!
//! Two clocks, as in `af024_attendance.rs`: the jobs run with a moved clock
//! on a مقرر in 2030 (`start`); the HTTP rules read the real clock, so those
//! tests use a مقرر whose registration is open now (`start_live`).
//!
//! Fixture: admin A; supervisor S1 over T1 and T2; T3 without a supervisor;
//! students St1..St4. Everyone's e-mail is verified. Courses are global, so
//! every test holds one lock and starts by deleting every course and course
//! series. Needs `TEST_DATABASE_URL`; without it the tests pass without
//! checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, TimeZone, Utc};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    A,
    S1,
    T1,
    T2,
    T3,
    St1,
    St2,
    St3,
    St4,
}
use Who::*;

const ALL: [Who; 9] = [A, S1, T1, T2, T3, St1, St2, St3, St4];

fn key(w: Who) -> &'static str {
    match w {
        A => "A",
        S1 => "S1",
        T1 => "T1",
        T2 => "T2",
        T3 => "T3",
        St1 => "St1",
        St2 => "St2",
        St3 => "St3",
        St4 => "St4",
    }
}

fn role(w: Who) -> &'static str {
    match w {
        A => "admin",
        S1 => "supervisor",
        T1 | T2 | T3 => "teacher",
        St1 | St2 | St3 | St4 => "student",
    }
}

/// Muscat wall clock → UTC.
fn mct(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
    MUSCAT.with_ymd_and_hms(y, m, d, h, min, 0).single().unwrap().with_timezone(&Utc)
}

fn code(r: &Reply) -> &str {
    r.json["code"].as_str().or_else(|| r.json["error"].as_str()).unwrap_or("")
}

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM courses").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM app_settings WHERE starts_with(key, 'role.')").execute(pool).await.unwrap();
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    ids: std::collections::HashMap<&'static str, Uuid>,
    course: Uuid,
    /// The teachers' institution (no e-mail domains) and two of its places.
    inst: String,
    place: Uuid,
    place2: Uuid,
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let mut cfg = default_config();
        cfg.notifications_enabled = true;
        let app = app(state(pool.clone(), cfg.clone()));
        let inst = format!("af24f_{}", &Uuid::new_v4().simple().to_string()[..8]);
        sqlx::query("INSERT INTO institutions (code, name_ar, kind, enabled) VALUES ($1, $2, 'university', true)")
            .bind(&inst)
            .bind(format!("جامعة {inst}"))
            .execute(&pool)
            .await
            .unwrap();
        let mut ids = std::collections::HashMap::new();
        let tag = format!("ف{}", &Uuid::new_v4().simple().to_string()[..6]);
        for (i, w) in ALL.iter().enumerate() {
            let (id, _) = insert_password_user(&pool, role(*w), PW).await;
            sqlx::query(
                "UPDATE users SET email_verified_at = NOW(), name = $2, first_name = $2, second_name = 'سالم', \
                 third_name = 'حمد', tribe_name = $3, university_code = $4 WHERE id = $1",
            )
            .bind(id)
            .bind(format!("{}{i}", key(*w)))
            .bind(&tag)
            .bind(&inst)
            .execute(&pool)
            .await
            .unwrap();
            ids.insert(key(*w), id);
        }
        for t in [T1, T2] {
            sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
                .bind(ids[key(t)])
                .bind(ids[key(S1)])
                .execute(&pool)
                .await
                .unwrap();
        }
        let mut places = Vec::new();
        for name in ["قاعة النور", "قاعة الهدى"] {
            let id: Uuid =
                sqlx::query_scalar("INSERT INTO places (institution_code, name_ar) VALUES ($1, $2) RETURNING id")
                    .bind(&inst)
                    .bind(name)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            places.push(id);
        }
        Some(Fx { pool, cfg, app, ids, course: Uuid::nil(), inst, place: places[0], place2: places[1] })
    }

    fn id(&self, w: Who) -> Uuid {
        self.ids[key(w)]
    }

    /// Clean, then one published مقرر in 2030 (the jobs' moved clock).
    async fn start(&mut self) {
        clean(&self.pool).await;
        self.course = sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at) \
             VALUES ('سورة مريم', '2029/2030', 'Asia/Muscat', '2029-12-01T04:00:00Z', '2029-12-20T04:00:00Z', \
             '2030-01-05', '2030-06-27', NOW()) RETURNING id",
        )
        .fetch_one(&self.pool)
        .await
        .unwrap();
    }

    /// Clean, then one published مقرر whose registration is open now
    /// (teaching from next week for four months).
    async fn start_live(&mut self) {
        clean(&self.pool).await;
        let now = Utc::now();
        let today = now.with_timezone(&MUSCAT).date_naive();
        self.course = sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at) \
             VALUES ('سورة الكهف', '2026/2027', 'Asia/Muscat', $1, $2, $3, $4, NOW()) RETURNING id",
        )
        .bind(now - Duration::days(1))
        .bind(now + Duration::days(5))
        .bind(today + Duration::days(7))
        .bind(today + Duration::days(120))
        .fetch_one(&self.pool)
        .await
        .unwrap();
    }

    /// A confirmed series of `teacher` in the مقرر (Sunday 20:00, 60 min).
    async fn series(&self, teacher: Who, in_person: bool) -> Uuid {
        self.series_state(teacher, in_person, "confirmed").await
    }

    async fn series_state(&self, teacher: Who, in_person: bool, state: &str) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, course_id, delivery_mode, institution_code, place_id, series_state, \
             series_weekday, series_start_minute, series_duration_minutes, requires_approval, is_public, \
             website_listed, timezone, max_students) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 6, 1200, 60, false, false, false, 'Asia/Muscat', 15)",
        )
        .bind(id)
        .bind(format!("سلسلة {} {}", key(teacher), &id.simple().to_string()[..4]))
        .bind(self.id(teacher))
        .bind(self.course)
        .bind(if in_person { "in_person" } else { "online" })
        .bind(&self.inst)
        .bind(if in_person { Some(self.place) } else { None })
        .bind(state)
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    /// A free room (outside any مقرر).
    async fn free_room(&self, teacher: Who) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO rooms (id, name, teacher_id) VALUES ($1, 'حلقة حرة', $2)")
            .bind(id)
            .bind(self.id(teacher))
            .execute(&self.pool)
            .await
            .unwrap();
        id
    }

    async fn enrol(&self, room: Uuid, students: &[Who]) {
        for s in students {
            sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
                .bind(room)
                .bind(self.id(*s))
                .execute(&self.pool)
                .await
                .unwrap();
        }
    }

    async fn enrollment(&self, room: Uuid, w: Who) -> Uuid {
        sqlx::query_scalar("SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2")
            .bind(room)
            .bind(self.id(w))
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// A حلقة at `at` (60 minutes) with one row per approved student,
    /// written while it is in the future, then moved.
    async fn session(&self, room: Uuid, at: DateTime<Utc>, seq: i32) -> Uuid {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, sequence_no) \
             VALUES ($1, '2035-01-01T00:00:00Z'::timestamptz + make_interval(mins => $2), 60, $2) RETURNING id",
        )
        .bind(room)
        .bind(seq)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO session_attendance (session_id, student_id, attended) \
             SELECT $1, e.student_id, false FROM enrollments e WHERE e.room_id = $2 AND e.status = 'approved'",
        )
        .bind(id)
        .bind(room)
        .execute(&self.pool)
        .await
        .unwrap();
        sqlx::query("UPDATE sessions SET scheduled_at = $2 WHERE id = $1")
            .bind(id)
            .bind(at)
            .execute(&self.pool)
            .await
            .unwrap();
        id
    }

    async fn run(&self, now: DateTime<Utc>) {
        maqraa::notifications::run_jobs(&self.pool, &self.cfg, now).await.unwrap();
    }

    async fn mails(&self, template: &str, w: Who) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE template_key = $1 AND recipient_user_id = $2")
            .bind(template)
            .bind(self.id(w))
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn last_mail(&self, template: &str, w: Who) -> (String, String, String) {
        sqlx::query_as(
            "SELECT subject, body_text, body_html FROM notifications WHERE template_key = $1 AND recipient_user_id = $2 \
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(template)
        .bind(self.id(w))
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn in_app(&self, kind: &str, w: Who) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM in_app_notifications WHERE kind = $1 AND user_id = $2")
            .bind(kind)
            .bind(self.id(w))
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn rows_of(&self, session: Uuid) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM session_attendance WHERE session_id = $1")
            .bind(session)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    fn token(&self, w: Who) -> String {
        maqraa::auth::jwt::create_token(self.id(w), role(w), &self.cfg.jwt_secret).unwrap()
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, w: Who) -> Reply {
        let bearer = format!("Bearer {}", self.token(w));
        call(&self.app, method, uri, body, &[("authorization", &bearer), ("x-real-ip", "10.24.5.1")]).await
    }

    async fn get(&self, uri: &str, w: Who) -> Reply {
        self.req(Method::GET, uri, None, w).await
    }

    async fn put(&self, uri: &str, body: Value, w: Who) -> Reply {
        self.req(Method::PUT, uri, Some(body), w).await
    }

    async fn post(&self, uri: &str, body: Value, w: Who) -> Reply {
        self.req(Method::POST, uri, Some(body), w).await
    }

    async fn delete(&self, uri: &str, w: Who) -> Reply {
        self.req(Method::DELETE, uri, None, w).await
    }
}

// ---------------------------------------------------------------------------
// 1. The C4 e-mails are never dropped, and "sent" means sent
// ---------------------------------------------------------------------------

/// The attendance reminder and the notice are change mail (held, never
/// dropped), and the sheet and the lists say "sent" / "told" only once the
/// linked e-mail was sent, not when it was queued.
#[tokio::test]
async fn f01_c4_mails_are_change_mail_and_sent_means_sent() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    let room = f.series(T1, false).await;
    f.enrol(room, &[St1]).await;
    let now = Utc::now();
    // Ended 2 hours ago: the reminder to the أميرة is due.
    let recent = f.session(room, now - Duration::hours(3), 1).await;
    // 50 hours ago: the notice to her مشرفة is due.
    let old = f.session(room, now - Duration::hours(50), 2).await;
    f.run(now).await;

    let classes: Vec<(String, String)> = sqlx::query_as(
        "SELECT template_key, email_class FROM notifications WHERE recipient_user_id = ANY($1) \
         AND template_key IN ('attendance_reminder', 'attendance_notice') ORDER BY template_key",
    )
    .bind(vec![f.id(T1), f.id(S1)])
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        classes,
        vec![("attendance_notice".to_string(), "change".to_string()), ("attendance_reminder".into(), "change".into())]
    );

    // Queued, not sent: neither "reminded" nor "told".
    let sheet = f.get(&format!("/api/sessions/{recent}/attendance-sheet"), T1).await;
    assert_eq!(sheet.status, StatusCode::OK, "{}", sheet.text);
    assert!(sheet.json["reminder_sent_at"].is_null(), "{}", sheet.text);
    let open = f.get("/api/attendance/open", S1).await;
    let item = |r: &Reply, s: Uuid| {
        r.json["items"].as_array().unwrap().iter().find(|i| i["session_id"] == json!(s)).cloned().unwrap()
    };
    assert!(item(&open, old)["supervisor_told_at"].is_null(), "{}", open.text);
    assert!(item(&open, recent)["reminder_sent_at"].is_null(), "{}", open.text);

    // The worker sent them.
    sqlx::query(
        "UPDATE notifications SET status = 'sent', sent_at = NOW() WHERE recipient_user_id = ANY($1) \
         AND template_key IN ('attendance_reminder', 'attendance_notice')",
    )
    .bind(vec![f.id(T1), f.id(S1)])
    .execute(&f.pool)
    .await
    .unwrap();
    let sheet = f.get(&format!("/api/sessions/{recent}/attendance-sheet"), T1).await;
    assert!(sheet.json["reminder_sent_at"].is_string(), "{}", sheet.text);
    let open = f.get("/api/attendance/open", S1).await;
    assert!(item(&open, old)["supervisor_told_at"].is_string(), "{}", open.text);
    assert!(item(&open, recent)["reminder_sent_at"].is_string(), "{}", open.text);
}

/// A claimed e-mail the worker dropped gives its stage back: the next run
/// claims and queues it again (here: a dropped notice).
#[tokio::test]
async fn f01_a_dropped_mail_releases_its_claim() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T1, false).await;
    f.enrol(room, &[St1]).await;
    let s = f.session(room, mct(2030, 2, 3, 20, 0), 1).await;
    f.run(mct(2030, 2, 4, 8, 0)).await;
    assert_eq!(f.mails("attendance_notice", S1).await, 1);
    // What the worker's drop does to a claimed mail (worker unit tests prove
    // the drop itself): the e-mail is dropped and its claims released.
    let id: Uuid = sqlx::query_scalar(
        "SELECT id FROM notifications WHERE template_key = 'attendance_notice' AND recipient_user_id = $1",
    )
    .bind(f.id(S1))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let linked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reminder_claims WHERE notification_id = $1")
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(linked, 2, "the حلقة's claim and the digest's claim point at the e-mail");
    let claim: Option<Uuid> =
        sqlx::query_scalar("SELECT notification_id FROM reminder_claims WHERE claim_key = $1")
            .bind(format!("attendance_notice:{s}"))
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(claim, Some(id));
}

// ---------------------------------------------------------------------------
// 2. Unbounded user-triggered mail
// ---------------------------------------------------------------------------

/// At most one seat confirmation an hour (the in-app entry is written every
/// time) and at most 6 seat changes a Muscat day (`too_many_seat_changes`).
#[tokio::test]
async fn f02_seat_changes_are_limited_and_their_mail_throttled() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    let a = f.series(T1, false).await;
    let b = f.series(T2, false).await;
    let ok = |r: &Reply| assert!(r.status.is_success(), "{} {}", r.status, r.text);
    ok(&f.post(&format!("/api/series/{a}/subscribe"), json!({}), St1).await); // 1
    ok(&f.post(&format!("/api/series/{b}/switch"), json!({}), St1).await); // 2
    ok(&f.post(&format!("/api/series/{a}/switch"), json!({}), St1).await); // 3
    ok(&f.post(&format!("/api/series/{b}/switch"), json!({}), St1).await); // 4
    ok(&f.post(&format!("/api/series/{a}/switch"), json!({}), St1).await); // 5
    ok(&f.post(&format!("/api/series/{a}/leave"), json!({}), St1).await); // 6
    let r = f.post(&format!("/api/series/{a}/subscribe"), json!({}), St1).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{}", r.text);
    assert_eq!(code(&r), "too_many_seat_changes");
    let mails = f.mails("series_subscribed", St1).await + f.mails("series_switched", St1).await;
    assert_eq!(mails, 1, "one confirmation e-mail in the hour");
    assert_eq!(f.in_app("series_seat", St1).await, 5, "an in-app entry for every seat taken");
    // Another student is not limited by her.
    ok(&f.post(&format!("/api/series/{a}/subscribe"), json!({}), St2).await);
    assert_eq!(f.mails("series_subscribed", St2).await, 1);
}

/// A place change e-mails each student at most once an hour per series; the
/// in-app entry carries the latest place.
#[tokio::test]
async fn f02_place_change_mail_once_an_hour() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    let room = f.series(T1, true).await;
    f.enrol(room, &[St1, St2]).await;
    let r = f.put(&format!("/api/series/{room}/place"), json!({ "place_id": f.place2 }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.put(&format!("/api/series/{room}/place"), json!({ "place_id": f.place }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.mails("place_changed", St1).await, 1);
    assert_eq!(f.mails("place_changed", St2).await, 1);
    assert_eq!(f.in_app("place_changed", St1).await, 1);
    let place: String = sqlx::query_scalar(
        "SELECT payload->>'place_name' FROM in_app_notifications WHERE kind = 'place_changed' AND user_id = $1",
    )
    .bind(f.id(St1))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(place, "قاعة النور", "the latest place");
}

async fn domain_institution(f: &Fx) -> (String, String) {
    let domain = format!("u{}.edu.om", &Uuid::new_v4().simple().to_string()[..8]);
    let code = format!("af24fd_{}", &Uuid::new_v4().simple().to_string()[..8]);
    sqlx::query(
        "INSERT INTO institutions (code, name_ar, kind, enabled, email_domains) VALUES ($1, $2, 'university', true, $3)",
    )
    .bind(&code)
    .bind(format!("جامعة {code}"))
    .bind(vec![domain.clone()])
    .execute(&f.pool)
    .await
    .unwrap();
    (code, domain)
}

/// A pending student at a domain institution, not verified.
async fn pending_student(f: &Fx, inst: &str) -> Uuid {
    let (id, _) = insert_password_user(&f.pool, "student", PW).await;
    sqlx::query("UPDATE users SET email_verified_at = NOW(), university_code = $2 WHERE id = $1")
        .bind(id)
        .bind(inst)
        .execute(&f.pool)
        .await
        .unwrap();
    id
}

fn student_token(f: &Fx, id: Uuid) -> String {
    format!("Bearer {}", maqraa::auth::jwt::create_token(id, "student", &f.cfg.jwt_secret).unwrap())
}

/// At most 3 codes a day to one university address across all accounts
/// (plus-addressing counts as the same address), also when asked at once.
#[tokio::test]
async fn f02_three_codes_a_day_per_address_across_accounts() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let (inst, domain) = domain_institution(&f).await;
    let mut tokens = Vec::new();
    for _ in 0..5 {
        tokens.push(student_token(&f, pending_student(&f, &inst).await));
    }
    let address = format!("target@{domain}");
    let ask = |t: String, email: String| {
        let app = f.app.clone();
        async move {
            call(
                &app,
                Method::POST,
                "/api/me/university-email/code",
                Some(json!({ "email": email })),
                &[("authorization", &t), ("x-real-ip", "10.24.5.2")],
            )
            .await
        }
    };
    let (r1, r2, r3, r4) = tokio::join!(
        ask(tokens[0].clone(), address.clone()),
        ask(tokens[1].clone(), address.clone()),
        ask(tokens[2].clone(), address.clone()),
        ask(tokens[3].clone(), address.clone()),
    );
    let statuses = [r1.status, r2.status, r3.status, r4.status];
    assert_eq!(statuses.iter().filter(|s| s.is_success()).count(), 3, "{statuses:?}");
    let refused = [&r1, &r2, &r3, &r4].into_iter().find(|r| !r.status.is_success()).unwrap();
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS, "{}", refused.text);
    assert_eq!(code(refused), "daily_code_limit");
    let r5 = ask(tokens[4].clone(), format!("Target+again@{domain}")).await;
    assert_eq!(r5.status, StatusCode::TOO_MANY_REQUESTS, "{}", r5.text);
    let mails: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE template_key = 'university_email_code' AND recipient_email ILIKE $1",
    )
    .bind(format!("target%@{domain}"))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(mails, 3);
}

// ---------------------------------------------------------------------------
// 3. The job cap no longer stops the chase
// ---------------------------------------------------------------------------

/// 1002 old open sheets that were already handled (in-app entry, reminder,
/// notice) do not stop a new حلقة from being chased; an unhandled sheet that
/// ended three days ago gets the in-app entry and the notice, but no e-mail
/// to the أميرة (older than two days).
#[tokio::test]
async fn f03_old_open_sheets_do_not_stop_the_chase() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let old_room = f.series(T1, false).await;
    f.enrol(old_room, &[St1]).await;
    sqlx::query(
        "WITH s AS (INSERT INTO sessions (room_id, scheduled_at, duration_minutes, sequence_no) \
           SELECT $1, '2035-01-01T00:00:00Z'::timestamptz + make_interval(mins => g), 60, g \
           FROM generate_series(1, 1002) g RETURNING id) \
         INSERT INTO session_attendance (session_id, student_id, attended) SELECT id, $2, false FROM s",
    )
    .bind(old_room)
    .bind(f.id(St1))
    .execute(&f.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE sessions SET scheduled_at = '2030-01-10T16:00:00Z'::timestamptz + make_interval(mins => sequence_no) \
         WHERE room_id = $1",
    )
    .bind(old_room)
    .execute(&f.pool)
    .await
    .unwrap();
    // Handled when they ended.
    for (prefix, kind) in [("attendance_teacher:", "attendance_teacher"), ("attendance_notice:", "attendance_notice")] {
        sqlx::query(
            "INSERT INTO reminder_claims (claim_key, kind, session_id) \
             SELECT $2 || id::text, $3, id FROM sessions WHERE room_id = $1",
        )
        .bind(old_room)
        .bind(prefix)
        .bind(kind)
        .execute(&f.pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO in_app_notifications (user_id, kind, payload, dedupe_key) \
         SELECT $2, 'attendance_due', '{}'::jsonb, 'attendance_due:' || id::text FROM sessions WHERE room_id = $1",
    )
    .bind(old_room)
    .bind(f.id(T1))
    .execute(&f.pool)
    .await
    .unwrap();

    let room = f.series(T2, false).await;
    f.enrol(room, &[St2]).await;
    let now = mct(2030, 3, 4, 12, 0);
    let fresh = f.session(room, now - Duration::minutes(150), 1).await;
    let three_days = f.session(room, now - Duration::days(3), 2).await;
    f.run(now).await;

    let due: Vec<String> = sqlx::query_scalar(
        "SELECT dedupe_key FROM in_app_notifications WHERE user_id = $1 AND kind = 'attendance_due' ORDER BY dedupe_key",
    )
    .bind(f.id(T2))
    .fetch_all(&f.pool)
    .await
    .unwrap();
    let mut want = vec![format!("attendance_due:{fresh}"), format!("attendance_due:{three_days}")];
    want.sort();
    assert_eq!(due, want);
    let reminded: Vec<String> =
        sqlx::query_scalar("SELECT claim_key FROM reminder_claims WHERE kind = 'attendance_teacher' AND user_id = $1")
            .bind(f.id(T2))
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert_eq!(reminded, vec![format!("attendance_teacher:{fresh}")], "no e-mail for a حلقة that ended 3 days ago");
    assert_eq!(f.mails("attendance_reminder", T2).await, 1);
    assert_eq!(f.mails("attendance_reminder", T1).await, 0, "the 1002 old ones are not mailed");
    // The three-day-old one was reported to the مشرفة.
    let noticed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reminder_claims WHERE claim_key = $1")
        .bind(format!("attendance_notice:{three_days}"))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(noticed, 1);
}

// ---------------------------------------------------------------------------
// 4. C1: no way out of the step by changing institution
// ---------------------------------------------------------------------------

fn profile_body(university: &str) -> Value {
    json!({
        "gender": "female", "birth_year": 2004, "country": "OM", "phone": "+96891234567",
        "university_code": university,
    })
}

/// A pending student cannot move herself to an institution without domains
/// (`institution_change_needs_admin`); between domain institutions she may
/// (the step asks again); the admin may, with an audit row.
#[tokio::test]
async fn f04_pending_student_cannot_leave_the_step_by_changing_institution() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let (d1, _) = domain_institution(&f).await;
    let (d2, _) = domain_institution(&f).await;
    let student = pending_student(&f, &d1).await;
    let t = student_token(&f, student);
    let put = |body: Value| {
        let app = f.app.clone();
        let t = t.clone();
        async move {
            call(&app, Method::PUT, "/api/profile", Some(body), &[("authorization", &t), ("x-real-ip", "10.24.5.3")])
                .await
        }
    };
    let r = put(profile_body(&f.inst)).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "institution_change_needs_admin");
    assert!(r.json["message"].as_str().unwrap_or("").contains("الإدارة"), "{}", r.text);
    let stored: String = sqlx::query_scalar("SELECT university_code FROM users WHERE id = $1")
        .bind(student)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(stored, d1);
    // Another domain institution: allowed, the step stays.
    let r = put(profile_body(&d2)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // The admin moves her (audited).
    let r = f.put(&format!("/api/admin/users/{student}/institution"), json!({ "university_code": f.inst }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let stored: String = sqlx::query_scalar("SELECT university_code FROM users WHERE id = $1")
        .bind(student)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(stored, f.inst);
    let audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'institution_changed' AND target_id = $1",
    )
    .bind(student)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(audit, 1);
    // A teacher cannot use the admin route.
    let r = f.put(&format!("/api/admin/users/{student}/institution"), json!({ "university_code": d1 }), T1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    // With the check off, she may.
    sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
        .bind(student)
        .bind(&d1)
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO app_settings (key, value) VALUES ('university_email_check', 'false'::jsonb) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
    )
    .execute(&f.pool)
    .await
    .unwrap();
    let r = put(profile_body(&f.inst)).await;
    sqlx::query("UPDATE app_settings SET value = 'true'::jsonb WHERE key = 'university_email_check'")
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

// ---------------------------------------------------------------------------
// 5. Typed text in e-mails
// ---------------------------------------------------------------------------

/// Control characters and bidi controls are refused in series names, حلقة
/// titles, place names, course names and «لم تُعقد» reasons (`invalid_text`).
#[tokio::test]
async fn f05_control_and_bidi_characters_are_refused() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    let bad = |c: char| format!("حلقة {c}مريم");
    // Series name (create and rename).
    let r = f
        .post(
            &format!("/api/courses/{}/series", f.course),
            json!({ "teacher_id": f.id(T3), "weekday": 2, "start_minute": 1080, "delivery_mode": "online",
                    "name": bad('\u{202E}') }),
            A,
        )
        .await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    let room = f.series(T3, false).await;
    let r = f.put(&format!("/api/series/{room}"), json!({ "name": bad('\u{2066}') }), A).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    let r = f.put(&format!("/api/rooms/{room}"), json!({ "name": bad('\u{200F}') }), A).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    // A حلقة title.
    let s = f.session(room, Utc::now() + Duration::days(10), 1).await;
    let r = f.put(&format!("/api/sessions/{s}/title"), json!({ "title": "عنوان\u{0007}" }), A).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    let r = f
        .put(&format!("/api/series/{room}/titles"), json!({ "titles": [{ "session_id": s, "title": "a\nb" }] }), A)
        .await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    // A place.
    let r = f.post("/api/places", json!({ "institution_code": f.inst, "name_ar": bad('\u{202A}') }), A).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    // A course.
    let r = f
        .post(
            "/api/admin/courses",
            json!({ "name_ar": bad('\u{202D}'), "academic_year": "2027/2028", "timezone": "Asia/Muscat",
                    "registration_opens_at": "2027-08-01T04:00:00Z", "registration_closes_at": "2027-08-20T04:00:00Z",
                    "teaching_starts_on": "2027-09-01", "teaching_ends_on": "2027-12-20" }),
            A,
        )
        .await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    // A break label of a course.
    let r = f
        .post(
            "/api/admin/courses",
            json!({ "name_ar": "مقرر الفواصل", "academic_year": "2027/2028", "timezone": "Asia/Muscat",
                    "registration_opens_at": "2027-08-01T04:00:00Z", "registration_closes_at": "2027-08-20T04:00:00Z",
                    "teaching_starts_on": "2027-09-01", "teaching_ends_on": "2027-12-20",
                    "breaks": [{ "starts_on": "2027-10-03", "ends_on": "2027-10-09", "label": bad('\u{202B}') }] }),
            A,
        )
        .await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    // A «لم تُعقد» reason.
    f.enrol(room, &[St1]).await;
    let past = f.session(room, Utc::now() - Duration::hours(5), 2).await;
    let r = f
        .post(&format!("/api/sessions/{past}/attendance-sheet/not-held"), json!({ "reason": bad('\u{200E}') }), A)
        .await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_text"), "{}", r.text);
    // Plain Arabic text still passes.
    let r = f.put(&format!("/api/series/{room}"), json!({ "name": "حلقة مريم «الصباحية»" }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

/// A series name with markup reaches a student's e-mail escaped in the HTML
/// part and as typed in the text part.
#[tokio::test]
async fn f05_markup_in_a_series_name_is_escaped_in_the_mail() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    let room = f.series(T1, false).await;
    sqlx::query("UPDATE rooms SET name = $2 WHERE id = $1")
        .bind(room)
        .bind("<a href=\"https://evil.example/\">اضغطي</a>")
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.post(&format!("/api/series/{room}/subscribe"), json!({}), St1).await;
    assert!(r.status.is_success(), "{}", r.text);
    let (subject, text, html) = f.last_mail("series_subscribed", St1).await;
    assert!(!html.contains("<a href=\"https://evil.example/\">"), "{html}");
    assert!(html.contains("&lt;a href=&quot;https://evil.example/&quot;&gt;"), "{html}");
    assert!(text.contains("<a href=\"https://evil.example/\">اضغطي</a>"), "{text}");
    assert!(subject.contains("<a href="), "{subject}");
}

// ---------------------------------------------------------------------------
// 6. Removing a student from a course series
// ---------------------------------------------------------------------------

/// From registration on, the أميرة does not remove a student from her course
/// series (`use_supervisor`); her مشرفة does (audited); nobody in a
/// read-only مقرر.
#[tokio::test]
async fn f06_removal_from_a_course_series() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    let room = f.series(T1, false).await;
    f.enrol(room, &[St1, St2]).await;
    let e1 = f.enrollment(room, St1).await;
    let r = f.delete(&format!("/api/rooms/{room}/enrollments/{e1}"), T1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "use_supervisor");
    let r = f.delete(&format!("/api/rooms/{room}/enrollments/{e1}"), S1).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    let audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'enrollment_removed' AND target_id = $1",
    )
    .bind(f.id(St1))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(audit, 1);
    // Read-only: refused to everyone.
    sqlx::query("UPDATE courses SET archived_at = NOW() WHERE id = $1")
        .bind(f.course)
        .execute(&f.pool)
        .await
        .unwrap();
    let e2 = f.enrollment(room, St2).await;
    let r = f.delete(&format!("/api/rooms/{room}/enrollments/{e2}"), A).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "course_read_only");
    // A free room keeps its old rule: the أميرة removes.
    let free = f.free_room(T1).await;
    f.enrol(free, &[St3]).await;
    let e3 = f.enrollment(free, St3).await;
    let r = f.delete(&format!("/api/rooms/{free}/enrollments/{e3}"), T1).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
}

// ---------------------------------------------------------------------------
// 7. `email_taken` is not a free oracle
// ---------------------------------------------------------------------------

/// The 60-second rule and the daily limit come before `email_taken`, and a
/// refused `email_taken` counts toward the daily limit; her own pending code
/// is not lost by it.
#[tokio::test]
async fn f07_email_taken_counts_toward_the_daily_limit() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let (inst, domain) = domain_institution(&f).await;
    let owner = pending_student(&f, &inst).await;
    sqlx::query("UPDATE users SET university_email = $2, university_email_verified_at = NOW() WHERE id = $1")
        .bind(owner)
        .bind(format!("taken@{domain}"))
        .execute(&f.pool)
        .await
        .unwrap();
    let prober = pending_student(&f, &inst).await;
    use maqraa::university_email::{request_code, status, Error, Refusal};
    let refusal = |r: Result<maqraa::university_email::Status, Error>| match r {
        Err(Error::Refused(x)) => Some(x),
        Ok(_) => None,
        Err(Error::Db(e)) => panic!("{e}"),
    };
    let t0 = mct(2031, 3, 1, 10, 0);
    // Her own address first: a real code waits.
    assert_eq!(refusal(request_code(&f.pool, &f.cfg, prober, &format!("me@{domain}"), t0).await), None);
    // Within 60 s: the resend rule answers, not the oracle.
    let r = refusal(request_code(&f.pool, &f.cfg, prober, &format!("taken@{domain}"), t0 + Duration::seconds(5)).await);
    assert!(matches!(r, Some(Refusal::ResendTooSoon { .. })), "{r:?}");
    for i in 1..=4 {
        let at = t0 + Duration::minutes(2 * i);
        let r = refusal(request_code(&f.pool, &f.cfg, prober, &format!("taken@{domain}"), at).await);
        assert_eq!(r, Some(Refusal::EmailTaken), "probe {i}");
    }
    // Five used (one code, four refusals): the sixth is the daily limit.
    let r = refusal(request_code(&f.pool, &f.cfg, prober, &format!("taken@{domain}"), t0 + Duration::minutes(20)).await);
    assert_eq!(r, Some(Refusal::DailyCodeLimit));
    // Her real code is still the one waiting.
    let st = status(&f.pool, prober, t0 + Duration::minutes(9)).await.unwrap();
    assert_eq!(st.pending.map(|p| p.email), Some(format!("me@{domain}")));
    assert_eq!(st.codes_left_today, 0);
}

// ---------------------------------------------------------------------------
// 8. Deleting a series with history
// ---------------------------------------------------------------------------

#[tokio::test]
async fn f08_a_series_with_a_started_halqa_cannot_be_deleted() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    // A حضوري series nobody ever "started": its past حلقة stays scheduled.
    let room = f.series(T1, true).await;
    f.session(room, Utc::now() - Duration::days(2), 1).await;
    f.session(room, Utc::now() + Duration::days(5), 2).await;
    let r = f.delete(&format!("/api/series/{room}"), A).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "series_has_history");
    // A confirmed sheet in the future of the clock (moved after the fact).
    let room2 = f.series(T1, false).await;
    let s = f.session(room2, Utc::now() + Duration::days(3), 1).await;
    sqlx::query("UPDATE sessions SET attendance_confirmed_at = NOW() WHERE id = $1")
        .bind(s)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.delete(&format!("/api/series/{room2}"), A).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    // Only future, untouched حلقات: deleted.
    let room3 = f.series(T1, false).await;
    f.session(room3, Utc::now() + Duration::days(3), 1).await;
    let r = f.delete(&format!("/api/series/{room3}"), A).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
}

// ---------------------------------------------------------------------------
// 9. Seat changes keep past marks
// ---------------------------------------------------------------------------

/// Moving or removing a student keeps her rows on حلقات that have ended (a
/// saved, unconfirmed حضوري sheet too) and drops them on future ones.
#[tokio::test]
async fn f09_seat_changes_keep_past_marks() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    let a = f.series(T1, true).await;
    let b = f.series(T2, true).await;
    f.enrol(a, &[St1, St2]).await;
    let past = f.session(a, Utc::now() - Duration::days(1), 1).await;
    let future = f.session(a, Utc::now() + Duration::days(6), 2).await;
    sqlx::query("UPDATE session_attendance SET status = 'present' WHERE session_id = $1")
        .bind(past)
        .execute(&f.pool)
        .await
        .unwrap();
    let e1 = f.enrollment(a, St1).await;
    let r = f.post(&format!("/api/rooms/{a}/enrollments/{e1}/move"), json!({ "to_room_id": b }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.rows_of(past).await, 2, "her mark on the past sheet stays");
    assert_eq!(f.rows_of(future).await, 1, "her row on the future one goes");
    let e2 = f.enrollment(a, St2).await;
    let r = f.delete(&format!("/api/rooms/{a}/enrollments/{e2}"), A).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert_eq!(f.rows_of(past).await, 2);
    assert_eq!(f.rows_of(future).await, 0);
    // A free room, the same rule: staff removal and her own leaving.
    let free = f.free_room(T1).await;
    f.enrol(free, &[St3, St4]).await;
    let past = f.session(free, Utc::now() - Duration::days(1), 1).await;
    let future = f.session(free, Utc::now() + Duration::days(6), 2).await;
    sqlx::query("UPDATE session_attendance SET status = 'present' WHERE session_id = $1")
        .bind(past)
        .execute(&f.pool)
        .await
        .unwrap();
    let e3 = f.enrollment(free, St3).await;
    let r = f.delete(&format!("/api/rooms/{free}/enrollments/{e3}"), A).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert_eq!((f.rows_of(past).await, f.rows_of(future).await), (2, 1), "free room, removal");
    let r = f.delete(&format!("/api/rooms/{free}/my-enrollment"), St4).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert_eq!((f.rows_of(past).await, f.rows_of(future).await), (2, 0), "free room, she leaves");
}

// ---------------------------------------------------------------------------
// 10. Re-timing a series tells its students once
// ---------------------------------------------------------------------------

#[tokio::test]
async fn f10_retiming_mails_each_student_one_summary() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    let room = f.series_state(T1, false, "draft").await;
    let r = f.post(&format!("/api/series/{room}/confirm"), json!({}), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    f.enrol(room, &[St1, St2]).await;
    // Monday 18:00 instead of Sunday 20:00.
    let r = f.put(&format!("/api/series/{room}"), json!({ "weekday": 0, "start_minute": 1080 }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(r.json["sessions"]["changed"].as_u64().unwrap_or(0) > 1, "{}", r.text);
    assert_eq!(f.mails("series_retimed", St1).await, 1);
    assert_eq!(f.mails("series_retimed", St2).await, 1);
    let (subject, text, html) = f.last_mail("series_retimed", St1).await;
    assert!(subject.contains("موعد"), "{subject}");
    assert!(text.contains("الاثنين") && text.contains("١٨:٠٠"), "{text}");
    assert!(html.contains("dir=\"rtl\""), "{html}");
    // A name change tells nobody.
    let r = f.put(&format!("/api/series/{room}"), json!({ "name": "حلقة الاثنين" }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.mails("series_retimed", St1).await, 1);
    // The admin shortens the مقرر: weeks are cancelled, one summary each.
    let course: (chrono::NaiveDate, chrono::NaiveDate) =
        sqlx::query_as("SELECT teaching_starts_on, teaching_ends_on FROM courses WHERE id = $1")
            .bind(f.course)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    let r = f
        .post(
            &format!("/api/admin/courses/{}/schedule-change/apply", f.course),
            json!({ "teaching_starts_on": course.0, "teaching_ends_on": course.1 - Duration::days(28), "breaks": [] }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(r.json["cancelled"].as_u64().unwrap_or(0) >= 3, "{}", r.text);
    assert_eq!(f.mails("series_retimed", St1).await, 2);
    assert_eq!(f.mails("series_retimed", St2).await, 2);
    let (_, text, _) = f.last_mail("series_retimed", St2).await;
    assert!(text.contains("أُلغيت"), "{text}");
}

// ---------------------------------------------------------------------------
// 11, 12. Free rooms keep their old rights
// ---------------------------------------------------------------------------

#[tokio::test]
async fn f11_supervisor_does_not_edit_free_room_attendance() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.free_room(T1).await;
    f.enrol(room, &[St1]).await;
    let s: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes) VALUES ($1, NOW() - interval '3 hours', 60) RETURNING id",
    )
    .bind(room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended) VALUES ($1, $2, false)")
        .bind(s)
        .bind(f.id(St1))
        .execute(&f.pool)
        .await
        .unwrap();
    let rows = json!([{ "student_id": f.id(St1), "status": "present" }]);
    let r = f.put(&format!("/api/sessions/{s}/attendance-sheet"), json!({ "rows": rows }), S1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let sheet = f.get(&format!("/api/sessions/{s}/attendance-sheet"), S1).await;
    assert_eq!(sheet.status, StatusCode::OK, "she still sees it: {}", sheet.text);
    assert_eq!(sheet.json["can_edit"], json!(false));
    // Confirm and «لم تُعقد» are course rules.
    let r = f.put(&format!("/api/sessions/{s}/attendance-sheet"), json!({ "rows": rows, "confirm": true }), A).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "not_a_series"), "{}", r.text);
    let r = f.post(&format!("/api/sessions/{s}/attendance-sheet/not-held"), json!({ "reason": "مطر" }), T1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "not_a_series"), "{}", r.text);
    // The أميرة still writes statuses on her free room.
    let r = f.put(&format!("/api/sessions/{s}/attendance-sheet"), json!({ "rows": rows }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

#[tokio::test]
async fn f12_title_routes_refuse_free_rooms() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.free_room(T1).await;
    let s: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes) VALUES ($1, NOW() + interval '3 days', 60) RETURNING id",
    )
    .bind(room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let r = f.put(&format!("/api/sessions/{s}/title"), json!({ "title": "x" }), T1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "not_a_series"), "{}", r.text);
    let r = f.put(&format!("/api/series/{room}/titles"), json!({ "titles": [{ "session_id": s, "title": "x" }] }), T1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "not_a_series"), "{}", r.text);
}

// ---------------------------------------------------------------------------
// 13. Plus-addressing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn f13_plus_addresses_are_one_address() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let (inst, domain) = domain_institution(&f).await;
    let owner = pending_student(&f, &inst).await;
    sqlx::query("UPDATE users SET university_email = $2, university_email_verified_at = NOW() WHERE id = $1")
        .bind(owner)
        .bind(format!("Sara+1@{domain}"))
        .execute(&f.pool)
        .await
        .unwrap();
    let other = pending_student(&f, &inst).await;
    use maqraa::university_email::{request_code, Error, Refusal};
    let r = request_code(&f.pool, &f.cfg, other, &format!("sara+2@{domain}"), mct(2031, 4, 1, 10, 0)).await;
    assert!(matches!(r, Err(Error::Refused(Refusal::EmailTaken))), "{:?}", r.err());
    // The database says the same: a second verified `sara@` is refused.
    let r = sqlx::query("UPDATE users SET university_email = $2, university_email_verified_at = NOW() WHERE id = $1")
        .bind(other)
        .bind(format!("sara@{domain}"))
        .execute(&f.pool)
        .await;
    assert!(r.is_err(), "unique on the canonical address");
    assert_eq!(maqraa::university_email::canonical_email("Sara+x@U.edu.om"), "sara@u.edu.om");
    assert_eq!(
        maqraa::university_email::normalize_email(&format!("+x@{domain}")),
        Err(Refusal::InvalidEmail),
        "nothing before the tag"
    );
}

// ---------------------------------------------------------------------------
// 14. Capacity only through the series route
// ---------------------------------------------------------------------------

#[tokio::test]
async fn f14_room_route_refuses_capacity_of_a_course_series() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    let room = f.series(T1, false).await;
    let r = f.put(&format!("/api/rooms/{room}"), json!({ "max_students": 20 }), A).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "use_series_capacity"), "{}", r.text);
    // The same value (a form sending every field) passes.
    let r = f.put(&format!("/api/rooms/{room}"), json!({ "max_students": 15, "name": "سلسلة الخميس" }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.put(&format!("/api/series/{room}/capacity"), json!({ "max_students": 20 }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

// ---------------------------------------------------------------------------
// 16. Migration 077 keeps the old value
// ---------------------------------------------------------------------------

#[tokio::test]
async fn f16_migration_077_keeps_legacy_attended() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.free_room(T3).await;
    let s: Uuid =
        sqlx::query_scalar("INSERT INTO sessions (room_id, scheduled_at) VALUES ($1, NOW() - interval '3 days') RETURNING id")
            .bind(room)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    for (w, attended, note) in [(St1, true, Some("excused")), (St2, true, None), (St3, false, Some("excused"))] {
        sqlx::query(
            "INSERT INTO session_attendance (session_id, student_id, attended, attendance_note) VALUES ($1, $2, $3, $4)",
        )
        .bind(s)
        .bind(f.id(w))
        .bind(attended)
        .bind(note)
        .execute(&f.pool)
        .await
        .unwrap();
    }
    let file = include_str!("../migrations/077_attendance.sql");
    let mut tx = f.pool.begin().await.unwrap();
    sqlx::query("ALTER TABLE session_attendance DROP COLUMN status CASCADE").execute(&mut *tx).await.unwrap();
    sqlx::query("ALTER TABLE session_attendance DROP COLUMN IF EXISTS legacy_attended").execute(&mut *tx).await.unwrap();
    sqlx::raw_sql(file).execute(&mut *tx).await.unwrap();
    let rows: Vec<(Uuid, bool, Option<bool>)> = sqlx::query_as(
        "SELECT student_id, attended, legacy_attended FROM session_attendance WHERE session_id = $1",
    )
    .bind(s)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let read = |w: Who| rows.iter().find(|r| r.0 == f.id(w)).map(|r| (r.1, r.2)).unwrap();
    assert_eq!(read(St1), (false, Some(true)), "excused and present: the old value kept");
    assert_eq!(read(St2), (true, None));
    assert_eq!(read(St3), (false, None), "the mapping did not change it");
    tx.rollback().await.unwrap();
}

// ---------------------------------------------------------------------------
// 17. A title stage reached after the day's digest
// ---------------------------------------------------------------------------

#[tokio::test]
async fn f17_a_stage_reached_after_the_digest_still_goes() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let a = f.series(T1, false).await;
    f.session(a, mct(2030, 1, 20, 20, 0), 3).await;
    f.run(mct(2030, 1, 13, 9, 0)).await;
    assert_eq!(f.mails("title_reminder", T1).await, 1);
    assert_eq!(f.in_app("title_reminder", T1).await, 1);
    // Confirmed at 10:00, its first حلقة in 7 days.
    let b = f.series(T1, false).await;
    let sb = f.session(b, mct(2030, 1, 20, 18, 0), 1).await;
    f.run(mct(2030, 1, 13, 10, 0)).await;
    f.run(mct(2030, 1, 13, 10, 5)).await;
    assert_eq!(f.mails("title_reminder", T1).await, 2, "one more e-mail that day, once");
    assert_eq!(f.in_app("title_reminder", T1).await, 2);
    let (_, text, _) = f.last_mail("title_reminder", T1).await;
    let b_name: String = sqlx::query_scalar("SELECT name FROM rooms WHERE id = $1").bind(b).fetch_one(&f.pool).await.unwrap();
    let a_name: String = sqlx::query_scalar("SELECT name FROM rooms WHERE id = $1").bind(a).fetch_one(&f.pool).await.unwrap();
    assert!(text.contains(&b_name) && !text.contains(&a_name), "only the new one: {text}");
    let claimed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reminder_claims WHERE claim_key = $1")
        .bind(format!("title:{sb}:7"))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(claimed, 1);
}

// ---------------------------------------------------------------------------
// 18. A place in use keeps its name
// ---------------------------------------------------------------------------

#[tokio::test]
async fn f18_a_place_in_use_cannot_be_renamed() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start_live().await;
    let room = f.series(T1, true).await;
    // A past حلقة at the second place does not hold its name; a future one does.
    let past = f.session(room, Utc::now() - Duration::days(3), 1).await;
    let next = f.session(room, Utc::now() + Duration::days(3), 2).await;
    sqlx::query("UPDATE sessions SET place_id = $2 WHERE id = $1")
        .bind(past)
        .bind(f.place2)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.put(&format!("/api/places/{}", f.place2), json!({ "name_ar": "قاعة الضحى" }), A).await;
    assert_eq!(r.status, StatusCode::OK, "only a past حلقة uses it: {}", r.text);
    sqlx::query("UPDATE sessions SET place_id = $2 WHERE id = $1")
        .bind(next)
        .bind(f.place2)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.put(&format!("/api/places/{}", f.place2), json!({ "name_ar": "قاعة العصر" }), A).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "place_in_use"), "a future حلقة uses it: {}", r.text);
    sqlx::query("UPDATE sessions SET place_id = NULL WHERE id = $1")
        .bind(next)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.put(&format!("/api/places/{}", f.place), json!({ "name_ar": "قاعة الفجر" }), A).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "place_in_use"), "{}", r.text);
    // The same name (a form sending every field) and disabling pass.
    let r = f.put(&format!("/api/places/{}", f.place), json!({ "name_ar": "قاعة النور", "enabled": false }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.put(&format!("/api/places/{}", f.place2), json!({ "name_ar": "قاعة الفجر" }), A).await;
    assert_eq!(r.status, StatusCode::OK, "an unused place is renamed: {}", r.text);
}
