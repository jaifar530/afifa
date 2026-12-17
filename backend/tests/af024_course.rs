// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase B: المقرر and series (study phase 1, R1, R2, R4-R6, R9, R18,
//! R19, D2-D7, D11, D13, D20-D26; notes B9, B10).
//!
//! Fixture: admin A; supervisors S1 (over T1) and S2 (over T2); teachers T1
//! and T2 at institution X, T3 at Y with no supervisor; student St.
//! Places PX1, PX2 (X, enabled), PXOFF (X, disabled), PY1 (Y).
//!
//! Courses are global (two that overlap are refused), so every test here
//! holds one lock and starts by deleting every course and course series.
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    A,
    S1,
    S2,
    T1,
    T2,
    T3,
    St,
}
use Who::*;

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    a: Uuid,
    s1: Uuid,
    s2: Uuid,
    t1: Uuid,
    t2: Uuid,
    t3: Uuid,
    st: Uuid,
    inst_x: String,
    inst_y: String,
    px1: Uuid,
    px2: Uuid,
    pxoff: Uuid,
    py1: Uuid,
}

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM courses").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM app_settings WHERE starts_with(key, 'role.')").execute(pool).await.unwrap();
}

async fn institution(pool: &PgPool) -> String {
    let code = format!("af24_{}", &Uuid::new_v4().simple().to_string()[..8]);
    sqlx::query("INSERT INTO institutions (code, name_ar, kind) VALUES ($1, $2, 'university')")
        .bind(&code)
        .bind(format!("جامعة {code}"))
        .execute(pool)
        .await
        .unwrap();
    code
}

async fn place(pool: &PgPool, inst: &str, name: &str, enabled: bool) -> Uuid {
    sqlx::query_scalar("INSERT INTO places (institution_code, name_ar, enabled) VALUES ($1, $2, $3) RETURNING id")
        .bind(inst)
        .bind(name)
        .bind(enabled)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn set_institution(pool: &PgPool, user: Uuid, code: &str) {
    sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
        .bind(user)
        .bind(code)
        .execute(pool)
        .await
        .unwrap();
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let mut cfg = default_config();
        cfg.notifications_enabled = true;
        let app = app(state(pool.clone(), cfg.clone()));
        let (a, _) = insert_password_user(&pool, "admin", PW).await;
        let (s1, _) = insert_password_user(&pool, "supervisor", PW).await;
        let (s2, _) = insert_password_user(&pool, "supervisor", PW).await;
        let (t1, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t2, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t3, _) = insert_password_user(&pool, "teacher", PW).await;
        let (st, _) = insert_password_user(&pool, "student", PW).await;
        for (t, s) in [(t1, s1), (t2, s2)] {
            sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
                .bind(t)
                .bind(s)
                .execute(&pool)
                .await
                .unwrap();
        }
        let inst_x = institution(&pool).await;
        let inst_y = institution(&pool).await;
        set_institution(&pool, t1, &inst_x).await;
        set_institution(&pool, t2, &inst_x).await;
        set_institution(&pool, t3, &inst_y).await;
        let px1 = place(&pool, &inst_x, "القاعة ١", true).await;
        let px2 = place(&pool, &inst_x, "القاعة ٢", true).await;
        let pxoff = place(&pool, &inst_x, "القاعة المغلقة", false).await;
        let py1 = place(&pool, &inst_y, "مصلى الطالبات", true).await;
        Some(Fx { pool, cfg, app, a, s1, s2, t1, t2, t3, st, inst_x, inst_y, px1, px2, pxoff, py1 })
    }

    fn id(&self, w: Who) -> Uuid {
        match w {
            A => self.a,
            S1 => self.s1,
            S2 => self.s2,
            T1 => self.t1,
            T2 => self.t2,
            T3 => self.t3,
            St => self.st,
        }
    }

    fn token(&self, w: Who) -> String {
        let role = match w {
            A => "admin",
            S1 | S2 => "supervisor",
            T1 | T2 | T3 => "teacher",
            St => "student",
        };
        maqraa::auth::jwt::create_token(self.id(w), role, &self.cfg.jwt_secret).unwrap()
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, w: Who) -> Reply {
        let bearer = format!("Bearer {}", self.token(w));
        call(&self.app, method, uri, body, &[("authorization", &bearer), ("x-real-ip", "10.24.0.1")]).await
    }

    async fn get(&self, uri: &str, w: Who) -> Reply {
        self.req(Method::GET, uri, None, w).await
    }

    async fn post(&self, uri: &str, body: Value, w: Who) -> Reply {
        self.req(Method::POST, uri, Some(body), w).await
    }

    async fn put(&self, uri: &str, body: Value, w: Who) -> Reply {
        self.req(Method::PUT, uri, Some(body), w).await
    }

    async fn delete(&self, uri: &str, w: Who) -> Reply {
        self.req(Method::DELETE, uri, None, w).await
    }

    async fn switch(&self, key: &str, on: bool) {
        let r = self.put("/api/admin/role-settings", json!({ "key": key, "enabled": on }), A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }

    /// A published course, written directly.
    async fn course(
        &self,
        opens: DateTime<Utc>,
        closes: DateTime<Utc>,
        starts: NaiveDate,
        ends: NaiveDate,
        tz: &str,
    ) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at) \
             VALUES ('سورة مريم', '2026/2027', $1, $2, $3, $4, $5, NOW()) RETURNING id",
        )
        .bind(tz)
        .bind(opens)
        .bind(closes)
        .bind(starts)
        .bind(ends)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Registration in 10 days, teaching from day 25 for 8 weeks.
    async fn preparing_course(&self) -> Uuid {
        let now = Utc::now();
        let today = now.date_naive();
        self.course(
            now + Duration::days(10),
            now + Duration::days(20),
            today + Duration::days(25),
            today + Duration::days(25 + 55),
            "Asia/Muscat",
        )
        .await
    }

    /// Opens registration at the app's own clock. The handlers judge the
    /// window with `Utc::now()`; the database's `NOW()` can run ahead of it
    /// (a Docker VM clock drifting from the host), which left the course
    /// "preparing" for a moment after it was meant to open.
    async fn open_registration_now(&self, course: Uuid) {
        sqlx::query("UPDATE courses SET registration_opens_at = $2 WHERE id = $1")
            .bind(course)
            .bind(Utc::now())
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn add_series(&self, course: Uuid, w: Who, body: Value) -> Reply {
        self.post(&format!("/api/courses/{course}/series"), body, w).await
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

    async fn enrol(&self, room: Uuid, student: Uuid) {
        sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
            .bind(room)
            .bind(student)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn mails(&self, template: &str, user: Uuid) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE template_key = $1 AND recipient_user_id = $2")
            .bind(template)
            .bind(user)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

fn id_of(r: &Reply) -> Uuid {
    r.json["id"].as_str().unwrap_or_else(|| panic!("no id: {}", r.text)).parse().unwrap()
}

fn code(r: &Reply) -> &str {
    r.json["code"].as_str().unwrap_or("")
}

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn online(weekday: i16, start: i16) -> Value {
    json!({ "weekday": weekday, "start_minute": start, "delivery_mode": "online" })
}

/// Course create: validation codes, overlap refused (also two at once), the
/// roles that may not.
#[tokio::test]
async fn t_course_create_validate_overlap() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    // AF-049 (D17): one مقرر a year while `courses.parallel` is off, so each
    // registration opening gets a year of its own (`course_overlap` is
    // checked first, so the overlap cases answer as before).
    let body = |opens: &str, closes: &str, starts: &str, ends: &str| {
        json!({
            "name_ar": "سورة مريم", "academic_year": format!("2029/2030 {}", &opens[..10]),
            "registration_opens_at": opens, "registration_closes_at": closes,
            "teaching_starts_on": starts, "teaching_ends_on": ends,
            "breaks": [{ "starts_on": "2030-03-01", "ends_on": "2030-03-07", "label": "إجازة" }]
        })
    };
    let ok = body("2029-12-01T04:00:00Z", "2029-12-20T04:00:00Z", "2030-01-06", "2030-05-26");
    for w in [S1, T1, St] {
        let r = f.post("/api/admin/courses", ok.clone(), w).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?} {}", r.text);
    }
    let r = f.post("/api/admin/courses", ok.clone(), A).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["state"], json!("draft"));
    assert_eq!(r.json["default_capacity"], json!(15));
    assert_eq!(r.json["default_duration_minutes"], json!(60));
    assert_eq!(r.json["late_after_minutes"], json!(10));
    assert_eq!(r.json["attendance_certificate_percent"], json!(75));
    assert_eq!(r.json["timezone"], json!("Asia/Muscat"));
    assert_eq!(r.json["breaks"].as_array().unwrap().len(), 1);
    assert_eq!(r.json["last_day_to_add"], json!("2029-11-30"));
    let first = id_of(&r);

    let bad = [
        (body("2029-12-20T04:00:00Z", "2029-12-01T04:00:00Z", "2031-01-06", "2031-05-26"), "registration_order"),
        (body("2030-12-01T04:00:00Z", "2030-12-20T04:00:00Z", "2031-05-26", "2031-01-06"), "teaching_order"),
        (body("2031-06-01T04:00:00Z", "2031-06-20T04:00:00Z", "2031-01-06", "2031-05-26"), "registration_after_teaching"),
    ];
    for (b, want) in bad {
        let r = f.post("/api/admin/courses", b, A).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
        assert_eq!(code(&r), want);
    }
    // Overlap: registration of the second inside the first's teaching.
    let r = f
        .post("/api/admin/courses", body("2030-05-01T04:00:00Z", "2030-06-01T04:00:00Z", "2030-06-05", "2030-09-01"), A)
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "course_overlap");
    // The day after the first ends: fine.
    let next = body("2030-05-27T04:00:00Z", "2030-06-10T04:00:00Z", "2030-06-15", "2030-09-01");
    let r = f.post("/api/admin/courses", next.clone(), A).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    // An archived course no longer blocks; unarchiving it back is refused
    // while it would overlap.
    let second = id_of(&r);
    let r = f.post(&format!("/api/admin/courses/{second}/archive"), json!({}), A).await;
    assert_eq!(r.json["state"], json!("archived"));
    let r = f.post("/api/admin/courses", next.clone(), A).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let r = f.post(&format!("/api/admin/courses/{second}/unarchive"), json!({}), A).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "course_overlap");

    // Two overlapping creates at once: exactly one wins.
    let later = body("2032-01-01T04:00:00Z", "2032-01-10T04:00:00Z", "2032-01-20", "2032-05-01");
    let (r1, r2) = tokio::join!(f.post("/api/admin/courses", later.clone(), A), f.post("/api/admin/courses", later, A));
    let mut statuses = [r1.status, r2.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT], "{} / {}", r1.text, r2.text);

    // Teaching dates go through the schedule change, not PUT.
    let r = f.put(&format!("/api/admin/courses/{first}"), json!({ "teaching_ends_on": "2030-05-01" }), A).await;
    assert_eq!(code(&r), "use_schedule_change");
    let r = f.put(&format!("/api/admin/courses/{first}"), json!({ "name_en": "Maryam", "default_capacity": 20 }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["name_en"], json!("Maryam"));
    assert_eq!(r.json["default_capacity"], json!(20));
    // A draft is invisible to the أميرات: no current course yet.
    let r = f.get("/api/courses/current", T1).await;
    assert_eq!(r.json["course"], Value::Null, "{}", r.text);
    let r = f.post(&format!("/api/admin/courses/{first}/publish"), json!({}), A).await;
    assert_eq!(r.json["state"], json!("preparing"), "{}", r.text);
    let r = f.get("/api/courses/current", T1).await;
    assert_eq!(r.json["course"]["id"], json!(first.to_string()), "{}", r.text);
    assert_eq!(r.json["teacher_add_closed"], json!(false));
    // A published course cannot be deleted.
    let r = f.delete(&format!("/api/admin/courses/{first}"), A).await;
    assert_eq!(code(&r), "course_published");
}

/// Exact UTC instants over HTTP: a Sunday 20:00 series in Muscat, the same
/// in Riyadh (one hour later in UTC), and a break over the first week.
#[tokio::test]
async fn t_generation_instants_and_zones() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    // 2030-01-06 is a Sunday.
    let c = f
        .course(utc("2029-12-01T04:00:00Z"), utc("2029-12-20T04:00:00Z"), d(2030, 1, 6), d(2030, 2, 3), "Asia/Muscat")
        .await;
    let r = f.add_series(c, A, json!({ "teacher_id": f.t1, "weekday": 6, "start_minute": 1200, "delivery_mode": "online" })).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["series_state"], json!("confirmed"));
    assert_eq!(r.json["sessions"]["added"], json!(5));
    assert_eq!(r.json["max_students"], json!(15));
    assert_eq!(r.json["timezone"], json!("Asia/Muscat"));
    let room = id_of(&r);
    let rows = f.sessions_of(room).await;
    let at: Vec<_> = rows.iter().map(|r| r.1).collect();
    assert_eq!(
        at,
        vec![
            utc("2030-01-06T16:00:00Z"),
            utc("2030-01-13T16:00:00Z"),
            utc("2030-01-20T16:00:00Z"),
            utc("2030-01-27T16:00:00Z"),
            utc("2030-02-03T16:00:00Z"),
        ]
    );
    assert_eq!(rows.iter().map(|r| r.2).collect::<Vec<_>>(), (1..=5).map(Some).collect::<Vec<_>>());
    // Monday 00:15: the Sunday evening before in UTC.
    let r = f.add_series(c, A, json!({ "teacher_id": f.t1, "weekday": 0, "start_minute": 15, "delivery_mode": "online" })).await;
    let rows = f.sessions_of(id_of(&r)).await;
    assert_eq!(rows[0].1, utc("2030-01-06T20:15:00Z"));
    assert_eq!(rows.len(), 4, "the Monday after the last Sunday is outside teaching");
    // The preview gives the same weeks without writing.
    let r = f.post(&format!("/api/courses/{c}/series/preview"), json!({ "weekday": 6, "start_minute": 1200 }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["count"], json!(5));
    assert_eq!(r.json["weeks"][0]["starts_at"], json!("2030-01-06T16:00:00Z"));

    // Riyadh: the same wall clock is one hour later in UTC; a break over the
    // first week moves week 1.
    clean(&f.pool).await;
    let c = f
        .course(utc("2029-12-01T04:00:00Z"), utc("2029-12-20T04:00:00Z"), d(2030, 1, 6), d(2030, 2, 3), "Asia/Riyadh")
        .await;
    sqlx::query("INSERT INTO course_breaks (course_id, starts_on, ends_on) VALUES ($1, '2030-01-06', '2030-01-12')")
        .bind(c)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.add_series(c, A, json!({ "teacher_id": f.t1, "weekday": 6, "start_minute": 1200, "delivery_mode": "online" })).await;
    assert_eq!(r.json["timezone"], json!("Asia/Riyadh"));
    let rows = f.sessions_of(id_of(&r)).await;
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].1, utc("2030-01-13T17:00:00Z"));
    assert_eq!(rows[0].2, Some(1));
}

/// C2, D24, D25: the أميرة adds before registration; from
/// `registration_opens_at` her add, confirm, slot edit and delete are
/// refused; her supervisor (in scope, switch on) and the admin add for her,
/// confirmed at once; another supervisor and a switched-off supervisor
/// are refused.
#[tokio::test]
async fn t_series_add_lock_and_add_for_her() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.preparing_course().await;
    let r = f.add_series(c, T1, online(6, 1200)).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["teacher_id"], json!(f.t1.to_string()));
    assert_eq!(r.json["sessions"]["added"], json!(8));
    let own = id_of(&r);
    // A draft of hers: no حلقات until confirmed.
    let mut draft_body = online(2, 1080);
    draft_body["draft"] = json!(true);
    let r = f.add_series(c, T1, draft_body.clone()).await;
    assert_eq!(r.json["series_state"], json!("draft"), "{}", r.text);
    assert_eq!(r.json["sessions_count"], json!(0));
    let draft = id_of(&r);
    // A teacher cannot add for another teacher (the id names herself only
    // through her relation: another teacher's id is refused).
    let r = f.add_series(c, T1, json!({ "teacher_id": f.t2, "weekday": 1, "start_minute": 600, "delivery_mode": "online" })).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    // Edits before registration: fine.
    let r = f.put(&format!("/api/series/{own}"), json!({ "start_minute": 1230 }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["start_minute"], json!(1230));

    f.open_registration_now(c).await;
    let r = f.get("/api/courses/current", T1).await;
    assert_eq!(r.json["teacher_add_closed"], json!(true), "{}", r.text);
    let r = f.add_series(c, T1, online(3, 1200)).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "series_add_closed");
    let r = f.post(&format!("/api/series/{draft}/confirm"), json!({}), T1).await;
    assert_eq!(code(&r), "series_add_closed", "{}", r.text);
    let r = f.put(&format!("/api/series/{own}"), json!({ "start_minute": 1200 }), T1).await;
    assert_eq!(code(&r), "series_add_closed", "{}", r.text);
    let r = f.delete(&format!("/api/series/{own}"), T1).await;
    assert_eq!(code(&r), "series_add_closed", "{}", r.text);
    // The name is not the slot: still hers.
    let r = f.put(&format!("/api/series/{own}"), json!({ "name": "حلقة الأحد" }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // The list says so.
    let r = f.get(&format!("/api/courses/{c}/series"), T1).await;
    let mine = r.json.as_array().unwrap();
    assert_eq!(mine.len(), 2);
    assert!(mine.iter().all(|s| s["can_edit"] == json!(false)), "{}", r.text);

    // Her supervisor adds for her: confirmed at once, even asked as a draft.
    let mut for_her = draft_body.clone();
    for_her["teacher_id"] = json!(f.t1);
    // AF-046 phase B2: another day than her draft (confirmed next), since
    // two of her series may not share an hour.
    for_her["weekday"] = json!(3);
    let r = f.add_series(c, S1, for_her.clone()).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["series_state"], json!("confirmed"));
    assert_eq!(r.json["teacher_id"], json!(f.t1.to_string()));
    assert!(r.json["sessions"]["added"].as_u64().unwrap() > 0);
    // And confirms her draft.
    let r = f.post(&format!("/api/series/{draft}/confirm"), json!({}), S1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Another supervisor: outside her scope (404, AF-019's rule).
    let r = f.add_series(c, S2, for_her.clone()).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    // The admin: any أميرة, also one with no supervisor.
    let mut for_t3 = online(4, 600);
    for_t3["teacher_id"] = json!(f.t3);
    let r = f.add_series(c, A, for_t3).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    // A supervisor who teaches adds her own at any time.
    let r = f.add_series(c, S2, online(5, 600)).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["teacher_id"], json!(f.s2.to_string()));

    // `supervisor_manage` off: the supervisor is refused for her أميرة.
    f.switch("supervisor_manage", false).await;
    let r = f.add_series(c, S1, for_her).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "permission_disabled");
    f.switch("supervisor_manage", true).await;

    // Deleting after registration: the admin or her supervisor; refused
    // while it has students.
    f.enrol(own, f.st).await;
    let r = f.delete(&format!("/api/series/{own}"), S1).await;
    assert_eq!(code(&r), "series_has_students", "{}", r.text);
    let r = f.delete(&format!("/api/series/{draft}"), S1).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);

    // Old routes: archiving it through the room API is deleting it.
    let r = f.delete(&format!("/api/rooms/{own}"), T1).await;
    assert_eq!(code(&r), "series_add_closed", "{}", r.text);
}

/// Two confirms at once: one confirms, the other is refused; the weeks are
/// generated once.
#[tokio::test]
async fn t_confirm_twice_at_once() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.preparing_course().await;
    let mut b = online(6, 1200);
    b["draft"] = json!(true);
    let room = id_of(&f.add_series(c, T1, b).await);
    let uri = format!("/api/series/{room}/confirm");
    let (r1, r2) = tokio::join!(f.post(&uri, json!({}), T1), f.post(&uri, json!({}), A));
    let mut statuses = [r1.status, r2.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT], "{} / {}", r1.text, r2.text);
    assert_eq!(f.sessions_of(room).await.len(), 8);
}

/// D13: the أميرة never changes capacity; her supervisor and the admin do,
/// never below the approved count. B10: the zone, approval and visibility of
/// a course series are locked on the room route.
#[tokio::test]
async fn t_capacity_rules() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.preparing_course().await;
    let room = id_of(&f.add_series(c, T1, online(6, 1200)).await);
    let r = f.put(&format!("/api/series/{room}/capacity"), json!({ "max_students": 20 }), T1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "capacity_locked");
    // Fix pass 1 (finding 14): the room route refuses a course series'
    // capacity for everyone; it goes through `PUT /api/series/{id}/capacity`.
    let r = f.put(&format!("/api/rooms/{room}"), json!({ "max_students": 20 }), T1).await;
    assert_eq!(code(&r), "use_series_capacity", "{}", r.text);
    let r = f.put(&format!("/api/rooms/{room}"), json!({ "timezone": "Asia/Riyadh" }), A).await;
    assert_eq!(code(&r), "course_room_locked", "{}", r.text);
    let r = f.put(&format!("/api/rooms/{room}"), json!({ "requires_approval": true }), T1).await;
    assert_eq!(code(&r), "course_room_locked", "{}", r.text);
    // Name changes through the room route still work.
    let r = f.put(&format!("/api/rooms/{room}"), json!({ "name": "حلقة الأحد" }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["course_id"], json!(c.to_string()));

    for _ in 0..3 {
        let (s, _) = insert_password_user(&f.pool, "student", PW).await;
        f.enrol(room, s).await;
    }
    let r = f.put(&format!("/api/series/{room}/capacity"), json!({ "max_students": 2 }), S1).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "capacity_below_count");
    assert_eq!(r.json["approved_count"], json!(3));
    let r = f.put(&format!("/api/series/{room}/capacity"), json!({ "max_students": 16 }), S1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["max_students"], json!(16));
    let r = f.put(&format!("/api/series/{room}/capacity"), json!({ "max_students": 3 }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.put(&format!("/api/series/{room}/capacity"), json!({ "max_students": 30 }), S2).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    f.switch("supervisor_manage", false).await;
    let r = f.put(&format!("/api/series/{room}/capacity"), json!({ "max_students": 30 }), S1).await;
    assert_eq!(code(&r), "permission_disabled", "{}", r.text);
}

/// D11: from registration on, the أميرة no longer moves, cancels or deletes
/// a حلقة of a course series (`use_change_request`); titles stay hers. Old
/// routes never add a hand-made حلقة or schedule to a course series.
#[tokio::test]
async fn t_teacher_cannot_move_or_delete_after_registration() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.preparing_course().await;
    let room = id_of(&f.add_series(c, T1, online(6, 1200)).await);
    let rows = f.sessions_of(room).await;
    let (s1, s2) = (rows[0].0, rows[1].0);
    // Before registration: she moves one.
    let moved = rows[0].1 + Duration::hours(1);
    let r = f.put(&format!("/api/sessions/{s1}"), json!({ "scheduled_at": moved }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["sequence_no"], json!(1));
    assert_eq!(r.json["delivery_mode"], json!("online"));

    // Hand-made حلقات and schedules are refused on a course series.
    let r = f.post("/api/sessions", json!({ "room_id": room, "scheduled_at": Utc::now() + Duration::days(3) }), T1).await;
    assert_eq!(code(&r), "course_series_generated", "{}", r.text);
    let r = f.post("/api/schedules", json!({ "room_id": room, "day_of_week": 1, "start_time_minutes": 600 }), A).await;
    assert_eq!(code(&r), "course_series_generated", "{}", r.text);
    let r = f.post("/api/sessions/instant", json!({ "room_id": room }), T1).await;
    assert_eq!(code(&r), "course_series_generated", "{}", r.text);

    f.open_registration_now(c).await;
    let r = f.put(&format!("/api/sessions/{s2}"), json!({ "scheduled_at": rows[1].1 + Duration::hours(2) }), T1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "use_change_request");
    let r = f.put(&format!("/api/sessions/{s2}"), json!({ "status": "cancelled" }), T1).await;
    assert_eq!(code(&r), "use_change_request", "{}", r.text);
    let r = f.delete(&format!("/api/sessions/{s2}"), T1).await;
    assert_eq!(code(&r), "use_change_request", "{}", r.text);
    let r = f.delete(&format!("/api/sessions/group/{room}"), T1).await;
    assert_eq!(code(&r), "use_change_request", "{}", r.text);
    // A title is hers.
    let r = f.put(&format!("/api/sessions/{s2}"), json!({ "title": "حلقة أنس" }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Her supervisor and the admin still move it (they decide requests).
    let r = f.put(&format!("/api/sessions/{s2}"), json!({ "scheduled_at": rows[1].1 + Duration::hours(2) }), S1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.put(&format!("/api/sessions/{s2}"), json!({ "scheduled_at": rows[1].1 }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

/// R6, D7: titles by the owner, her supervisor and the admin; refused to
/// another teacher, another supervisor and a student.
#[tokio::test]
async fn t_titles_by_owner_scope_admin() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.preparing_course().await;
    let room = id_of(&f.add_series(c, T1, online(6, 1200)).await);
    let rows = f.sessions_of(room).await;
    let r = f.get(&format!("/api/series/{room}/sessions"), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["sessions"].as_array().unwrap().len(), 8);
    assert_eq!(r.json["sessions"][0]["title"], Value::Null);
    assert_eq!(r.json["can_edit_titles"], json!(true));
    let bulk = |who_title: &str| {
        json!({ "titles": [
            { "session_id": rows[0].0, "title": who_title },
            { "session_id": rows[1].0, "title": format!("{who_title} ٢") },
        ]})
    };
    for (w, want) in [
        (T1, StatusCode::OK),
        (S1, StatusCode::OK),
        (A, StatusCode::OK),
        (T2, StatusCode::FORBIDDEN),
        (T3, StatusCode::FORBIDDEN),
        (S2, StatusCode::NOT_FOUND),
        (St, StatusCode::FORBIDDEN),
    ] {
        let r = f.put(&format!("/api/series/{room}/titles"), bulk(&format!("{w:?}")), w).await;
        assert_eq!(r.status, want, "{w:?} {}", r.text);
        let r = f.put(&format!("/api/sessions/{}/title", rows[2].0), json!({ "title": "مريم" }), w).await;
        assert_eq!(r.status, want, "{w:?} single {}", r.text);
    }
    let title: Option<String> = sqlx::query_scalar("SELECT title FROM sessions WHERE id = $1")
        .bind(rows[0].0)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(title.as_deref(), Some("A"));
    // Empty clears it back to «الحلقة N».
    let r = f.put(&format!("/api/sessions/{}/title", rows[0].0), json!({ "title": "  " }), T1).await;
    assert_eq!(r.json["title"], Value::Null, "{}", r.text);
    // A حلقة of another series is refused in the bulk call.
    let other = id_of(&f.add_series(c, T2, online(1, 600)).await);
    let other_session = f.sessions_of(other).await[0].0;
    let r = f.put(&format!("/api/series/{room}/titles"), json!({ "titles": [{ "session_id": other_session, "title": "x" }] }), A).await;
    assert_eq!(code(&r), "session_not_in_series", "{}", r.text);
    // With `supervisor_manage` off the supervisor no longer edits titles.
    f.switch("supervisor_manage", false).await;
    let r = f.put(&format!("/api/sessions/{}/title", rows[3].0), json!({ "title": "x" }), S1).await;
    assert_eq!(code(&r), "permission_disabled", "{}", r.text);
}

/// R5, D5, owner question 12: a حضوري series needs a place of the
/// أميرة's institution; she changes one حلقة's place or all future ones
/// (students e-mailed) while `teacher_change_place` is on; off, refused.
#[tokio::test]
async fn t_place_rules_and_change() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.preparing_course().await;
    let in_person = |place: Option<Uuid>| {
        json!({ "weekday": 6, "start_minute": 1200, "delivery_mode": "in_person", "place_id": place })
    };
    let r = f.add_series(c, T1, in_person(None)).await;
    assert_eq!(code(&r), "place_required", "{}", r.text);
    let r = f.add_series(c, T1, in_person(Some(f.py1))).await;
    assert_eq!(code(&r), "place_not_allowed", "{}", r.text);
    let r = f.add_series(c, T1, in_person(Some(f.pxoff))).await;
    assert_eq!(code(&r), "place_not_allowed", "{}", r.text);
    let r = f.add_series(c, T1, in_person(Some(f.px1))).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["place_name"], json!("القاعة ١"));
    assert_eq!(r.json["institution_code"], json!(f.inst_x));
    let room = id_of(&r);
    let online_room = id_of(&f.add_series(c, T1, online(1, 600)).await);
    let (s_a, _) = insert_password_user(&f.pool, "student", PW).await;
    let (s_b, _) = insert_password_user(&f.pool, "student", PW).await;
    f.enrol(room, s_a).await;
    f.enrol(room, s_b).await;
    let rows = f.sessions_of(room).await;

    // One حلقة.
    let r = f.put(&format!("/api/sessions/{}/place", rows[2].0), json!({ "place_id": f.px2 }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["notified"], json!(2));
    assert_eq!(f.mails("place_changed", s_a).await, 1);
    // All future ones.
    let r = f.put(&format!("/api/series/{room}/place"), json!({ "place_id": f.px2 }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["changed"], json!(true));
    // Fix pass 1 (finding 2): one place mail per student and series an hour;
    // the in-app entry carries the latest place.
    assert_eq!(f.mails("place_changed", s_b).await, 1);
    let r = f.get(&format!("/api/series/{room}/sessions"), T1).await;
    assert!(r.json["sessions"].as_array().unwrap().iter().all(|s| s["place_name"] == json!("القاعة ٢")), "{}", r.text);
    // The same place again: nothing changes, nobody is e-mailed.
    let r = f.put(&format!("/api/series/{room}/place"), json!({ "place_id": f.px2 }), T1).await;
    assert_eq!(r.json["changed"], json!(false));
    assert_eq!(f.mails("place_changed", s_b).await, 1);
    // Another institution's place, an online series.
    let r = f.put(&format!("/api/series/{room}/place"), json!({ "place_id": f.py1 }), T1).await;
    assert_eq!(code(&r), "place_not_allowed", "{}", r.text);
    let r = f.put(&format!("/api/series/{online_room}/place"), json!({ "place_id": f.px1 }), T1).await;
    assert_eq!(code(&r), "not_in_person", "{}", r.text);
    // Switch off: the أميرة is refused; her supervisor still may.
    f.switch("teacher_change_place", false).await;
    let r = f.put(&format!("/api/series/{room}/place"), json!({ "place_id": f.px1 }), T1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "permission_disabled");
    let r = f.put(&format!("/api/sessions/{}/place", rows[3].0), json!({ "place_id": f.px1 }), T1).await;
    assert_eq!(code(&r), "permission_disabled", "{}", r.text);
    let r = f.put(&format!("/api/series/{room}/place"), json!({ "place_id": f.px1 }), S1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

/// B9: a حضوري حلقة never opens a live room, a LiveKit token or Meet.
#[tokio::test]
async fn t_in_person_join_refused() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.preparing_course().await;
    let r = f
        .add_series(c, T1, json!({ "weekday": 6, "start_minute": 1200, "delivery_mode": "in_person", "place_id": f.px1 }))
        .await;
    let room = id_of(&r);
    let s = f.sessions_of(room).await[0].0;
    let r = f.put(&format!("/api/sessions/{s}"), json!({ "status": "in_progress" }), T1).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "in_person_session");
    let r = f.get(&format!("/api/sessions/{s}"), T1).await;
    assert_eq!(r.json["delivery_mode"], json!("in_person"), "{}", r.text);
    assert_eq!(r.json["place_name"], json!("القاعة ١"));
    // Even if it were marked live: no token, no Meet.
    sqlx::query("UPDATE sessions SET status = 'in_progress' WHERE id = $1")
        .bind(s)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.post("/api/livekit/token", json!({ "session_id": s }), T1).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "in_person_session");
    // AF-030: join-meet is gone for every حلقة (410).
    let r = f.post(&format!("/api/sessions/{s}/join-meet"), json!({}), T1).await;
    assert_eq!(r.status, StatusCode::GONE, "{}", r.text);
    assert_eq!(code(&r), "gone");
    sqlx::query("UPDATE sessions SET status = 'scheduled' WHERE id = $1")
        .bind(s)
        .execute(&f.pool)
        .await
        .unwrap();
    // Nor can the series or one of its حلقات be moved to Google Meet (the
    // calendar invite would carry a Meet link).
    let r = f.put(&format!("/api/rooms/{room}/venue"), json!({ "venue": "google_meet" }), T1).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "in_person_session");
    let r = f.put(&format!("/api/sessions/{s}/venue"), json!({ "venue": "google_meet" }), A).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "in_person_session");
    // The audio-room venue is still accepted (it is the default).
    let r = f.put(&format!("/api/rooms/{room}/venue"), json!({ "venue": "livekit" }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

/// A change of the teaching dates or breaks: the preview counts, the apply
/// does exactly that, past حلقات are never touched, a second apply is a
/// no-op.
#[tokio::test]
async fn t_date_change_preview_and_apply() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let now = Utc::now();
    let today = now.date_naive();
    // Running: registration closed, teaching began three weeks ago, 8 weeks left.
    let starts = today - Duration::days(21);
    let ends = today + Duration::days(55);
    let c = f.course(now - Duration::days(40), now - Duration::days(25), starts, ends, "Asia/Muscat").await;
    let wd = (today.weekday().num_days_from_monday() + 1) % 7; // tomorrow's weekday
    let r = f.add_series(c, A, json!({ "teacher_id": f.t1, "weekday": wd, "start_minute": 1200, "delivery_mode": "online" })).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let room = id_of(&r);
    let future = f.sessions_of(room).await;
    assert!(future.iter().all(|s| s.1 > now), "only future weeks are generated");
    assert_eq!(future[0].2, Some(4), "weeks keep the course numbering");
    // Two held حلقات in the past (as if generated before).
    let mut past = Vec::new();
    for (i, days) in [(1, 20i64), (2, 13)] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status, sequence_no) \
             VALUES ($1, $2, 60, 'completed', $3) RETURNING id",
        )
        .bind(room)
        .bind(now - Duration::days(days))
        .bind(i)
        .fetch_one(&f.pool)
        .await
        .unwrap();
        past.push(id);
    }
    let before_past: Vec<(DateTime<Utc>, Option<i32>, String)> =
        sqlx::query_as("SELECT scheduled_at, sequence_no, status::text FROM sessions WHERE id = ANY($1) ORDER BY scheduled_at")
            .bind(&past)
            .fetch_all(&f.pool)
            .await
            .unwrap();

    // Two more weeks at the end, and a break over the next week's حلقة.
    let next_local = future[0].1.with_timezone(&chrono_tz::Asia::Muscat).date_naive();
    let change = json!({
        "teaching_starts_on": starts, "teaching_ends_on": ends + Duration::days(14),
        "breaks": [{ "starts_on": next_local, "ends_on": next_local, "label": "اختبارات" }]
    });
    for w in [T1, S1, St] {
        let r = f.post(&format!("/api/admin/courses/{c}/schedule-change/preview"), change.clone(), w).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?}");
    }
    let r = f.post(&format!("/api/admin/courses/{c}/schedule-change/preview"), change.clone(), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["added"], json!(2), "{}", r.text);
    assert_eq!(r.json["cancelled"], json!(1), "{}", r.text);
    assert_eq!(r.json["applied"], json!(false));
    assert_eq!(f.sessions_of(room).await.len(), future.len() + 2, "the preview wrote nothing");

    let r = f.post(&format!("/api/admin/courses/{c}/schedule-change/apply"), change.clone(), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["added"], json!(2));
    assert_eq!(r.json["cancelled"], json!(1));
    let after_past: Vec<(DateTime<Utc>, Option<i32>, String)> =
        sqlx::query_as("SELECT scheduled_at, sequence_no, status::text FROM sessions WHERE id = ANY($1) ORDER BY scheduled_at")
            .bind(&past)
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert_eq!(before_past, after_past, "past حلقات never change");
    let rows = f.sessions_of(room).await;
    let cancelled: Vec<_> = rows.iter().filter(|r| r.3 == "cancelled").collect();
    assert_eq!(cancelled.len(), 1);
    assert_eq!(cancelled[0].0, future[0].0);
    let active: Vec<_> = rows.iter().filter(|r| r.3 == "scheduled").collect();
    assert_eq!(active.len(), future.len() - 1 + 2);
    let r = f.get(&format!("/api/admin/courses/{c}"), A).await;
    assert_eq!(r.json["breaks"].as_array().unwrap().len(), 1);
    // Again: nothing to do.
    let r = f.post(&format!("/api/admin/courses/{c}/schedule-change/apply"), change, A).await;
    assert_eq!(r.json["added"], json!(0), "{}", r.text);
    assert_eq!(r.json["cancelled"], json!(0));
    assert_eq!(r.json["changed"], json!(0));
}

/// R2, D21, D26: one launch e-mail per أميرة, never twice within the hour
/// (also two requests at once); the re-send reaches only those without a
/// confirmed series.
#[tokio::test]
async fn t_launch_email_once_and_resend() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let now = Utc::now();
    let today = now.date_naive();
    let c: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on) VALUES ('سورة مريم', '2026/2027', $1, $2, $3, $4) RETURNING id",
    )
    .bind(now + Duration::days(10))
    .bind(now + Duration::days(20))
    .bind(today + Duration::days(25))
    .bind(today + Duration::days(80))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let uri = format!("/api/admin/courses/{c}/invitations");
    let chosen = json!({ "teacher_ids": [f.t1, f.t2, f.t3] });
    let r = f.post(&uri, chosen.clone(), A).await;
    assert_eq!(code(&r), "course_not_published", "{}", r.text);
    f.post(&format!("/api/admin/courses/{c}/publish"), json!({}), A).await;
    for w in [T1, S1, St] {
        assert_eq!(f.post(&uri, chosen.clone(), w).await.status, StatusCode::FORBIDDEN);
    }
    let (r1, r2) = tokio::join!(f.post(&uri, chosen.clone(), A), f.post(&uri, chosen.clone(), A));
    assert_eq!(r1.status, StatusCode::OK, "{}", r1.text);
    assert_eq!(r2.status, StatusCode::OK, "{}", r2.text);
    assert_eq!(r1.json["sent"].as_u64().unwrap() + r2.json["sent"].as_u64().unwrap(), 3, "{} / {}", r1.text, r2.text);
    for t in [f.t1, f.t2, f.t3] {
        assert_eq!(f.mails("course_launch", t).await, 1);
    }
    let body: String = sqlx::query_scalar(
        "SELECT body_text FROM notifications WHERE template_key = 'course_launch' AND recipient_user_id = $1",
    )
    .bind(f.t1)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(body.contains("سورة مريم") && body.contains("/my-series"), "{body}");
    // Within the hour: nothing more.
    let r = f.post(&uri, chosen.clone(), A).await;
    assert_eq!(r.json["sent"], json!(0));
    assert_eq!(r.json["skipped_recent"], json!(3));
    let r = f.get(&format!("/api/admin/courses/{c}/teachers"), A).await;
    let row = r.json.as_array().unwrap().iter().find(|t| t["teacher_id"] == json!(f.t1.to_string())).unwrap().clone();
    assert!(row["invited_last_at"].is_string(), "{row}");
    assert_eq!(row["confirmed_series"], json!(0));

    // An hour later, T1 has a series: the re-send skips her.
    f.add_series(c, T1, online(6, 1200)).await;
    sqlx::query("UPDATE course_invitations SET last_sent_at = last_sent_at - interval '2 hours' WHERE course_id = $1")
        .bind(c)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.post(&uri, json!({ "teacher_ids": [f.t1, f.t2, f.t3], "only_without_series": true }), A).await;
    assert_eq!(r.json["sent"], json!(2), "{}", r.text);
    assert_eq!(r.json["skipped_has_series"], json!(1));
    assert_eq!(f.mails("course_launch", f.t1).await, 1);
    assert_eq!(f.mails("course_launch", f.t2).await, 2);
    let r = f.get(&format!("/api/admin/courses/{c}"), A).await;
    assert_eq!(r.json["totals"]["teachers_confirmed"], json!(1), "{}", r.text);
    assert_eq!(r.json["totals"]["series_confirmed"], json!(1));
    assert_eq!(r.json["totals"]["seats_total"], json!(15));
}

/// Places: the admin for any institution; a supervisor for her أميرات'
/// institutions only; an أميرة reads her own institution's enabled places.
#[tokio::test]
async fn t_places_api() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    let r = f.post("/api/places", json!({ "institution_code": f.inst_y, "name_ar": "قاعة المؤتمرات" }), A).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let r = f.post("/api/places", json!({ "institution_code": f.inst_x, "name_ar": "مختبر اللغات" }), S1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let lab = id_of(&r);
    let r = f.post("/api/places", json!({ "institution_code": f.inst_x, "name_ar": "مختبر اللغات" }), S1).await;
    assert_eq!(code(&r), "duplicate_place", "{}", r.text);
    let r = f.post("/api/places", json!({ "institution_code": f.inst_y, "name_ar": "مكان آخر" }), S1).await;
    assert_eq!(code(&r), "institution_out_of_scope", "{}", r.text);
    let r = f.post("/api/places", json!({ "institution_code": "nope", "name_ar": "مكان" }), A).await;
    assert_eq!(code(&r), "unknown_institution", "{}", r.text);
    for w in [T1, St] {
        let r = f.post("/api/places", json!({ "institution_code": f.inst_x, "name_ar": "مكان" }), w).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?}");
    }
    let r = f.get("/api/places", S1).await;
    assert!(r.json["places"].as_array().unwrap().iter().all(|p| p["institution_code"] == json!(f.inst_x)), "{}", r.text);
    assert_eq!(r.json["can_manage"], json!(true));
    let r = f.get("/api/places", T1).await;
    let names: Vec<&str> = r.json["places"].as_array().unwrap().iter().map(|p| p["name_ar"].as_str().unwrap()).collect();
    assert!(names.contains(&"القاعة ١") && !names.contains(&"القاعة المغلقة"), "{names:?}");
    assert_eq!(r.json["can_manage"], json!(false));
    let r = f.put(&format!("/api/places/{lab}"), json!({ "enabled": false }), S1).await;
    assert_eq!(r.json["enabled"], json!(false), "{}", r.text);
    let r = f.delete(&format!("/api/places/{lab}"), S1).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    let _ = (f.px1, f.px2, f.inst_y.clone());
}

/// A student calls none of the staff endpoints.
#[tokio::test]
async fn t_student_refused_everywhere() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.preparing_course().await;
    let room = id_of(&f.add_series(c, T1, online(6, 1200)).await);
    let s = f.sessions_of(room).await[0].0;
    let calls: Vec<(Method, String, Option<Value>)> = vec![
        (Method::GET, "/api/admin/courses".into(), None),
        (Method::POST, "/api/admin/courses".into(), Some(json!({}))),
        (Method::GET, format!("/api/admin/courses/{c}"), None),
        (Method::PUT, format!("/api/admin/courses/{c}"), Some(json!({ "name_ar": "x y" }))),
        (Method::POST, format!("/api/admin/courses/{c}/publish"), Some(json!({}))),
        (Method::POST, format!("/api/admin/courses/{c}/archive"), Some(json!({}))),
        (Method::GET, format!("/api/admin/courses/{c}/teachers"), None),
        (Method::POST, format!("/api/admin/courses/{c}/invitations"), Some(json!({}))),
        (Method::GET, format!("/api/courses/{c}/series"), None),
        (Method::POST, format!("/api/courses/{c}/series"), Some(online(1, 600))),
        (Method::POST, format!("/api/courses/{c}/series/preview"), Some(json!({ "weekday": 1, "start_minute": 600 }))),
        (Method::PUT, format!("/api/series/{room}"), Some(json!({ "name": "x y" }))),
        (Method::POST, format!("/api/series/{room}/confirm"), Some(json!({}))),
        (Method::DELETE, format!("/api/series/{room}"), None),
        (Method::PUT, format!("/api/series/{room}/capacity"), Some(json!({ "max_students": 20 }))),
        (Method::PUT, format!("/api/series/{room}/place"), Some(json!({ "place_id": f.px1 }))),
        (Method::GET, format!("/api/series/{room}/sessions"), None),
        (Method::PUT, format!("/api/series/{room}/titles"), Some(json!({ "titles": [] }))),
        (Method::PUT, format!("/api/sessions/{s}/title"), Some(json!({ "title": "x" }))),
        (Method::PUT, format!("/api/sessions/{s}/place"), Some(json!({ "place_id": f.px1 }))),
        (Method::GET, "/api/places".into(), None),
        (Method::POST, "/api/places".into(), Some(json!({ "institution_code": f.inst_x, "name_ar": "مكان" }))),
    ];
    for (m, uri, body) in calls {
        let r = f.req(m.clone(), &uri, body, St).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{m} {uri}: {}", r.text);
    }
    // The current course is open to her (phase C builds on it).
    let r = f.get("/api/courses/current", St).await;
    assert_eq!(r.status, StatusCode::OK);
}

/// A finished course is read-only for everyone but the admin's archive.
#[tokio::test]
async fn t_finished_course_read_only() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    clean(&f.pool).await;
    let c = f.preparing_course().await;
    let room = id_of(&f.add_series(c, T1, online(6, 1200)).await);
    let s = f.sessions_of(room).await[0].0;
    let today = Utc::now().date_naive();
    sqlx::query(
        "UPDATE courses SET registration_opens_at = NOW() - interval '60 days', \
         registration_closes_at = NOW() - interval '50 days', teaching_starts_on = $2, teaching_ends_on = $3 WHERE id = $1",
    )
    .bind(c)
    .bind(today - Duration::days(40))
    .bind(today - Duration::days(2))
    .execute(&f.pool)
    .await
    .unwrap();
    let r = f.get(&format!("/api/admin/courses/{c}"), A).await;
    assert_eq!(r.json["state"], json!("finished"), "{}", r.text);
    for w in [A, S1, T1] {
        let r = f.add_series(c, w, json!({ "teacher_id": f.t1, "weekday": 1, "start_minute": 600, "delivery_mode": "online" })).await;
        assert_eq!(code(&r), "course_read_only", "{w:?} {}", r.text);
        let r = f.put(&format!("/api/sessions/{s}/title"), json!({ "title": "x" }), w).await;
        assert_eq!(code(&r), "course_read_only", "{w:?} {}", r.text);
        let r = f.put(&format!("/api/sessions/{s}"), json!({ "title": "x" }), w).await;
        assert_eq!(code(&r), "course_read_only", "{w:?} {}", r.text);
    }
    let r = f.put(&format!("/api/admin/courses/{c}"), json!({ "name_ar": "سورة الكهف" }), A).await;
    assert_eq!(code(&r), "course_read_only", "{}", r.text);
    let r = f.post(&format!("/api/admin/courses/{c}/archive"), json!({}), A).await;
    assert_eq!(r.json["state"], json!("archived"), "{}", r.text);
    let r = f.post(&format!("/api/admin/courses/{c}/unarchive"), json!({}), A).await;
    assert_eq!(r.json["state"], json!("finished"), "{}", r.text);
}
