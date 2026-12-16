// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase E: change requests and the new year (study phases 5 and 6;
//! R8, D1, D9-D11, owner question 5, section 4.1).
//!
//! Fixture: admin A; supervisors S1 (over T1) and S2 (over T2); teachers T1
//! and T2 at institution X (with one place), T3 with no supervisor; students
//! made per test. Series are added by the admin (confirmed at once, every
//! future week generated) unless a test needs a draft.
//!
//! Courses are global (two that overlap are refused), so every test holds one
//! lock and starts by deleting every course and course series. Concurrency
//! rules use real concurrent requests on a multi-thread runtime.
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike, Utc};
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
    s2: U,
    t1: U,
    t2: U,
    t3: U,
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

fn code(r: &Reply) -> &str {
    r.json["code"].as_str().unwrap_or("")
}

fn id_of(r: &Reply) -> Uuid {
    r.json["id"].as_str().unwrap_or_else(|| panic!("no id: {}", r.text)).parse().unwrap()
}

/// The local date and minute of an instant in Muscat.
fn local(at: DateTime<Utc>) -> (NaiveDate, i16, i16) {
    let l = at.with_timezone(&MUSCAT);
    (l.date_naive(), (l.hour() * 60 + l.minute()) as i16, l.weekday().num_days_from_monday() as i16)
}

/// Fix pass 2 (finding 1): a one-time move stays inside its course week
/// (seven days from the first teaching day `start`). The day `k` days after
/// `d`, wrapped into `d`'s course week (another day of that week when `k` is
/// not a multiple of 7).
fn same_week_day(start: NaiveDate, d: NaiveDate, k: i64) -> NaiveDate {
    let week_start = start + Duration::days(7 * (d - start).num_days().div_euclid(7));
    week_start + Duration::days(((d - week_start).num_days() + k).rem_euclid(7))
}

fn muscat(date: NaiveDate, minute: i16) -> DateTime<Utc> {
    MUSCAT
        .from_local_datetime(&date.and_hms_opt((minute / 60) as u32, (minute % 60) as u32, 0).unwrap())
        .single()
        .unwrap()
        .with_timezone(&Utc)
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
        let inst_x = format!("af24e_{}", &Uuid::new_v4().simple().to_string()[..8]);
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
        let place_x: Uuid =
            sqlx::query_scalar("INSERT INTO places (institution_code, name_ar) VALUES ($1, 'القاعة ٥') RETURNING id")
                .bind(&inst_x)
                .fetch_one(&pool)
                .await
                .unwrap();
        Some(Fx { pool, cfg, app, a, s1, s2, t1, t2, t3, place_x })
    }

    /// A student who finished the profile step: she has an institution (the
    /// fixture's, no e-mail domains), as joining a course series needs one
    /// while the university check is on.
    async fn student(&self) -> U {
        let s = user(&self.pool, "student").await;
        sqlx::query("UPDATE users SET university_code = (SELECT institution_code FROM places WHERE id = $2) WHERE id = $1")
            .bind(s.id)
            .bind(self.place_x)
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
        call(&self.app, method, uri, body, &[("authorization", &bearer), ("x-real-ip", "10.24.5.1")]).await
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

    /// A published course; teaching from `starts` for 8 weeks (56 days).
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

    /// Registration open now; teaching from day 10.
    async fn open_course(&self) -> Uuid {
        let now = Utc::now();
        self.course(now - Duration::hours(1), now + Duration::days(5), now.date_naive() + Duration::days(10))
            .await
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

    async fn sessions_of(&self, room: Uuid) -> Vec<(Uuid, DateTime<Utc>, Option<i32>, String)> {
        sqlx::query_as(
            "SELECT id, scheduled_at, sequence_no, status::text FROM sessions WHERE room_id = $1 ORDER BY scheduled_at",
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

    /// In-app entries of a kind for a user: (unread, read).
    async fn entries(&self, kind: &str, u: U) -> (i64, i64) {
        sqlx::query_as(
            "SELECT COUNT(*) FILTER (WHERE read_at IS NULL), COUNT(*) FILTER (WHERE read_at IS NOT NULL) \
             FROM in_app_notifications WHERE kind = $1 AND user_id = $2",
        )
        .bind(kind)
        .bind(u.id)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// The audit rows of an action written by this fixture's staff.
    async fn audit(&self, action: &str) -> Vec<Value> {
        sqlx::query_scalar("SELECT details FROM audit_log WHERE action = $1 AND actor_id = ANY($2) ORDER BY id")
            .bind(action)
            .bind(vec![self.a.id, self.s1.id, self.s2.id])
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }

    /// The decider's in-app entry of one request: (unread, read).
    async fn entry(&self, u: U, request: Uuid) -> (i64, i64) {
        sqlx::query_as(
            "SELECT COUNT(*) FILTER (WHERE read_at IS NULL), COUNT(*) FILTER (WHERE read_at IS NOT NULL)              FROM in_app_notifications WHERE kind = 'change_request' AND user_id = $1 AND dedupe_key = $2",
        )
        .bind(u.id)
        .bind(format!("change_request:{request}"))
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn switch(&self, key: &str, on: bool) {
        let r = self.put("/api/admin/role-settings", json!({ "key": key, "enabled": on }), self.a).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }

    /// Asks to move one حلقة to `date` at `minute` (course zone).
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

    async fn approve(&self, request: Uuid, by: U) -> Reply {
        self.post(&format!("/api/change-requests/{request}/approve"), json!({}), by).await
    }

    async fn reject(&self, request: Uuid, note: &str, by: U) -> Reply {
        self.post(&format!("/api/change-requests/{request}/reject"), json!({ "note": note }), by).await
    }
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

/// Create, a duplicate pending refused (also two at once), withdraw, ask
/// again, approve: the حلقة moves, its students get `session_rescheduled`,
/// an audit row is written, the أميرة is told by e-mail and in-app, her
/// مشرفة's entry is closed; reject needs a note and leaves the حلقة alone;
/// a decided request is not withdrawn or decided again (two approvals at
/// once: one wins).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t_request_lifecycle() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, false).await;
    let (st1, st2) = (f.student().await, f.student().await);
    f.enrol(room, st1).await;
    f.enrol(room, st2).await;
    let sessions = f.sessions_of(room).await;
    let (s3, s3_at, s3_seq, _) = sessions[2].clone();
    let (d3, _, _) = local(s3_at);
    let (starts, _) = f.teaching_dates(c).await;
    let new_date = same_week_day(starts, d3, 2);

    // Create.
    let r = f.ask_time(s3, new_date, 18 * 60 + 30, f.t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let q1 = id_of(&r);
    assert_eq!(r.json["status"], json!("pending"));
    assert_eq!(r.json["scope"], json!("one"));
    assert_eq!(r.json["decider"], json!("supervisor"));
    assert_eq!(r.json["can_withdraw"], json!(true));
    assert_eq!(r.json["sequence_no"], json!(s3_seq));
    assert_eq!(r.json["proposed_at"].as_str().unwrap().parse::<DateTime<Utc>>().unwrap(), muscat(new_date, 18 * 60 + 30));
    assert_eq!(f.entry(f.s1, q1).await, (1, 0), "her مشرفة is told in-app");
    assert_eq!(f.entry(f.a, q1).await, (0, 0), "not the admins");

    // A second pending one for the same حلقة, and a cancel too.
    let r = f.ask_time(s3, new_date, 17 * 60, f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "request_pending"), "{}", r.text);
    assert_eq!(r.json["request_id"], json!(q1.to_string()));
    let r = f.ask_cancel(s3, f.t1).await;
    assert_eq!(code(&r), "request_pending");

    // Withdraw, then the same حلقة can be asked about again.
    let r = f.post(&format!("/api/change-requests/{q1}/withdraw"), json!({}), f.s1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "only she withdraws: {}", r.text);
    let r = f.post(&format!("/api/change-requests/{q1}/withdraw"), json!({}), f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["status"], json!("withdrawn"));
    assert_eq!(f.entry(f.s1, q1).await, (0, 1), "the مشرفة's entry is closed");
    let r = f.post(&format!("/api/change-requests/{q1}/withdraw"), json!({}), f.t1).await;
    assert_eq!(code(&r), "request_not_pending");

    // Two requests at once for one حلقة: one pending.
    let replies = all_at_once(2, |i| {
        let f = f.clone();
        async move { f.ask_time(s3, new_date, (18 * 60 + 30 + i as i64 * 15) as i16, f.t1).await }
    })
    .await;
    let created: Vec<&Reply> = replies.iter().filter(|r| r.status == StatusCode::CREATED).collect();
    assert_eq!(created.len(), 1, "{:?}", replies.iter().map(|r| &r.text).collect::<Vec<_>>());
    assert!(replies.iter().any(|r| code(r) == "request_pending"));
    let q2 = id_of(created[0]);
    let want_at: DateTime<Utc> = created[0].json["proposed_at"].as_str().unwrap().parse().unwrap();

    // Approve (her مشرفة and the admin at once: one wins).
    let replies = all_at_once(2, |i| {
        let f = f.clone();
        async move { f.approve(q2, if i == 0 { f.s1 } else { f.a }).await }
    })
    .await;
    assert_eq!(replies.iter().filter(|r| r.status == StatusCode::OK).count(), 1);
    assert_eq!(replies.iter().filter(|r| code(r) == "request_not_pending").count(), 1);
    let ok = replies.iter().find(|r| r.status == StatusCode::OK).unwrap();
    assert_eq!(ok.json["status"], json!("approved"));
    assert_eq!(ok.json["applied_count"], json!(1));
    let (at, status) = f.session(s3).await;
    assert_eq!((at, status.as_str()), (want_at, "scheduled"), "the حلقة moved");
    for s in [st1, st2] {
        assert_eq!(f.mails("session_rescheduled", s).await, 1, "each student is e-mailed once");
    }
    let rows = f.audit("change_request_approved").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["request_id"], json!(q2.to_string()));
    assert_eq!(rows[0]["applied_count"], json!(1));
    assert_eq!(f.mails("change_request_decided", f.t1).await, 1);
    assert_eq!(f.entries("change_request_decided", f.t1).await, (1, 0));
    assert_eq!(f.entry(f.s1, q2).await, (0, 1), "closed once decided");
    let r = f.post(&format!("/api/change-requests/{q2}/withdraw"), json!({}), f.t1).await;
    assert_eq!(code(&r), "request_not_pending");
    let r = f.reject(q2, "متأخر", f.a).await;
    assert_eq!(code(&r), "request_not_pending");

    // Reject: the note is required; the حلقة stays.
    let (s4, s4_at, _, _) = f.sessions_of(room).await[3].clone();
    let r = f.ask_time(s4, same_week_day(starts, local(s4_at).0, 1), 600, f.t1).await;
    let q3 = id_of(&r);
    let r = f.post(&format!("/api/change-requests/{q3}/reject"), json!({}), f.s1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "note_required"));
    let r = f.reject(q3, "يتعارض مع موعد الاختبار", f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["status"], json!("rejected"));
    assert_eq!(r.json["decision_note"], json!("يتعارض مع موعد الاختبار"));
    assert_eq!(f.session(s4).await.0, s4_at);
    assert_eq!(f.mails("change_request_decided", f.t1).await, 2);
    assert_eq!(f.audit("change_request_rejected").await.len(), 1);
    for s in [st1, st2] {
        assert_eq!(f.mails("session_rescheduled", s).await, 1, "a rejection e-mails no student");
    }

    // Her list shows every state; the مشرفة's pending list is empty now.
    let r = f.get("/api/me/change-requests", f.t1).await;
    let states: Vec<&str> = r.json.as_array().unwrap().iter().map(|q| q["status"].as_str().unwrap()).collect();
    assert_eq!(states, vec!["rejected", "approved", "withdrawn"], "{}", r.text);
    let r = f.get("/api/change-requests", f.s1).await;
    assert_eq!(r.json.as_array().unwrap().len(), 0);
    let r = f.get("/api/change-requests?status=decided", f.s1).await;
    assert_eq!(r.json.as_array().unwrap().len(), 2);
    // Reasons are required, students never ask.
    let r = f.post(&format!("/api/sessions/{s4}/change-requests"), json!({ "kind": "cancel", "reason": " " }), f.t1).await;
    assert_eq!(code(&r), "reason_required");
    let r = f.post(&format!("/api/sessions/{s4}/change-requests"), json!({ "kind": "move", "reason": "x" }), f.t1).await;
    assert_eq!(code(&r), "invalid_kind");
    let r = f.ask_cancel(s4, st1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = f.get("/api/me/change-requests", st1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

/// Who decides: her own مشرفة yes, another مشرفة no (404), the admin yes,
/// a teacher no, the one who asked never; an أميرة without a مشرفة goes to
/// the admins (in-app to each), and so does a مشرفة's own series.
#[tokio::test]
async fn t_who_decides() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let r1 = f.series(c, f.t1, 0, 18 * 60, false).await;
    let r3 = f.series(c, f.t3, 1, 18 * 60, false).await;
    let rs = f.series(c, f.s1, 2, 18 * 60, false).await;
    let s_t1 = f.sessions_of(r1).await[1].0;
    let s_t3 = f.sessions_of(r3).await[1].0;
    let s_s1 = f.sessions_of(rs).await[1].0;

    // Nobody else asks on her series.
    for w in [f.a, f.s1, f.s2, f.t2] {
        let r = f.ask_cancel(s_t1, w).await;
        assert!(matches!(r.status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND), "{w:?} {}", r.text);
    }
    let q1 = id_of(&f.ask_cancel(s_t1, f.t1).await);
    let q3 = id_of(&f.ask_cancel(s_t3, f.t3).await);
    let qs = id_of(&f.ask_cancel(s_s1, f.s1).await);

    // T3 has no مشرفة, S1 asks on her own: the admins are told.
    assert_eq!((f.entry(f.a, q3).await, f.entry(f.a, qs).await), ((1, 0), (1, 0)));
    assert_eq!(f.entry(f.a, q1).await, (0, 0));
    assert_eq!((f.entry(f.s1, q1).await, f.entry(f.s1, qs).await), ((1, 0), (0, 0)), "only T1's request");
    let r = f.get("/api/me/change-requests", f.t3).await;
    assert_eq!(r.json[0]["decider"], json!("admins"));

    // Lists: each decider sees hers.
    let ids = |r: &Reply| -> Vec<String> {
        r.json.as_array().unwrap().iter().map(|q| q["id"].as_str().unwrap().to_string()).collect()
    };
    let r = f.get("/api/change-requests", f.s1).await;
    assert_eq!(ids(&r), vec![q1.to_string()], "her أميرة's only, not her own");
    let r = f.get("/api/change-requests", f.s2).await;
    assert!(ids(&r).is_empty());
    let r = f.get("/api/change-requests", f.a).await;
    assert_eq!(ids(&r).len(), 3);
    assert!(r.json.as_array().unwrap().iter().all(|q| q["can_decide"] == json!(true)));
    let r = f.get("/api/change-requests", f.t1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    // Deciding.
    let r = f.approve(q1, f.s2).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "another مشرفة: {}", r.text);
    let r = f.approve(q1, f.t2).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = f.approve(q1, f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "own_request"));
    let r = f.approve(qs, f.s1).await;
    assert_eq!(code(&r), "own_request", "a مشرفة does not decide her own");
    let r = f.approve(q3, f.s1).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "T3 is not hers");
    // Fix pass 2 (finding 4): with `supervisor_manage` off she no longer
    // decides (the admins do); on again, she does.
    f.switch("supervisor_manage", false).await;
    let r = f.approve(q1, f.s1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "permission_disabled"), "{}", r.text);
    f.switch("supervisor_manage", true).await;
    let r = f.approve(q1, f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.approve(q3, f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.approve(qs, f.a).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!((f.entry(f.a, q3).await, f.entry(f.a, qs).await), ((0, 1), (0, 1)), "closed once decided");
}

/// The cancel kind: approved, the حلقة is cancelled through the existing
/// path's e-mail (`session_cancelled` to each student).
#[tokio::test]
async fn t_cancel_by_request() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let room = f.series(c, f.t1, 3, 17 * 60, true).await;
    let st = f.student().await;
    f.enrol(room, st).await;
    let s = f.sessions_of(room).await[0].0;
    let q = id_of(&f.ask_cancel(s, f.t1).await);
    let r = f.approve(q, f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.session(s).await.1, "cancelled");
    assert_eq!(f.mails("session_cancelled", st).await, 1);
    // A cancelled حلقة cannot be asked about.
    let r = f.ask_cancel(s, f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "session_cancelled"));
}

/// A حلقة that has started or passed is refused; so is an approval once it
/// started.
#[tokio::test]
async fn t_past_or_started_refused() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let room = f.series(c, f.t1, 4, 9 * 60, false).await;
    let ss = f.sessions_of(room).await;
    let (a, b, cc) = (ss[0].0, ss[1].0, ss[2].0);
    let q = id_of(&f.ask_cancel(cc, f.t1).await);
    // One in the past (still `scheduled`, nobody started it), one running,
    // and the one asked about starts meanwhile.
    sqlx::query("UPDATE sessions SET scheduled_at = NOW() - interval '2 hours' WHERE id = $1")
        .bind(a)
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET status = 'in_progress' WHERE id = ANY($1)")
        .bind(vec![b, cc])
        .execute(&f.pool)
        .await
        .unwrap();
    for s in [a, b] {
        let r = f.ask_cancel(s, f.t1).await;
        assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "session_started"), "{}", r.text);
    }
    let r = f.approve(q, f.s1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "session_started"), "{}", r.text);
    // Still pending: the decider rejects it instead.
    let r = f.reject(q, "بدأت الحلقة", f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

/// The new time must lie inside the مقرر's teaching period, outside its
/// breaks, in the future, and differ from the current one.
#[tokio::test]
async fn t_new_time_inside_the_teaching_period() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    // Teaching started a week ago (registration closed), so a past date can
    // lie inside the period.
    let now = Utc::now();
    let today = MUSCAT.from_utc_datetime(&now.naive_utc()).date_naive();
    let c = f.course(now - Duration::days(30), now - Duration::days(20), today - Duration::days(7)).await;
    let (starts, ends) = f.teaching_dates(c).await;
    sqlx::query("INSERT INTO course_breaks (course_id, starts_on, ends_on) VALUES ($1, $2, $2)")
        .bind(c)
        .bind(starts + Duration::days(20))
        .execute(&f.pool)
        .await
        .unwrap();
    let room = f.series(c, f.t1, 2, 19 * 60, false).await;
    let (s, at, _, _) = f.sessions_of(room).await[0].clone();
    let (d, m, _) = local(at);
    let cases = [
        (ends + Duration::days(1), 600, "proposed_outside_period"),
        (starts - Duration::days(1), 600, "proposed_outside_period"),
        (starts + Duration::days(20), 600, "proposed_in_break"),
        (today - Duration::days(1), 600, "proposed_in_past"),
        (d, m, "proposed_same_time"),
    ];
    for (date, minute, want) in cases {
        let r = f.ask_time(s, date, minute, f.t1).await;
        assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, want), "{date} {}", r.text);
    }
    let r = f.post(&format!("/api/sessions/{s}/change-requests"), json!({ "kind": "time", "reason": "x" }), f.t1).await;
    assert_eq!(code(&r), "proposed_time_required");
    // Fix pass 2 (finding 1): the last teaching day is outside its course
    // week; the last day of its own week is fine, read in Muscat.
    let r = f.ask_time(s, ends, 23 * 60, f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "proposed_outside_week"), "{}", r.text);
    let mut week_end = same_week_day(starts, d, 6 - (d - starts).num_days().rem_euclid(7));
    if week_end == starts + Duration::days(20) {
        week_end -= Duration::days(1); // the break day
    }
    let r = f.ask_time(s, week_end, 23 * 60, f.t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let at: DateTime<Utc> = r.json["proposed_at"].as_str().unwrap().parse().unwrap();
    assert_eq!(at, muscat(week_end, 23 * 60));
}

/// Series-wide: refused while `teacher_change_series_time` is off; on, the
/// approval moves only the future حلقات, each to the new weekday and time of
/// its own course week, wall-clock in Muscat; past حلقات and a cancelled one
/// stay; each student gets one e-mail; the series' slot follows.
#[tokio::test]
async fn t_series_wide_behind_the_switch() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let now = Utc::now();
    let today = MUSCAT.from_utc_datetime(&now.naive_utc()).date_naive();
    // Teaching started two weeks ago (a Muscat date), registration closed.
    let starts = today - Duration::days(14);
    let c = f.course(now - Duration::days(30), now - Duration::days(20), starts).await;
    let wd = starts.weekday().num_days_from_monday() as i16;
    let room = f.series(c, f.t1, wd, 7 * 60, false).await;
    let st = f.student().await;
    f.enrol(room, st).await;
    // Two past حلقات, as held.
    for (k, n) in [(14, 1), (7, 2)] {
        sqlx::query(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status, sequence_no, recurrence_group_id) \
             VALUES ($1, $2, 60, 'completed', $3, $1)",
        )
        .bind(room)
        .bind(muscat(today - Duration::days(k), 7 * 60))
        .bind(n)
        .execute(&f.pool)
        .await
        .unwrap();
    }
    let future: Vec<_> = f.sessions_of(room).await.into_iter().filter(|s| s.1 > Utc::now()).collect();
    assert!(future.len() >= 5);
    // One future حلقة was cancelled by an earlier request: it stays cancelled.
    let cancelled = future[1].0;
    sqlx::query("UPDATE sessions SET status = 'cancelled' WHERE id = $1").bind(cancelled).execute(&f.pool).await.unwrap();
    let before = f.sessions_of(room).await;

    let new_wd = (wd + 1) % 7;
    let body = json!({ "proposed_weekday": new_wd, "proposed_start_minute": 18 * 60 + 15, "reason": "تغيّر جدول المحاضرات" });
    let r = f.post(&format!("/api/series/{room}/change-requests"), body.clone(), f.t1).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "permission_disabled"), "{}", r.text);
    let r = f.post(&format!("/api/series/{room}/change-requests"), json!({ "kind": "cancel", "reason": "x" }), f.t1).await;
    assert_eq!(code(&r), "series_cancel_not_allowed");
    f.switch("teacher_change_series_time", true).await;
    let r = f.get("/api/auth/me", f.t1).await;
    assert!(r.json["permissions"].as_array().unwrap().contains(&json!("change_request_series")), "{}", r.text);
    let r = f.post(&format!("/api/series/{room}/change-requests"), body.clone(), f.t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let q = id_of(&r);
    assert_eq!(r.json["scope"], json!("series"));
    assert_eq!(r.json["original_weekday"], json!(wd));
    let r = f.post(&format!("/api/series/{room}/change-requests"), body, f.t1).await;
    assert_eq!(code(&r), "request_pending");

    let r = f.approve(q, f.s1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let after = f.sessions_of(room).await;
    let at_of = |id: Uuid| after.iter().find(|s| s.0 == id).unwrap().clone();
    let mut moved = 0;
    for (id, was, seq, status) in &before {
        let (_, now_at, now_seq, now_status) = at_of(*id);
        if *was <= Utc::now() || status != "scheduled" {
            assert_eq!((now_at, now_status.as_str()), (*was, status.as_str()), "past or cancelled stays");
            continue;
        }
        // The same course week, one day later, at 18:15 Muscat.
        let (date, _, _) = local(*was);
        let want = muscat(date + Duration::days(1), 18 * 60 + 15);
        let (_, minute, weekday) = local(now_at);
        assert_eq!(now_at, want, "seq {seq:?}");
        assert_eq!((weekday, minute), (new_wd, 18 * 60 + 15));
        assert_eq!(now_seq, *seq);
        moved += 1;
    }
    assert_eq!(r.json["applied_count"], json!(moved));
    let (w, m): (i16, i16) = sqlx::query_as("SELECT series_weekday, series_start_minute FROM rooms WHERE id = $1")
        .bind(room)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!((w, m), (new_wd, 18 * 60 + 15));
    assert_eq!(f.mails("session_rescheduled", st).await, 1, "one e-mail for the whole series");
    let audit = f.audit("change_request_approved").await;
    assert_eq!(audit[0]["to"], json!({ "weekday": new_wd, "start_minute": 18 * 60 + 15 }));
}

/// Clone: every أميرة gets her confirmed series as drafts (weekday, time,
/// duration, mode, place, institution; the new default capacity), and no
/// student, حلقة, title, request or attendance; an أميرة who no longer
/// teaches is skipped and listed; drafts of the source are not copied.
#[tokio::test]
async fn t_clone_gives_drafts_only() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let now = Utc::now();
    let src = f.open_course().await;
    let r1 = f.series(src, f.t1, 6, 20 * 60, false).await;
    sqlx::query("UPDATE rooms SET series_duration_minutes = 90, name = 'حلقة أنس' WHERE id = $1")
        .bind(r1)
        .execute(&f.pool)
        .await
        .unwrap();
    let r2 = f.series(src, f.t2, 1, 17 * 60, true).await;
    let leaver = user(&f.pool, "teacher").await;
    let r4 = f.series(src, leaver, 3, 16 * 60, false).await;
    sqlx::query("UPDATE users SET role = 'student' WHERE id = $1").bind(leaver.id).execute(&f.pool).await.unwrap();
    // A draft of the source is not copied.
    sqlx::query(
        "INSERT INTO rooms (id, name, teacher_id, max_students, is_active, is_public, enrollment_open, \
         requires_approval, timezone, course_id, delivery_mode, series_state, series_weekday, series_start_minute, \
         series_duration_minutes) VALUES (gen_random_uuid(), 'مسودة', $1, 15, true, false, true, false, \
         'Asia/Muscat', $2, 'online', 'draft', 2, 600, 60)",
    )
    .bind(f.t3.id)
    .bind(src)
    .execute(&f.pool)
    .await
    .unwrap();
    let st = f.student().await;
    f.enrol(r1, st).await;
    let s = f.sessions_of(r1).await[0].0;
    sqlx::query("UPDATE sessions SET title = 'سورة مريم ١-١٠' WHERE id = $1").bind(s).execute(&f.pool).await.unwrap();
    assert_eq!(f.ask_cancel(f.sessions_of(r1).await[1].0, f.t1).await.status, StatusCode::CREATED);

    let next = json!({
        "name_ar": "سورة الكهف", "academic_year": "2027/2028",
        "registration_opens_at": now + Duration::days(200), "registration_closes_at": now + Duration::days(210),
        "teaching_starts_on": now.date_naive() + Duration::days(220), "teaching_ends_on": now.date_naive() + Duration::days(300),
        "default_capacity": 12,
    });
    for w in [f.s1, f.t1] {
        let r = f.post(&format!("/api/admin/courses/{src}/clone"), next.clone(), w).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?}");
    }
    let r = f.post(&format!("/api/admin/courses/{src}/clone"), next.clone(), f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let new_id = id_of(&r);
    assert_eq!(r.json["state"], json!("draft"), "unpublished: invisible until the admin publishes");
    assert_eq!(r.json["cloned_from_id"], json!(src.to_string()));
    assert_eq!(r.json["drafts"], json!(2));
    let skipped = r.json["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0]["room_id"], json!(r4.to_string()));
    assert_eq!(skipped[0]["reason"], json!("teacher_not_teaching"));
    assert!(r.json["needs_place"].as_array().unwrap().is_empty());
    assert_eq!(r.json["totals"]["series_draft"], json!(2));
    assert_eq!(f.audit("course_cloned").await.len(), 1);

    #[allow(clippy::type_complexity)]
    let drafts: Vec<(Uuid, String, Uuid, String, i16, i16, i32, String, Option<Uuid>, Option<String>, i32, Option<Uuid>)> =
        sqlx::query_as(
            "SELECT id, name, teacher_id, series_state, series_weekday, series_start_minute, series_duration_minutes, \
             delivery_mode, place_id, institution_code, max_students, cloned_from_id FROM rooms \
             WHERE course_id = $1 ORDER BY series_weekday",
        )
        .bind(new_id)
        .fetch_all(&f.pool)
        .await
        .unwrap();
    assert_eq!(drafts.len(), 2);
    let (d2, d1) = (&drafts[0], &drafts[1]);
    assert_eq!((d1.2, d1.3.as_str(), d1.4, d1.5, d1.6), (f.t1.id, "draft", 6, 20 * 60, 90));
    assert_eq!(d1.1, "حلقة أنس", "a name she gave is kept");
    assert_eq!((d1.10, d1.11), (12, Some(r1)));
    assert_eq!((d2.2, d2.7.as_str(), d2.8), (f.t2.id, "in_person", Some(f.place_x)));
    assert_eq!(d2.1, "سورة الكهف · الثلاثاء 17:00", "the default name follows the new course");
    assert!(d2.9.is_some());
    let ids: Vec<Uuid> = drafts.iter().map(|d| d.0).collect();
    let (enrolments, sessions, requests): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM enrollments WHERE room_id = ANY($1)), \
         (SELECT COUNT(*) FROM sessions WHERE room_id = ANY($1)), \
         (SELECT COUNT(*) FROM session_change_requests WHERE room_id = ANY($1))",
    )
    .bind(&ids)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!((enrolments, sessions, requests), (0, 0, 0), "no student, حلقة, title or request");
    // The source is untouched.
    assert!(!f.sessions_of(r2).await.is_empty());
    // Overlapping dates are refused like a create.
    let r = f.post(&format!("/api/admin/courses/{src}/clone"), next, f.a).await;
    assert_eq!(code(&r), "course_overlap");
    // A place disabled since is copied and listed; confirming then asks for
    // another place.
    sqlx::query("DELETE FROM rooms WHERE course_id = $1").bind(new_id).execute(&f.pool).await.unwrap();
    sqlx::query("DELETE FROM courses WHERE id = $1").bind(new_id).execute(&f.pool).await.unwrap();
    sqlx::query("UPDATE places SET enabled = false WHERE id = $1").bind(f.place_x).execute(&f.pool).await.unwrap();
    let again = json!({
        "name_ar": "سورة يس", "academic_year": "2028/2029",
        "registration_opens_at": now + Duration::days(400), "registration_closes_at": now + Duration::days(410),
        "teaching_starts_on": now.date_naive() + Duration::days(420), "teaching_ends_on": now.date_naive() + Duration::days(480),
    });
    let r = f.post(&format!("/api/admin/courses/{src}/clone"), again, f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let np = r.json["needs_place"].as_array().unwrap();
    assert_eq!(np.len(), 1);
    assert_eq!(np[0]["teacher_id"], json!(f.t2.id.to_string()));
    let new_id = id_of(&r);
    let r = f.post(&format!("/api/admin/courses/{new_id}/publish"), json!({}), f.a).await;
    assert_eq!(r.status, StatusCode::OK);
    let draft: Uuid = sqlx::query_scalar("SELECT id FROM rooms WHERE course_id = $1 AND teacher_id = $2")
        .bind(new_id)
        .bind(f.t2.id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f.post(&format!("/api/series/{draft}/confirm"), json!({}), f.t2).await;
    assert_eq!(code(&r), "place_not_allowed", "{}", r.text);
    sqlx::query("UPDATE places SET enabled = true WHERE id = $1").bind(f.place_x).execute(&f.pool).await.unwrap();
}

/// A draft is invisible to students: not in «اختاري حلقتك», no subscribe,
/// no join, no room page.
#[tokio::test]
async fn t_draft_invisible_to_students() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let confirmed = f.series(c, f.t1, 6, 20 * 60, false).await;
    sqlx::query(
        "INSERT INTO rooms (id, name, teacher_id, max_students, is_active, is_public, enrollment_open, \
         requires_approval, timezone, course_id, delivery_mode, series_state, series_weekday, series_start_minute, \
         series_duration_minutes) VALUES (gen_random_uuid(), 'مسودة', $1, 15, true, false, true, false, \
         'Asia/Muscat', $2, 'online', 'draft', 1, 600, 60)",
    )
    .bind(f.t2.id)
    .bind(c)
    .execute(&f.pool)
    .await
    .unwrap();
    let draft: Uuid = sqlx::query_scalar("SELECT id FROM rooms WHERE name = 'مسودة' AND course_id = $1")
        .bind(c)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let st = f.student().await;
    let r = f.get("/api/courses/current/series-choice", st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let listed: Vec<&str> = r.json["series"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(listed, vec![confirmed.to_string().as_str()]);
    let r = f.post(&format!("/api/series/{draft}/subscribe"), json!({}), st).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    let r = f.post(&format!("/api/rooms/{draft}/join"), json!({}), st).await;
    assert_ne!(r.status.as_u16() / 100, 2, "{}", r.text);
    let r = f.get(&format!("/api/rooms/{draft}"), st).await;
    assert_ne!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.get(&format!("/api/series/{draft}/sessions"), st).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

/// A cloned draft: the أميرة confirms it herself before registration opens;
/// from then on only her مشرفة or the admin (another مشرفة: 404).
#[tokio::test]
async fn t_confirm_after_registration_opens_only_by_staff() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let now = Utc::now();
    let today = now.date_naive();
    let src = f.open_course().await;
    for t in [f.t1, f.t2, f.t3] {
        f.series(src, t, 6, 20 * 60, false).await;
    }
    // Last year's: finished long ago, so its period does not meet the clone's.
    sqlx::query(
        "UPDATE courses SET registration_opens_at = $2, registration_closes_at = $3, teaching_starts_on = $4, \
         teaching_ends_on = $5 WHERE id = $1",
    )
    .bind(src)
    .bind(now - Duration::days(200))
    .bind(now - Duration::days(190))
    .bind(today - Duration::days(180))
    .bind(today - Duration::days(125))
    .execute(&f.pool)
    .await
    .unwrap();
    let next = json!({
        "name_ar": "سورة الكهف", "academic_year": "2027/2028",
        "registration_opens_at": now + Duration::days(3), "registration_closes_at": now + Duration::days(9),
        "teaching_starts_on": today + Duration::days(12), "teaching_ends_on": today + Duration::days(60),
    });
    let r = f.post(&format!("/api/admin/courses/{src}/clone"), next, f.a).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let c = id_of(&r);
    assert_eq!(f.post(&format!("/api/admin/courses/{c}/publish"), json!({}), f.a).await.status, StatusCode::OK);
    let draft_of = |t: U| {
        let pool = f.pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM rooms WHERE course_id = $1 AND teacher_id = $2")
                .bind(c)
                .bind(t.id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    let (d1, d2, d3) = (draft_of(f.t1).await, draft_of(f.t2).await, draft_of(f.t3).await);
    // Before registration opens she confirms her own; حلقات appear then.
    assert!(f.sessions_of(d1).await.is_empty());
    let r = f.post(&format!("/api/series/{d1}/confirm"), json!({}), f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(!f.sessions_of(d1).await.is_empty());
    // Registration opens (app clock).
    sqlx::query("UPDATE courses SET registration_opens_at = $2 WHERE id = $1")
        .bind(c)
        .bind(Utc::now() - Duration::seconds(5))
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.post(&format!("/api/series/{d2}/confirm"), json!({}), f.t2).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "series_add_closed"), "{}", r.text);
    let r = f.post(&format!("/api/series/{d2}/confirm"), json!({}), f.s1).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "another مشرفة: {}", r.text);
    let r = f.post(&format!("/api/series/{d2}/confirm"), json!({}), f.s2).await;
    assert_eq!(r.status, StatusCode::OK, "her مشرفة: {}", r.text);
    let r = f.post(&format!("/api/series/{d3}/confirm"), json!({}), f.t3).await;
    assert_eq!(code(&r), "series_add_closed");
    let r = f.post(&format!("/api/series/{d3}/confirm"), json!({}), f.a).await;
    assert_eq!(r.status, StatusCode::OK, "the admin (T3 has no مشرفة): {}", r.text);
    assert_eq!(r.json["series_state"], json!("confirmed"));
}

/// Archive: only a finished (or never published) مقرر; then every write
/// path refuses (series, حلقات, titles, places, enrolments, attendance,
/// requests, invitations, dates), the admin's unarchive excepted.
#[tokio::test]
async fn t_archived_read_only_on_every_write_path() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let room = f.series(c, f.t1, 6, 20 * 60, true).await;
    let other = f.series(c, f.t1, 2, 20 * 60, false).await;
    let st = f.student().await;
    f.enrol(room, st).await;
    let pending_st = f.student().await;
    let sessions = f.sessions_of(room).await;
    let s0 = sessions[0].0;
    let q = id_of(&f.ask_cancel(sessions[2].0, f.t1).await);
    let r = f.post(&format!("/api/admin/courses/{c}/archive"), json!({}), f.a).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "course_not_finished"), "{}", r.text);

    // Finish it (teaching moved into the past), then archive.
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
    sqlx::query("UPDATE sessions SET scheduled_at = scheduled_at - interval '75 days' WHERE room_id = ANY($1)")
        .bind(vec![room, other])
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'pending')")
        .bind(other)
        .bind(pending_st.id)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.post(&format!("/api/admin/courses/{c}/archive"), json!({}), f.s1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = f.post(&format!("/api/admin/courses/{c}/archive"), json!({}), f.a).await;
    assert_eq!(r.json["state"], json!("archived"), "{}", r.text);
    assert_eq!(f.audit("course_archived").await.len(), 1);

    let enrol_id: Uuid = sqlx::query_scalar("SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2")
        .bind(room)
        .bind(st.id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let pending_id: Uuid = sqlx::query_scalar("SELECT id FROM enrollments WHERE room_id = $1 AND student_id = $2")
        .bind(other)
        .bind(pending_st.id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let newcomer = f.student().await;
    let refused = ["course_read_only", "attendance_read_only", "registration_closed"];
    let check = |r: Reply, what: &str| {
        assert!(r.status.is_client_error(), "{what}: {} {}", r.status, r.text);
        assert!(refused.contains(&code(&r)), "{what}: {} {}", r.status, r.text);
    };
    let series_body = json!({ "teacher_id": f.t1.id, "weekday": 1, "start_minute": 600, "delivery_mode": "online" });
    for w in [f.a, f.s1, f.t1] {
        check(f.post(&format!("/api/courses/{c}/series"), series_body.clone(), w).await, "add series");
        check(f.put(&format!("/api/series/{room}"), json!({ "name": "اسم آخر" }), w).await, "rename series");
        check(f.put(&format!("/api/series/{room}"), json!({ "weekday": 2 }), w).await, "re-time series");
        check(f.delete(&format!("/api/series/{other}"), w).await, "delete series");
        check(f.put(&format!("/api/series/{room}/place"), json!({ "place_id": f.place_x }), w).await, "place");
        check(f.put(&format!("/api/sessions/{s0}/title"), json!({ "title": "x" }), w).await, "title");
        check(f.put(&format!("/api/series/{room}/titles"), json!({ "titles": [{ "session_id": s0, "title": "x" }] }), w).await, "titles");
        check(f.put(&format!("/api/sessions/{s0}"), json!({ "title": "x" }), w).await, "session edit");
        check(
            f.put(&format!("/api/sessions/{s0}/attendance-sheet"), json!({ "rows": [{ "student_id": st.id, "status": "present" }] }), w).await,
            "attendance",
        );
        check(f.post(&format!("/api/sessions/{s0}/attendance-sheet/not-held"), json!({ "reason": "مطر" }), w).await, "not held");
        check(f.put(&format!("/api/rooms/{other}/enrollments/{pending_id}/reject"), json!({}), w).await, "reject");
        check(f.put(&format!("/api/rooms/{other}/enrollments/{pending_id}/approve"), json!({}), w).await, "approve");
        check(f.delete(&format!("/api/rooms/{room}/enrollments/{enrol_id}"), w).await, "remove a student");
    }
    for w in [f.a, f.s1] {
        check(f.post(&format!("/api/rooms/{room}/enrollments/{enrol_id}/move"), json!({ "to_room_id": other }), w).await, "move");
        check(f.put(&format!("/api/series/{room}/capacity"), json!({ "max_students": 20 }), w).await, "capacity");
        check(f.approve(q, w).await, "approve request");
    }
    check(f.post(&format!("/api/rooms/{room}/enrollments"), json!({ "student_id": newcomer.id }), f.a).await, "staff add");
    check(f.ask_cancel(sessions[3].0, f.t1).await, "ask");
    check(f.post(&format!("/api/series/{room}/subscribe"), json!({}), newcomer).await, "subscribe");
    check(f.put(&format!("/api/admin/courses/{c}"), json!({ "name_ar": "سورة الكهف" }), f.a).await, "course edit");
    check(f.post(&format!("/api/admin/courses/{c}/invitations"), json!({}), f.a).await, "invitations");
    check(
        f.post(
            &format!("/api/admin/courses/{c}/schedule-change/apply"),
            json!({ "teaching_starts_on": today - Duration::days(60), "teaching_ends_on": today + Duration::days(30) }),
            f.a,
        )
        .await,
        "dates",
    );
    // Nothing changed.
    let (seats, status): (i64, String) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM enrollments WHERE room_id = $1 AND status = 'approved'), \
         (SELECT status FROM session_change_requests WHERE id = $2)",
    )
    .bind(room)
    .bind(q)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!((seats, status.as_str()), (1, "pending"));
    // Fix pass 2 (finding 7): withdrawing (or rejecting) changes nothing in
    // the timetable, so it stays possible on a read-only مقرر.
    let r = f.post(&format!("/api/change-requests/{q}/withdraw"), json!({}), f.t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // The admin's exception: unarchive (a finished course stays read-only).
    let r = f.post(&format!("/api/admin/courses/{c}/unarchive"), json!({}), f.a).await;
    assert_eq!(r.json["state"], json!("finished"), "{}", r.text);
    assert_eq!(f.audit("course_unarchived").await.len(), 1);
    // A never published course may be archived (it held nothing).
    let draft_course: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on) VALUES ('مسودة', '2030', NOW() + interval '500 days', \
         NOW() + interval '510 days', CURRENT_DATE + 520, CURRENT_DATE + 560) RETURNING id",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let r = f.post(&format!("/api/admin/courses/{draft_course}/archive"), json!({}), f.a).await;
    assert_eq!(r.json["state"], json!("archived"), "{}", r.text);
}

/// Phase C's backstop: a free halaqah moved into a مقرر where one of its
/// students already holds a seat is refused by the index (23505), which the
/// API answers `already_in_series` (409), never a 500; nothing changes.
#[tokio::test]
async fn t_room_moved_into_a_course_with_a_seat_there() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.open_course().await;
    let series = f.series(c, f.t1, 6, 20 * 60, false).await;
    let st = f.student().await;
    let r = f.post(&format!("/api/series/{series}/subscribe"), json!({}), st).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let free: Uuid = sqlx::query_scalar(
        "INSERT INTO rooms (id, name, teacher_id, max_students, is_public, enrollment_open) \
         VALUES (gen_random_uuid(), 'حلقة حرة', $1, 20, true, true) RETURNING id",
    )
    .bind(f.t2.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    f.enrol(free, st).await;
    let err = sqlx::query(
        "UPDATE rooms SET course_id = $2, series_state = 'confirmed', series_weekday = 1, series_start_minute = 600, \
         series_duration_minutes = 60 WHERE id = $1",
    )
    .bind(free)
    .bind(c)
    .execute(&f.pool)
    .await
    .unwrap_err();
    match &err {
        sqlx::Error::Database(db) => {
            assert_eq!(db.code().as_deref(), Some("23505"));
            assert_eq!(db.constraint(), Some("enrollments_one_series_per_course"));
        }
        other => panic!("unexpected {other:?}"),
    }
    use maqraa::courses::registration::{map_unique, Asker, SeatError};
    match map_unique(err, Asker::Staff) {
        SeatError::Refused(r) => {
            assert_eq!((r.status, r.code), (StatusCode::CONFLICT, "already_in_series"));
        }
        SeatError::Db(e) => panic!("a 500: {e}"),
    }
    let course_of: Option<Uuid> = sqlx::query_scalar("SELECT course_id FROM rooms WHERE id = $1")
        .bind(free)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(course_of, None, "the room did not move");
    // Once she is out of it, the room moves; adding her to it now is
    // refused by the seat rules, again `already_in_series`.
    sqlx::query("DELETE FROM enrollments WHERE room_id = $1 AND student_id = $2")
        .bind(free)
        .bind(st.id)
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE rooms SET course_id = $2, series_state = 'confirmed', series_weekday = 1, series_start_minute = 600, \
         series_duration_minutes = 60 WHERE id = $1",
    )
    .bind(free)
    .bind(c)
    .execute(&f.pool)
    .await
    .unwrap();
    let r = f.post(&format!("/api/rooms/{free}/enrollments"), json!({ "student_id": st.id }), f.a).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "already_in_series"), "{}", r.text);
}

/// Per-year figures on the course screen: series, أميرات, students, seats,
/// attendance rate over confirmed حلقات (late counts, excused does not),
/// open attendance, requests.
#[tokio::test]
async fn t_course_figures() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let now = Utc::now();
    let today = now.date_naive();
    let c = f.course(now - Duration::days(30), now - Duration::days(20), today - Duration::days(14)).await;
    let r1 = f.series(c, f.t1, 6, 20 * 60, false).await;
    let r2 = f.series(c, f.t2, 1, 20 * 60, false).await;
    let sts = [f.student().await, f.student().await, f.student().await, f.student().await];
    for s in &sts[..3] {
        f.enrol(r1, *s).await;
    }
    f.enrol(r2, sts[3]).await;
    // Two past حلقات of r1: one confirmed (present, late, excused), one open.
    let mut past = Vec::new();
    for k in [7, 3] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status, sequence_no) \
             VALUES ($1, NOW() - make_interval(days => $2), 60, 'scheduled', 1) RETURNING id",
        )
        .bind(r1)
        .bind(k)
        .fetch_one(&f.pool)
        .await
        .unwrap();
        past.push(id);
    }
    // The first with statuses; the second with live joins, undecided.
    for (s, status) in sts[..3].iter().zip(["present", "late", "excused"]) {
        sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended, status) VALUES ($1, $2, false, $3)")
            .bind(past[0])
            .bind(s.id)
            .bind(status)
            .execute(&f.pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO session_attendance (session_id, student_id, attended, joined_at) VALUES ($1, $2, true, NOW() - interval '3 days')",
        )
        .bind(past[1])
        .bind(s.id)
        .execute(&f.pool)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE sessions SET attendance_confirmed_at = NOW() WHERE id = $1")
        .bind(past[0])
        .execute(&f.pool)
        .await
        .unwrap();
    let future = f.sessions_of(r2).await.into_iter().find(|s| s.1 > Utc::now()).unwrap().0;
    f.ask_cancel(future, f.t2).await;
    let r = f.get(&format!("/api/admin/courses/{c}"), f.a).await;
    let t = &r.json["totals"];
    assert_eq!(t["series_confirmed"], json!(2), "{}", r.text);
    assert_eq!(t["teachers_confirmed"], json!(2));
    assert_eq!(t["enrolled_total"], json!(4));
    assert_eq!(t["seats_total"], json!(30));
    assert_eq!(t["sessions_confirmed"], json!(1));
    assert_eq!((t["attendance_attended"].clone(), t["attendance_counted"].clone()), (json!(2), json!(2)));
    assert_eq!(t["attendance_percent"], json!(100));
    assert_eq!(t["attendance_open"], json!(1));
    assert_eq!((t["requests_pending"].clone(), t["requests_total"].clone()), (json!(1), json!(1)));
    // The list carries the same figures.
    let r = f.get("/api/admin/courses", f.a).await;
    assert_eq!(r.json[0]["totals"]["attendance_open"], json!(1));
}

/// Migrations 080 and 081 run twice without error (IF NOT EXISTS).
#[tokio::test]
async fn t_migrations_080_081_run_twice() {
    let Some(f) = Fx::new().await else { return };
    // AF-046 phase B2: the suite's lock, so re-running 080 (which locks
    // `sessions`) never meets another test's `clean()` deleting rooms (which
    // cascades into `session_change_requests`): a deadlock between the two
    // tests, not a fault of the code under test.
    let _g = lock().lock().await;
    for sql in [
        include_str!("../migrations/080_session_change_requests.sql"),
        include_str!("../migrations/081_course_clone.sql"),
    ] {
        sqlx::raw_sql(sql).execute(&f.pool).await.unwrap();
        sqlx::raw_sql(sql).execute(&f.pool).await.unwrap();
    }
}
