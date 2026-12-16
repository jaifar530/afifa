// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase D: reminders and attendance (study section 12, owner comment
//! C4; R6, R7, R21-R23; D7, D8, D27-D37; notes B5, B6, B8).
//!
//! The jobs run with a moved clock (`run_jobs(now)`) on حلقات in 2030; the
//! HTTP rules (the sheet, the window, the lists) read the real clock, so
//! those tests place their حلقات in the real past and backdate the
//! confirmation (the instants themselves are proven in the unit tests of
//! `attendance::rules` and `notifications::course_jobs`).
//!
//! Fixture: admins A and A2; supervisor S1 over T1 and T2 (S1 also teaches a
//! series of her own); supervisor S2 with no أميرة; T3 without a supervisor;
//! students St1..St4. Everyone's e-mail is verified.
//!
//! Courses are global, so every test holds one lock and starts by deleting
//! every course and course series. Needs `TEST_DATABASE_URL`; without it the
//! tests pass without checking.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;
use maqraa::attendance::{Editor, Status, Write};

const PW: &str = "long-enough-password";
const MUSCAT: chrono_tz::Tz = chrono_tz::Asia::Muscat;

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    A,
    A2,
    S1,
    S2,
    T1,
    T2,
    T3,
    St1,
    St2,
    St3,
    St4,
}
use Who::*;

/// Muscat wall clock → UTC.
fn mct(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
    MUSCAT
        .with_ymd_and_hms(y, m, d, h, min, 0)
        .single()
        .unwrap()
        .with_timezone(&Utc)
}

fn code(r: &Reply) -> &str {
    r.json["code"].as_str().unwrap_or("")
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    ids: std::collections::HashMap<&'static str, Uuid>,
    course: Uuid,
    place: Uuid,
}

fn key(w: Who) -> &'static str {
    match w {
        A => "A",
        A2 => "A2",
        S1 => "S1",
        S2 => "S2",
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
        A | A2 => "admin",
        S1 | S2 => "supervisor",
        T1 | T2 | T3 => "teacher",
        St1 | St2 | St3 | St4 => "student",
    }
}

const ALL: [Who; 11] = [A, A2, S1, S2, T1, T2, T3, St1, St2, St3, St4];

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM courses").execute(pool).await.unwrap();
    sqlx::query("DELETE FROM app_settings WHERE starts_with(key, 'role.')").execute(pool).await.unwrap();
}

impl Fx {
    async fn new() -> Option<Fx> {
        Self::with(|_| {}).await
    }

    async fn with(tweak: impl FnOnce(&mut maqraa::config::AppConfig)) -> Option<Fx> {
        let pool = test_pool().await?;
        let mut cfg = default_config();
        cfg.notifications_enabled = true;
        tweak(&mut cfg);
        let app = app(state(pool.clone(), cfg.clone()));
        let mut ids = std::collections::HashMap::new();
        for w in ALL {
            let (id, _) = insert_password_user(&pool, role(w), PW).await;
            ids.insert(key(w), id);
        }
        let tag = format!("ح{}", &Uuid::new_v4().simple().to_string()[..6]);
        for (i, w) in ALL.iter().enumerate() {
            sqlx::query(
                "UPDATE users SET email_verified_at = NOW(), name = $2, first_name = $2, second_name = 'سالم', \
                 third_name = 'حمد', tribe_name = $3 WHERE id = $1",
            )
            .bind(ids[key(*w)])
            .bind(format!("{}{i}", key(*w)))
            .bind(&tag)
            .execute(&pool)
            .await
            .unwrap();
        }
        for (t, s) in [(T1, S1), (T2, S1)] {
            sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
                .bind(ids[key(t)])
                .bind(ids[key(s)])
                .execute(&pool)
                .await
                .unwrap();
        }
        let inst = format!("af24d_{}", &Uuid::new_v4().simple().to_string()[..8]);
        sqlx::query("INSERT INTO institutions (code, name_ar, kind) VALUES ($1, $2, 'university')")
            .bind(&inst)
            .bind(format!("جامعة {inst}"))
            .execute(&pool)
            .await
            .unwrap();
        let place: Uuid = sqlx::query_scalar(
            "INSERT INTO places (institution_code, name_ar) VALUES ($1, 'قاعة النور') RETURNING id",
        )
        .bind(&inst)
        .fetch_one(&pool)
        .await
        .unwrap();
        Some(Fx { pool, cfg, app, ids, course: Uuid::nil(), place })
    }

    fn id(&self, w: Who) -> Uuid {
        self.ids[key(w)]
    }

    /// Clean, then one published course in 2030 (Muscat).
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

    /// Another published course with the same dates: a student holds one
    /// series per مقرر (C3), so a test that needs her in several kinds of
    /// series puts each in its own مقرر. AF-046: one seat per student per
    /// academic year, so each such مقرر gets an academic year of its own.
    async fn series_in_another_course(&self, teacher: Who, mode: &str) -> Uuid {
        let course: Uuid = sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at) \
             VALUES ('مقرر آخر', '2029/2030 ' || left(md5(random()::text), 8), 'Asia/Muscat', '2029-12-01T04:00:00Z', '2029-12-20T04:00:00Z', \
             '2030-01-05', '2030-06-27', NOW()) RETURNING id",
        )
        .fetch_one(&self.pool)
        .await
        .unwrap();
        let room = self.series(teacher, mode).await;
        sqlx::query("UPDATE rooms SET course_id = $2 WHERE id = $1")
            .bind(room)
            .bind(course)
            .execute(&self.pool)
            .await
            .unwrap();
        room
    }

    /// A confirmed series of `teacher` in the course; `mode`: online,
    /// in_person, or `meet` (online on Google Meet).
    async fn series(&self, teacher: Who, mode: &str) -> Uuid {
        let id = Uuid::new_v4();
        let (delivery, venue, place) = match mode {
            "in_person" => ("in_person", "livekit", Some(self.place)),
            "meet" => ("online", "google_meet", None),
            _ => ("online", "livekit", None),
        };
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, course_id, delivery_mode, venue, place_id, series_state, \
             series_weekday, series_start_minute, series_duration_minutes, requires_approval, is_public, \
             website_listed, timezone, max_students) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'confirmed', 6, 1200, 60, false, false, false, 'Asia/Muscat', 15)",
        )
        .bind(id)
        .bind(format!("سلسلة {} {}", key(teacher), &id.simple().to_string()[..4]))
        .bind(self.id(teacher))
        .bind(self.course)
        .bind(delivery)
        .bind(venue)
        .bind(place)
        .execute(&self.pool)
        .await
        .unwrap();
        // AF-030: Meet is in effect only with a pasted link.
        if mode == "meet" {
            sqlx::query("UPDATE rooms SET meet_link = 'https://meet.google.com/abc-defg-hij' WHERE id = $1")
                .bind(id)
                .execute(&self.pool)
                .await
                .unwrap();
        }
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

    /// A حلقة at `at` (60 minutes) with one row per approved student. The
    /// rows are written while it is in the future (the placeholder trigger
    /// refuses rows for a course حلقة that has ended), then it is moved.
    async fn session(&self, room: Uuid, at: DateTime<Utc>, seq: i32) -> Uuid {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, sequence_no) \
             VALUES ($1, '2035-01-01T00:00:00Z', 60, $2) RETURNING id",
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

    async fn last_mail(&self, template: &str, w: Who) -> (String, String) {
        sqlx::query_as(
            "SELECT subject, body_text FROM notifications WHERE template_key = $1 AND recipient_user_id = $2 \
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

    /// The library write, with a moved clock.
    async fn write(&self, session: Uuid, w: Who, editor: Editor, op: Write, now: DateTime<Utc>) -> Result<(), String> {
        let id = self.id(w);
        let email = format!("{}@example.com", key(w));
        let r = maqraa::authz::Role::parse(role(w)).unwrap();
        maqraa::attendance::write(
            &self.pool,
            maqraa::audit::Who::User { id, email: &email, role: r },
            id,
            editor,
            session,
            op,
            now,
        )
        .await
        .map_err(|e| e.code.to_string())
    }

    async fn confirm_all(&self, session: Uuid, status: Status, now: DateTime<Utc>) {
        let students: Vec<Uuid> = sqlx::query_scalar("SELECT student_id FROM session_attendance WHERE session_id = $1")
            .bind(session)
            .fetch_all(&self.pool)
            .await
            .unwrap();
        let changes = students.into_iter().map(|s| (s, Some(status))).collect();
        self.write(session, A, Editor::Admin, Write::Statuses { changes, notes: None, confirm: true }, now)
            .await
            .unwrap();
    }

    fn token(&self, w: Who) -> String {
        maqraa::auth::jwt::create_token(self.id(w), role(w), &self.cfg.jwt_secret).unwrap()
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, w: Who) -> Reply {
        let bearer = format!("Bearer {}", self.token(w));
        call(&self.app, method, uri, body, &[("authorization", &bearer), ("x-real-ip", "10.24.4.1")]).await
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

    async fn switch(&self, key: &str, on: bool) {
        let r = self.put("/api/admin/role-settings", json!({ "key": key, "enabled": on }), A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }

    fn rows(&self, students: &[(Who, Option<&str>)]) -> Value {
        json!(students
            .iter()
            .map(|(w, s)| json!({ "student_id": self.id(*w), "status": s }))
            .collect::<Vec<_>>())
    }
}

// ---------------------------------------------------------------------------
// Title reminders (R6, R7, D7, D8)
// ---------------------------------------------------------------------------

/// An untitled حلقة yields exactly the five stage mails (7, 4, 2, 1, 0 days
/// before, at 09:00 Muscat) on a clock moved day by day and twice a day;
/// nothing before 09:00; one in-app entry a day.
#[tokio::test]
async fn t_title_five_stages_on_a_moving_clock() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T1, "online").await;
    // Sunday 2030-01-20 20:00 Muscat.
    let s = f.session(room, mct(2030, 1, 20, 20, 0), 3).await;
    for day in 10..=21 {
        f.run(mct(2030, 1, day, 8, 59)).await;
        f.run(mct(2030, 1, day, 9, 0)).await;
        f.run(mct(2030, 1, day, 9, 10)).await;
    }
    assert_eq!(f.mails("title_reminder", T1).await, 5);
    let stages: Vec<String> = sqlx::query_scalar(
        "SELECT claim_key FROM reminder_claims WHERE kind = 'title' AND session_id = $1 ORDER BY created_at",
    )
    .bind(s)
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        stages,
        [7, 4, 2, 1, 0].iter().map(|d| format!("title:{s}:{d}")).collect::<Vec<_>>()
    );
    assert_eq!(f.in_app("title_reminder", T1).await, 5);
    let (subject, body) = f.last_mail("title_reminder", T1).await;
    assert!(subject.contains("عناوين حلقاتك"), "{subject}");
    assert!(body.contains("الحلقة 3") && body.contains("اليوم"), "{body}");
    assert!(body.contains(&format!("/series/{room}/titles")), "{body}");
}

/// Nothing for a حلقة titled before its stage; a missed stage is not
/// caught up later.
#[tokio::test]
async fn t_title_none_after_it_is_titled() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T2, "online").await;
    let s = f.session(room, mct(2030, 2, 10, 20, 0), 6).await;
    f.run(mct(2030, 2, 3, 9, 0)).await; // 7 days before
    assert_eq!(f.mails("title_reminder", T2).await, 1);
    sqlx::query("UPDATE sessions SET title = 'حلقة أنس' WHERE id = $1").bind(s).execute(&f.pool).await.unwrap();
    for day in 4..=10 {
        f.run(mct(2030, 2, day, 9, 30)).await;
    }
    assert_eq!(f.mails("title_reminder", T2).await, 1, "titled: no more stages");
    // Cancelled حلقات are skipped too.
    let c = f.session(room, mct(2030, 2, 17, 20, 0), 7).await;
    sqlx::query("UPDATE sessions SET status = 'cancelled' WHERE id = $1").bind(c).execute(&f.pool).await.unwrap();
    f.run(mct(2030, 2, 10, 9, 0)).await;
    assert_eq!(f.mails("title_reminder", T2).await, 1, "cancelled: no stage");
}

/// One e-mail per أميرة per day lists every حلقة that hits a stage that day
/// (several series); a second run, and two runs at once, send nothing more.
#[tokio::test]
async fn t_title_one_digest_per_day_and_runs_twice_send_once() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let r1 = f.series(T1, "online").await;
    let r2 = f.series(T1, "in_person").await;
    // On Saturday 2030-03-02 at 09:00: 7, 4 and 1 days before; one more on
    // Sunday the 10th, 8 days away (no stage).
    f.session(r1, mct(2030, 3, 9, 18, 0), 10).await;
    f.session(r1, mct(2030, 3, 6, 18, 0), 9).await;
    f.session(r2, mct(2030, 3, 3, 7, 0), 9).await; // Sunday 07:00: stage 1 on Saturday
    f.session(r2, mct(2030, 3, 10, 7, 0), 10).await;
    let now = mct(2030, 3, 2, 9, 0);
    let (a, b) = tokio::join!(
        maqraa::notifications::run_jobs(&f.pool, &f.cfg, now),
        maqraa::notifications::run_jobs(&f.pool, &f.cfg, now)
    );
    a.unwrap();
    b.unwrap();
    f.run(now + Duration::minutes(10)).await;
    assert_eq!(f.mails("title_reminder", T1).await, 1);
    let (subject, body) = f.last_mail("title_reminder", T1).await;
    assert!(subject.contains('٣'), "three in the subject: {subject}");
    assert!(body.matches("الحلقة").count() >= 3, "{body}");
    assert!(body.contains("غدًا") && body.contains("بعد ٧ أيام") && body.contains("بعد ٤ أيام"), "{body}");
    assert!(body.contains("/my-series"), "two series: the general link");
    assert_eq!(f.in_app("title_reminder", T1).await, 1);
    let claims: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reminder_claims WHERE kind = 'title' AND user_id = $1")
        .bind(f.id(T1))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(claims, 3);
}

// ---------------------------------------------------------------------------
// Student reminders (B8)
// ---------------------------------------------------------------------------

/// In a course series one reminder per حلقة and student for حضوري: at 20:00
/// the evening before with the place. AF-036: an online حلقة, course or free,
/// has stage A (3 hours before) and stage B (15 minutes before) for the
/// students and the أميرة in place of the old 1-hour (course) and
/// 24-hour/1-hour (free) reminders; AF-013 respected.
#[tokio::test]
async fn t_student_reminder_once_per_halqa_and_free_rooms_unchanged() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    // St3 switched reminders off.
    sqlx::query(
        "INSERT INTO notification_preferences (user_id, session_reminders) VALUES ($1, false) \
         ON CONFLICT (user_id) DO UPDATE SET session_reminders = false",
    )
    .bind(f.id(St3))
    .execute(&f.pool)
    .await
    .unwrap();
    let online = f.series(T1, "online").await;
    f.enrol(online, &[St1, St3]).await;
    let at = mct(2030, 4, 7, 20, 0);
    f.session(online, at, 14).await;
    for m in [26 * 60, 23 * 60, 240, 181] {
        f.run(at - Duration::minutes(m)).await;
    }
    assert_eq!(f.mails("session_reminder", St1).await, 0, "nothing before stage A");
    f.run(at - Duration::minutes(180)).await;
    f.run(at - Duration::minutes(120)).await;
    f.run(at - Duration::minutes(60)).await;
    f.run(at - Duration::minutes(30)).await;
    assert_eq!(f.mails("session_reminder", St1).await, 1, "stage A, 3 hours before");
    f.run(at - Duration::minutes(15)).await;
    f.run(at - Duration::minutes(5)).await;
    assert_eq!(f.mails("session_reminder", St1).await, 2, "stage B, 15 minutes before");
    assert_eq!(f.mails("session_reminder", St3).await, 0, "AF-013: switched off");
    // AF-036 (R7): the أميرة's two stages, no nudge.
    assert_eq!(f.mails("session_reminder", T1).await, 2);
    assert_eq!(f.mails("teacher_session_nudge", T1).await, 0);

    let in_person = f.series(T2, "in_person").await;
    f.enrol(in_person, &[St2]).await;
    let at2 = mct(2030, 4, 9, 7, 30); // Tuesday 07:30
    f.session(in_person, at2, 14).await;
    f.run(mct(2030, 4, 8, 19, 59)).await;
    assert_eq!(f.mails("session_reminder", St2).await, 0);
    f.run(mct(2030, 4, 8, 20, 0)).await;
    f.run(mct(2030, 4, 8, 23, 0)).await;
    f.run(at2 - Duration::minutes(30)).await;
    assert_eq!(f.mails("session_reminder", St2).await, 1, "one, the evening before");
    let (subject, body) = f.last_mail("session_reminder", St2).await;
    assert!(subject.contains("الحضورية"), "{subject}");
    assert!(body.contains("قاعة النور"), "the place: {body}");
    assert!(!body.contains("meet.google"), "{body}");

    // AF-036: a free room has the same two stages.
    let free = f.free_room(T3).await;
    f.enrol(free, &[St4]).await;
    let at3 = mct(2030, 4, 11, 18, 0);
    sqlx::query("INSERT INTO sessions (room_id, scheduled_at) VALUES ($1, $2)")
        .bind(free)
        .bind(at3)
        .execute(&f.pool)
        .await
        .unwrap();
    f.run(at3 - Duration::hours(23)).await;
    f.run(at3 - Duration::minutes(180)).await;
    f.run(at3 - Duration::minutes(50)).await;
    assert_eq!(f.mails("session_reminder", St4).await, 1, "stage A");
    f.run(at3 - Duration::minutes(15)).await;
    assert_eq!(f.mails("session_reminder", St4).await, 2, "stages A and B");
}

// ---------------------------------------------------------------------------
// The sheet (D27-D31, D34)
// ---------------------------------------------------------------------------

/// Proposal from the join times with the 10-minute line; Meet from the
/// presses; حضوري undecided. A proposal is not stored.
#[tokio::test]
async fn t_proposal_live_meet_in_person() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::with(|c| {
        c.google.calendar_enabled = true;
        c.google.meet_enabled = true;
        c.google.client_id = Some("test-client".into());
        c.google.client_secret = Some("test-secret".into());
        c.google.token_key = Some([7u8; 32]);
    })
    .await
    else {
        return;
    };
    f.start().await;
    let at = Utc::now() - Duration::hours(3);
    let live = f.series(T1, "online").await;
    f.enrol(live, &[St1, St2, St3]).await;
    let s = f.session(live, at, 1).await;
    for (w, joined) in [(St1, Some(at + Duration::minutes(10))), (St2, Some(at + Duration::seconds(601))), (St3, None)] {
        sqlx::query("UPDATE session_attendance SET joined_at = $3, attended = $4 WHERE session_id = $1 AND student_id = $2")
            .bind(s)
            .bind(f.id(w))
            .bind(joined)
            .bind(joined.is_some())
            .execute(&f.pool)
            .await
            .unwrap();
    }
    let r = f.get(&format!("/api/sessions/{s}/attendance-sheet"), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["kind"], json!("live"));
    assert_eq!(r.json["state"], json!("open"), "{}", r.text);
    assert_eq!(r.json["due"], json!(true));
    let proposed = |r: &Reply, w: Who| -> Value {
        r.json["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["student_id"] == json!(f.id(w)))
            .map(|x| x["proposed"].clone())
            .unwrap()
    };
    assert_eq!(proposed(&r, St1), json!("present"), "exactly 10 minutes");
    assert_eq!(proposed(&r, St2), json!("late"), "a second after");
    assert_eq!(proposed(&r, St3), json!("absent"));
    let stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_attendance WHERE session_id = $1 AND status IS NOT NULL")
        .bind(s)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(stored, 0, "a proposal is never stored");

    let meet = f.series_in_another_course(T1, "meet").await;
    f.enrol(meet, &[St1, St2]).await;
    let m = f.session(meet, at, 1).await;
    sqlx::query(
        "UPDATE session_attendance SET join_clicks = 2, joined_at = $2, attended = true, attendance_source = 'meet_click' \
         WHERE session_id = $1 AND student_id = $3",
    )
    .bind(m)
    .bind(at + Duration::minutes(40))
    .bind(f.id(St1))
    .execute(&f.pool)
    .await
    .unwrap();
    let r = f.get(&format!("/api/sessions/{m}/attendance-sheet"), T1).await;
    assert_eq!(r.json["kind"], json!("meet"), "{}", r.text);
    // AF-030 (plan 6.2): the Meet proposal follows the late limit too.
    assert_eq!(proposed(&r, St1), json!("late"), "first opening 40 minutes after the start");
    assert_eq!(proposed(&r, St2), json!("absent"));

    let hall = f.series_in_another_course(T1, "in_person").await;
    f.enrol(hall, &[St1]).await;
    let h = f.session(hall, at, 1).await;
    let r = f.get(&format!("/api/sessions/{h}/attendance-sheet"), T1).await;
    assert_eq!(r.json["kind"], json!("in_person"));
    assert_eq!(proposed(&r, St1), Value::Null, "حضوري: undecided");
}

/// «اعتماد الحضور» needs a status on every row; «لم تُعقد» needs a reason
/// and closes the حلقة; neither before it starts; a cancelled حلقة refuses.
#[tokio::test]
async fn t_confirm_needs_all_statuses_and_not_held() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T1, "in_person").await;
    f.enrol(room, &[St1, St2]).await;
    let s = f.session(room, Utc::now() - Duration::hours(2), 1).await;
    let url = format!("/api/sessions/{s}/attendance-sheet");
    let r = f.put(&url, json!({ "rows": f.rows(&[(St1, Some("present"))]), "confirm": true }), T1).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "attendance_incomplete");
    assert_eq!(r.json["students"], json!([f.id(St2)]));
    let st: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT attendance_confirmed_at FROM sessions WHERE id = $1")
        .bind(s)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert!(st.is_none(), "nothing confirmed, nothing written");
    let r = f.get(&url, T1).await;
    assert_eq!(r.json["rows"][0]["status"], Value::Null, "the refused write rolled back: {}", r.text);
    let r = f.put(&url, json!({ "rows": f.rows(&[(St1, Some("bogus"))]) }), T1).await;
    assert_eq!(code(&r), "invalid_status");
    let r = f
        .put(&url, json!({ "rows": f.rows(&[(St1, Some("present")), (St2, Some("excused"))]), "confirm": true }), T1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["state"], json!("confirmed"));
    let attended: Vec<(Uuid, bool, Option<String>)> =
        sqlx::query_as("SELECT student_id, attended, status FROM session_attendance WHERE session_id = $1")
            .bind(s)
            .fetch_all(&f.pool)
            .await
            .unwrap();
    for (sid, a, st) in attended {
        assert_eq!(a, sid == f.id(St1), "attended follows the status ({st:?})");
    }

    // «لم تُعقد».
    let n = f.session(room, Utc::now() - Duration::hours(30), 2).await;
    let url = format!("/api/sessions/{n}/attendance-sheet/not-held");
    let r = f.post(&url, json!({ "reason": "  " }), T1).await;
    assert_eq!(code(&r), "reason_required", "{}", r.text);
    let r = f.post(&url, json!({ "reason": "إجازة رسمية" }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["state"], json!("not_held"));
    assert_eq!(r.json["not_held_reason"], json!("إجازة رسمية"));
    // Not before the start.
    let future = f.session(room, Utc::now() + Duration::days(2), 3).await;
    let r = f.post(&format!("/api/sessions/{future}/attendance-sheet/not-held"), json!({ "reason": "x" }), T1).await;
    assert_eq!(code(&r), "attendance_too_early", "{}", r.text);
    // Cancelled.
    let c = f.session(room, Utc::now() - Duration::hours(50), 4).await;
    sqlx::query("UPDATE sessions SET status = 'cancelled' WHERE id = $1").bind(c).execute(&f.pool).await.unwrap();
    let r = f.put(&format!("/api/sessions/{c}/attendance-sheet"), json!({ "rows": [], "confirm": true }), T1).await;
    assert_eq!(code(&r), "session_cancelled", "{}", r.text);
    // A student sees her own row on the session page and never the sheet.
    let r = f.get(&format!("/api/sessions/{s}/attendance-sheet"), St1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let r = f.get(&format!("/api/sessions/{s}"), St2).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let rows = r.json["attendance"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["status"], json!("excused"));
}

/// D34: day 7 ok, day 8 the أميرة is refused (the sheet and the old route);
/// her مشرفة and the admin still may; the switch off refuses the مشرفة;
/// another مشرفة gets 404. Every change after confirmation writes an audit
/// row (who, from, to); changes before do not.
#[tokio::test]
async fn t_edit_window_supervisor_switch_and_audit() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T1, "online").await;
    f.enrol(room, &[St1, St2]).await;
    let s = f.session(room, Utc::now() - Duration::days(9), 1).await;
    let url = format!("/api/sessions/{s}/attendance-sheet");
    // Before confirmation: no audit row.
    let r = f.put(&url, json!({ "rows": f.rows(&[(St1, Some("present")), (St2, Some("absent"))]) }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let audits = |f: &Fx| {
        let pool = f.pool.clone();
        async move {
            sqlx::query_as::<_, (String, Value, Option<Uuid>)>(
                "SELECT action, details, actor_id FROM audit_log WHERE target_type = 'session' AND target_id = $1 ORDER BY id",
            )
            .bind(s)
            .fetch_all(&pool)
            .await
            .unwrap()
        }
    };
    assert!(audits(&f).await.is_empty());
    let r = f.put(&url, json!({ "rows": [], "confirm": true }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(audits(&f).await.is_empty(), "confirming is not a change");

    let today = Utc::now().with_timezone(&MUSCAT).date_naive();
    let backdate = |days: i64| {
        let pool = f.pool.clone();
        async move {
            let c: NaiveDate = today - Duration::days(days);
            let at = MUSCAT.from_local_datetime(&c.and_hms_opt(12, 0, 0).unwrap()).single().unwrap().with_timezone(&Utc);
            sqlx::query("UPDATE sessions SET attendance_confirmed_at = $2 WHERE id = $1")
                .bind(s)
                .bind(at)
                .execute(&pool)
                .await
                .unwrap();
        }
    };
    // Confirmed 7 days ago: today is day 7, still hers.
    backdate(7).await;
    let r = f.put(&url, json!({ "rows": f.rows(&[(St2, Some("excused"))]) }), T1).await;
    assert_eq!(r.status, StatusCode::OK, "day 7: {}", r.text);
    assert!(r.json["edit_until"].is_string());
    // 8 days ago: refused on every path.
    backdate(8).await;
    let r = f.put(&url, json!({ "rows": f.rows(&[(St2, Some("absent"))]) }), T1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "day 8: {}", r.text);
    assert_eq!(code(&r), "attendance_edit_window_closed");
    let r = f.post(&format!("{url}/not-held"), json!({ "reason": "x" }), T1).await;
    assert_eq!(code(&r), "attendance_edit_window_closed");
    let r = f
        .put(
            &format!("/api/sessions/{s}/attendance"),
            json!({ "attendance": [{ "student_id": f.id(St2), "attended": true }] }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "old route, day 8: {}", r.text);
    assert_eq!(code(&r), "attendance_edit_window_closed");
    let r = f.get(&url, T1).await;
    assert_eq!(r.json["can_edit"], json!(false));
    assert_eq!(r.json["refusal"], json!("attendance_edit_window_closed"));
    // Her مشرفة and the admin still may.
    let r = f.put(&url, json!({ "rows": f.rows(&[(St2, Some("late"))]) }), S1).await;
    assert_eq!(r.status, StatusCode::OK, "S1: {}", r.text);
    let r = f.put(&url, json!({ "rows": f.rows(&[(St1, Some("absent"))]) }), A).await;
    assert_eq!(r.status, StatusCode::OK, "A: {}", r.text);
    // Another مشرفة: not in scope.
    let r = f.put(&url, json!({ "rows": f.rows(&[(St1, Some("present"))]) }), S2).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "S2: {}", r.text);
    // Switch off: the مشرفة is refused (and may still look).
    f.switch("supervisor_edit_attendance", false).await;
    let r = f.put(&url, json!({ "rows": f.rows(&[(St1, Some("present"))]) }), S1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(code(&r), "permission_disabled");
    let r = f.get(&url, S1).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["refusal"], json!("permission_disabled"));
    // Not-held after confirmation: audited too.
    let r = f.post(&format!("{url}/not-held"), json!({ "reason": "عطل في القاعة" }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    let rows = audits(&f).await;
    let changed: Vec<(Value, Value, Option<Uuid>)> = rows
        .iter()
        .filter(|r| r.0 == "attendance_changed")
        .map(|r| (r.1["from"].clone(), r.1["to"].clone(), r.2))
        .collect();
    assert_eq!(
        changed,
        vec![
            (json!("absent"), json!("excused"), Some(f.id(T1))),
            (json!("excused"), json!("late"), Some(f.id(S1))),
            (json!("present"), json!("absent"), Some(f.id(A))),
        ]
    );
    let nh: Vec<&(String, Value, Option<Uuid>)> = rows.iter().filter(|r| r.0 == "attendance_not_held_changed").collect();
    assert_eq!(nh.len(), 1);
    assert_eq!(nh[0].1["to"], json!("عطل في القاعة"));
    assert_eq!(nh[0].1["from"], Value::Null);
}

// ---------------------------------------------------------------------------
// The reminder to the أميرة and the notice to the مشرفة (D32, D33, C4)
// ---------------------------------------------------------------------------

/// One e-mail exactly 60 minutes after the scheduled end, never a second;
/// none when confirmed before; the in-app entry at the end.
#[tokio::test]
async fn t_attendance_reminder_once_60_minutes_after_the_end() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T1, "online").await;
    f.enrol(room, &[St1]).await;
    let at = mct(2030, 5, 5, 20, 0); // ends 21:00
    let s = f.session(room, at, 18).await;
    f.run(mct(2030, 5, 5, 20, 59)).await;
    assert_eq!(f.in_app("attendance_due", T1).await, 0, "not due before the end");
    f.run(mct(2030, 5, 5, 21, 0)).await;
    assert_eq!(f.in_app("attendance_due", T1).await, 1, "in-app at the end");
    f.run(mct(2030, 5, 5, 21, 59)).await;
    assert_eq!(f.mails("attendance_reminder", T1).await, 0);
    f.run(mct(2030, 5, 5, 22, 0)).await;
    assert_eq!(f.mails("attendance_reminder", T1).await, 1);
    for (d, h) in [(5, 23), (6, 1), (6, 12), (7, 9)] {
        f.run(mct(2030, 5, d, h, 0)).await;
    }
    assert_eq!(f.mails("attendance_reminder", T1).await, 1, "never a second");
    assert_eq!(f.in_app("attendance_due", T1).await, 1);
    let (_, body) = f.last_mail("attendance_reminder", T1).await;
    assert!(body.contains(&format!("/sessions/{s}/attendance")), "{body}");
    assert!(body.contains("الحلقة 18"), "{body}");

    // Confirmed 30 minutes after the end: no e-mail ever, the entry is read.
    let s2 = f.session(room, mct(2030, 5, 12, 20, 0), 19).await;
    f.run(mct(2030, 5, 12, 21, 0)).await;
    f.confirm_all(s2, Status::Present, mct(2030, 5, 12, 21, 30)).await;
    for (d, h) in [(12, 22), (13, 8), (13, 9)] {
        f.run(mct(2030, 5, d, h, 0)).await;
    }
    assert_eq!(f.mails("attendance_reminder", T1).await, 1, "none for the confirmed one");
    let unread: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM in_app_notifications WHERE user_id = $1 AND kind = 'attendance_due' \
         AND payload->>'session_id' = $2 AND read_at IS NULL",
    )
    .bind(f.id(T1))
    .bind(s2.to_string())
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(unread, 0, "the entry is marked read when resolved");
}

/// A reminder still waiting in the queue when the sheet is confirmed is
/// dropped ("confirming at any point stops what has not been sent").
#[tokio::test]
async fn t_queued_reminder_dropped_on_confirmation() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T2, "online").await;
    f.enrol(room, &[St1]).await;
    let s = f.session(room, mct(2030, 5, 19, 20, 0), 20).await;
    f.run(mct(2030, 5, 19, 22, 0)).await;
    let status = || {
        let pool = f.pool.clone();
        let t2 = f.id(T2);
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT status FROM notifications WHERE template_key = 'attendance_reminder' AND recipient_user_id = $1",
            )
            .bind(t2)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(status().await, "queued");
    f.confirm_all(s, Status::Absent, mct(2030, 5, 19, 22, 5)).await;
    assert_eq!(status().await, "dropped");
}

/// At 08:00 (Muscat) on the day after: one e-mail to the مشرفة listing her
/// أميرات' open حلقات; never again for them; nothing for one confirmed
/// before 08:00; the next day's notice lists the older open one beneath.
#[tokio::test]
async fn t_notice_at_0800_the_next_day_once() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let r1 = f.series(T1, "online").await;
    let r2 = f.series(T2, "in_person").await;
    let r3 = f.series(T2, "online").await;
    f.enrol(r1, &[St1]).await;
    f.enrol(r2, &[St2]).await;
    f.enrol(r3, &[St3]).await;
    // Monday 2030-05-06.
    let a = f.session(r1, mct(2030, 5, 6, 20, 0), 18).await;
    let b = f.session(r2, mct(2030, 5, 6, 16, 0), 18).await;
    let c = f.session(r3, mct(2030, 5, 6, 18, 0), 18).await;
    f.run(mct(2030, 5, 6, 23, 0)).await;
    // c confirmed before 08:00 on Tuesday.
    f.confirm_all(c, Status::Present, mct(2030, 5, 7, 7, 30)).await;
    f.run(mct(2030, 5, 7, 7, 59)).await;
    assert_eq!(f.mails("attendance_notice", S1).await, 0, "not before 08:00");
    let (x, y) = tokio::join!(
        maqraa::notifications::run_jobs(&f.pool, &f.cfg, mct(2030, 5, 7, 8, 0)),
        maqraa::notifications::run_jobs(&f.pool, &f.cfg, mct(2030, 5, 7, 8, 0))
    );
    x.unwrap();
    y.unwrap();
    f.run(mct(2030, 5, 7, 8, 10)).await;
    f.run(mct(2030, 5, 7, 14, 0)).await;
    assert_eq!(f.mails("attendance_notice", S1).await, 1, "one e-mail");
    let (subject, body) = f.last_mail("attendance_notice", S1).await;
    assert!(subject.contains('٢'), "two حلقات: {subject}");
    let rooms: Vec<String> = sqlx::query_scalar("SELECT name FROM rooms WHERE id = ANY($1) ORDER BY name")
        .bind(vec![r1, r2, r3])
        .fetch_all(&f.pool)
        .await
        .unwrap();
    let name = |id: Uuid| {
        let pool = f.pool.clone();
        async move { sqlx::query_scalar::<_, String>("SELECT name FROM rooms WHERE id = $1").bind(id).fetch_one(&pool).await.unwrap() }
    };
    assert!(body.contains(&name(r1).await) && body.contains(&name(r2).await), "{body} {rooms:?}");
    assert!(!body.contains(&name(r3).await), "confirmed before 08:00: {body}");
    assert_eq!(f.in_app("attendance_notice", S1).await, 2);
    assert_eq!(f.mails("attendance_notice", A).await, 0, "her أميرات go to her, not the admins");
    // The أميرة's banner says her مشرفة was told.
    let told: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM reminder_claims WHERE claim_key IN ($1, $2)",
    )
    .bind(format!("attendance_notice:{a}"))
    .bind(format!("attendance_notice:{b}"))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(told, 2);
    // Wednesday: a new open one (Tuesday's) is listed, the two old ones beneath.
    let d = f.session(r1, mct(2030, 5, 7, 20, 0), 19).await;
    f.run(mct(2030, 5, 8, 8, 0)).await;
    assert_eq!(f.mails("attendance_notice", S1).await, 2);
    let (_, body) = f.last_mail("attendance_notice", S1).await;
    let older_at = body.find("أيام سابقة").expect("older heading");
    let first_r1 = body.find(&name(r1).await).unwrap();
    assert!(first_r1 < older_at, "the new one first: {body}");
    assert!(body[older_at..].contains(&name(r2).await), "older beneath: {body}");
    // Thursday: nothing new, no e-mail.
    f.run(mct(2030, 5, 9, 8, 0)).await;
    assert_eq!(f.mails("attendance_notice", S1).await, 2, "nothing after");
    let _ = d;
}

/// No مشرفة, or a مشرفة's own حلقة: the admins are told (each once).
#[tokio::test]
async fn t_notice_to_the_admins() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let r3 = f.series(T3, "online").await;
    let rs = f.series(S1, "online").await;
    f.enrol(r3, &[St1]).await;
    f.enrol(rs, &[St2]).await;
    let s3 = f.session(r3, mct(2030, 5, 13, 20, 0), 19).await;
    let ss = f.session(rs, mct(2030, 5, 13, 18, 0), 19).await;
    f.run(mct(2030, 5, 14, 8, 0)).await;
    f.run(mct(2030, 5, 14, 9, 0)).await;
    for w in [A, A2] {
        assert_eq!(f.mails("attendance_notice", w).await, 1, "{w:?}");
        assert_eq!(f.in_app("attendance_notice", w).await, 2, "{w:?}");
    }
    assert_eq!(f.mails("attendance_notice", S1).await, 0, "her own حلقة goes to the admins");
    // The sheets and the banners say who was told: the admins here, her
    // مشرفة for an أميرة who has one.
    for (s, w) in [(s3, T3), (ss, S1)] {
        let r = f.get(&format!("/api/sessions/{s}/attendance-sheet"), w).await;
        assert_eq!(r.json["notice_to"], json!("admins"), "{}", r.text);
    }
    // The banner reads the real clock: a حلقة that ended three hours ago.
    let past = f.session(r3, Utc::now() - Duration::hours(4), 20).await;
    let r = f.get("/api/me/teaching-reminders", T3).await;
    assert_eq!(r.json["open_attendance"][0]["session_id"], json!(past), "{}", r.text);
    assert_eq!(r.json["open_attendance"][0]["notice_to"], json!("admins"), "{}", r.text);
    let r1 = f.series(T1, "online").await;
    f.enrol(r1, &[St3]).await;
    let s1 = f.session(r1, mct(2030, 5, 13, 20, 0), 19).await;
    let r = f.get(&format!("/api/sessions/{s1}/attendance-sheet"), T1).await;
    assert_eq!(r.json["notice_to"], json!("supervisor"), "{}", r.text);
}

/// A حلقة at 23:30 ends after midnight: the reminder an hour after the end,
/// the notice at 08:00 the next morning (counted from the حلقة's date).
#[tokio::test]
async fn t_halqa_at_2330_crossing_midnight() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T1, "online").await;
    f.enrol(room, &[St1]).await;
    f.session(room, mct(2030, 5, 20, 23, 30), 21).await; // Monday 23:30, ends Tuesday 00:30
    f.run(mct(2030, 5, 21, 1, 29)).await;
    assert_eq!(f.mails("attendance_reminder", T1).await, 0);
    f.run(mct(2030, 5, 21, 1, 30)).await;
    assert_eq!(f.mails("attendance_reminder", T1).await, 1);
    f.run(mct(2030, 5, 21, 7, 59)).await;
    assert_eq!(f.mails("attendance_notice", S1).await, 0);
    f.run(mct(2030, 5, 21, 8, 0)).await;
    assert_eq!(f.mails("attendance_notice", S1).await, 1, "Tuesday 08:00, not Wednesday");
}

/// A Saturday حلقة is told on Sunday 08:00 (the Omani week starts on
/// Sunday; nothing waits for Monday); a title stage falls on Saturday.
#[tokio::test]
async fn t_saturday_sunday_week_boundary() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T2, "online").await;
    f.enrol(room, &[St1]).await;
    let sat = mct(2030, 5, 25, 20, 0);
    assert_eq!(sat.with_timezone(&MUSCAT).format("%a").to_string(), "Sat");
    f.session(room, sat, 22).await;
    f.run(mct(2030, 5, 26, 7, 59)).await;
    assert_eq!(f.mails("attendance_notice", S1).await, 0);
    f.run(mct(2030, 5, 26, 8, 0)).await;
    assert_eq!(f.mails("attendance_notice", S1).await, 1, "Sunday 08:00");
    // A Sunday حلقة's stage 1 is on Saturday.
    let sun = f.session(room, mct(2030, 6, 2, 18, 0), 23).await;
    f.run(mct(2030, 6, 1, 9, 0)).await;
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reminder_claims WHERE claim_key = $1")
        .bind(format!("title:{sun}:1"))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

/// Cancelled حلقات and series without students are never due: no in-app
/// entry, no e-mail, not on the lists.
#[tokio::test]
async fn t_cancelled_and_empty_series_never_due() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let full = f.series(T1, "online").await;
    let empty = f.series(T1, "online").await;
    f.enrol(full, &[St1]).await;
    let c = f.session(full, mct(2030, 6, 3, 20, 0), 22).await;
    sqlx::query("UPDATE sessions SET status = 'cancelled' WHERE id = $1").bind(c).execute(&f.pool).await.unwrap();
    f.session(empty, mct(2030, 6, 3, 18, 0), 22).await;
    for (d, h) in [(3, 22), (4, 8), (5, 8)] {
        f.run(mct(2030, 6, d, h, 0)).await;
    }
    assert_eq!(f.in_app("attendance_due", T1).await, 0);
    assert_eq!(f.mails("attendance_reminder", T1).await, 0);
    assert_eq!(f.mails("attendance_notice", S1).await, 0);
    // The lists (real clock): past ones of both kinds are not open.
    let pc = f.session(full, Utc::now() - Duration::days(3), 23).await;
    sqlx::query("UPDATE sessions SET status = 'cancelled' WHERE id = $1").bind(pc).execute(&f.pool).await.unwrap();
    f.session(empty, Utc::now() - Duration::days(3), 23).await;
    let r = f.get("/api/attendance/open", A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["items"], json!([]), "{}", r.text);
}

/// A late join or a Meet press after the sheet was taken changes nothing;
/// a late student is never put on an ended حلقة's sheet; a taken sheet keeps
/// the row of a student who leaves the series; deleting the حلقة still
/// removes its rows.
#[tokio::test]
async fn t_triggers_protect_taken_sheets() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T1, "online").await;
    f.enrol(room, &[St1, St2]).await;
    let s = f.session(room, Utc::now() - Duration::hours(5), 1).await;
    f.confirm_all(s, Status::Absent, Utc::now()).await;
    // The live room's and Meet's writers (same statements).
    sqlx::query(
        "UPDATE session_attendance SET attended = true, joined_at = COALESCE(joined_at, NOW()), \
         attendance_source = COALESCE(attendance_source, 'livekit') WHERE session_id = $1 AND student_id = $2",
    )
    .bind(s)
    .bind(f.id(St1))
    .execute(&f.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended, joined_at, join_clicks, attendance_source) \
         VALUES ($1, $2, true, now(), 1, 'meet_click') \
         ON CONFLICT (session_id, student_id) DO UPDATE SET attended = true, join_clicks = session_attendance.join_clicks + 1",
    )
    .bind(s)
    .bind(f.id(St2))
    .execute(&f.pool)
    .await
    .unwrap();
    let rows: Vec<(bool, Option<String>)> =
        sqlx::query_as("SELECT attended, status FROM session_attendance WHERE session_id = $1")
            .bind(s)
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert!(rows.iter().all(|(a, st)| !a && st.as_deref() == Some("absent")), "{rows:?}");
    // A student joining the series later: no row on the ended حلقة.
    f.enrol(room, &[St3]).await;
    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended) \
         SELECT s.id, $1, false FROM sessions s WHERE s.room_id = $2 AND s.status = 'scheduled'::session_status \
         ON CONFLICT (session_id, student_id) DO NOTHING",
    )
    .bind(f.id(St3))
    .bind(room)
    .execute(&f.pool)
    .await
    .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_attendance WHERE session_id = $1")
        .bind(s)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(n, 2);
    // St1 leaves the series (the removal's statement): her taken row stays.
    sqlx::query(
        "DELETE FROM session_attendance sa USING sessions s WHERE sa.session_id = s.id \
         AND sa.student_id = $1 AND s.room_id = $2 AND s.status = 'scheduled'::session_status",
    )
    .bind(f.id(St1))
    .bind(room)
    .execute(&f.pool)
    .await
    .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_attendance WHERE session_id = $1")
        .bind(s)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(n, 2, "a taken sheet keeps her row");
    // Deleting the حلقة (a cascade) removes them.
    sqlx::query("DELETE FROM sessions WHERE id = $1").bind(s).execute(&f.pool).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_attendance WHERE session_id = $1")
        .bind(s)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

/// Migration 077 maps today's rows once (excused before present), and a
/// second run leaves an undecided row with a join undecided.
#[tokio::test]
async fn t_migration_077_maps_once() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.free_room(T3).await;
    let s: Uuid = sqlx::query_scalar("INSERT INTO sessions (room_id, scheduled_at) VALUES ($1, NOW() - interval '3 days') RETURNING id")
        .bind(room)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let cases = [(St1, true, Some("excused")), (St2, true, Some("late")), (St3, true, None), (St4, false, None)];
    for (w, attended, note) in cases {
        sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended, attendance_note) VALUES ($1, $2, $3, $4)")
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
    sqlx::raw_sql(file).execute(&mut *tx).await.unwrap();
    let read = |rows: Vec<(Uuid, bool, Option<String>)>, w: Who| {
        rows.into_iter().find(|r| r.0 == f.id(w)).map(|r| (r.1, r.2)).unwrap()
    };
    let q = "SELECT student_id, attended, status FROM session_attendance WHERE session_id = $1";
    let rows: Vec<(Uuid, bool, Option<String>)> = sqlx::query_as(q).bind(s).fetch_all(&mut *tx).await.unwrap();
    assert_eq!(read(rows.clone(), St1), (false, Some("excused".into())), "excused first, attended false");
    assert_eq!(read(rows.clone(), St2), (true, Some("late".into())));
    assert_eq!(read(rows.clone(), St3), (true, Some("present".into())));
    assert_eq!(read(rows, St4), (false, None));
    // A join after the mapping (status NULL, attended true), then the file again.
    sqlx::query("UPDATE session_attendance SET status = NULL, attended = true WHERE session_id = $1 AND student_id = $2")
        .bind(s)
        .bind(f.id(St4))
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::raw_sql(file).execute(&mut *tx).await.unwrap();
    let rows: Vec<(Uuid, bool, Option<String>)> = sqlx::query_as(q).bind(s).fetch_all(&mut *tx).await.unwrap();
    assert_eq!(read(rows, St4), (true, None), "a re-run maps nothing");
    tx.rollback().await.unwrap();
}

// ---------------------------------------------------------------------------
// Lists (D35), banners, in-app list
// ---------------------------------------------------------------------------

/// «حضور لم يؤخذ»: her أميرات for the مشرفة, everyone for the admin, refused
/// to a teacher; the overview counts on time / late / open / not held, the
/// series rate and three unexcused absences in a row.
#[tokio::test]
async fn t_open_list_and_overview() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let r1 = f.series(T1, "online").await;
    let r3 = f.series(T3, "online").await;
    f.enrol(r1, &[St1, St2]).await;
    f.enrol(r3, &[St3]).await;
    let now = Utc::now();
    let mut s1 = Vec::new();
    for i in 0..6 {
        s1.push(f.session(r1, now - Duration::days(30 - i * 5), (i + 1) as i32).await);
    }
    let open3 = f.session(r3, now - Duration::days(2), 1).await;
    // r1: four confirmed (St1 absent in the last three), one not held, one open.
    let marks = [
        (Status::Present, Status::Present),
        (Status::Absent, Status::Late),
        (Status::Absent, Status::Excused),
        (Status::Absent, Status::Present),
    ];
    for (i, (a, b)) in marks.iter().enumerate() {
        let changes = vec![(f.id(St1), Some(*a)), (f.id(St2), Some(*b))];
        f.write(s1[i], A, Editor::Admin, Write::Statuses { changes, notes: None, confirm: true }, now)
            .await
            .unwrap();
    }
    f.write(s1[4], A, Editor::Admin, Write::NotHeld { reason: "مطر".into() }, now).await.unwrap();
    // The first one confirmed on its day (before the next 08:00), the others late (now).
    let on_day = sqlx::query_scalar::<_, DateTime<Utc>>("SELECT scheduled_at FROM sessions WHERE id = $1")
        .bind(s1[0])
        .fetch_one(&f.pool)
        .await
        .unwrap()
        + Duration::hours(2);
    sqlx::query("UPDATE sessions SET attendance_confirmed_at = $2 WHERE id = $1")
        .bind(s1[0])
        .bind(on_day)
        .execute(&f.pool)
        .await
        .unwrap();

    let r = f.get("/api/attendance/open", S1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let ids: Vec<Value> = r.json["items"].as_array().unwrap().iter().map(|x| x["session_id"].clone()).collect();
    assert_eq!(ids, vec![json!(s1[5])], "her أميرات only: {}", r.text);
    let r = f.get("/api/attendance/open", A).await;
    let ids: Vec<Value> = r.json["items"].as_array().unwrap().iter().map(|x| x["session_id"].clone()).collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&json!(open3)));
    let r = f.get("/api/attendance/open", T1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(f.get("/api/attendance/open", S2).await.json["items"], json!([]));

    let r = f.get(&format!("/api/attendance/overview?course_id={}", f.course), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let t1 = r.json["teachers"].as_array().unwrap().iter().find(|t| t["teacher_id"] == json!(f.id(T1))).unwrap().clone();
    assert_eq!(
        (t1["on_time"].clone(), t1["late"].clone(), t1["open"].clone(), t1["not_held"].clone()),
        (json!(1), json!(3), json!(1), json!(1)),
        "{t1}"
    );
    let series1 = r.json["series"].as_array().unwrap().iter().find(|s| s["room_id"] == json!(r1)).unwrap().clone();
    // St1: P A A A; St2: P L E P → attended 1 + 3 = 4 of 7 counted (excused left out).
    assert_eq!((series1["attended"].clone(), series1["counted"].clone()), (json!(4), json!(7)), "{series1}");
    let absent: Vec<Value> = r.json["absences"].as_array().unwrap().iter().map(|a| a["student_id"].clone()).collect();
    assert_eq!(absent, vec![json!(f.id(St1))]);
    // The supervisor's overview has her أميرات only.
    let r = f.get(&format!("/api/attendance/overview?course_id={}", f.course), S1).await;
    assert!(r.json["teachers"].as_array().unwrap().iter().all(|t| t["teacher_id"] != json!(f.id(T3))));
}

/// The أميرة's banners: untitled حلقات of the next 7 days, her open sheets
/// and whether her مشرفة was told.
#[tokio::test]
async fn t_teaching_reminders_banner() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T1, "online").await;
    f.enrol(room, &[St1]).await;
    let soon = f.session(room, Utc::now() + Duration::days(3), 5).await;
    f.session(room, Utc::now() + Duration::days(9), 6).await;
    let open = f.session(room, Utc::now() - Duration::days(2), 4).await;
    sqlx::query(
        "INSERT INTO reminder_claims (claim_key, kind, session_id) VALUES ($1, 'attendance_notice', $2)",
    )
    .bind(format!("attendance_notice:{open}"))
    .bind(open)
    .execute(&f.pool)
    .await
    .unwrap();
    let r = f.get("/api/me/teaching-reminders", T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let untitled: Vec<Value> = r.json["untitled"].as_array().unwrap().iter().map(|x| x["session_id"].clone()).collect();
    assert_eq!(untitled, vec![json!(soon)]);
    assert_eq!(r.json["open_attendance"][0]["session_id"], json!(open));
    // Fix pass 1 (finding 1): a claim alone is not «told»; the notice e-mail
    // must have been sent.
    assert!(r.json["open_attendance"][0]["supervisor_told_at"].is_null(), "{}", r.text);
    sqlx::query(
        "WITH n AS (INSERT INTO notifications (template_key, locale, recipient_email, subject, body_html, body_text, \
         status, sent_at) VALUES ('attendance_notice', 'ar', 'sup@example.com', 's', 'h', 't', 'sent', now()) RETURNING id) \
         UPDATE reminder_claims SET notification_id = (SELECT id FROM n) WHERE claim_key = $1",
    )
    .bind(format!("attendance_notice:{open}"))
    .execute(&f.pool)
    .await
    .unwrap();
    let r = f.get("/api/me/teaching-reminders", T1).await;
    assert!(r.json["open_attendance"][0]["supervisor_told_at"].is_string(), "{}", r.text);
    let r = f.get("/api/me/teaching-reminders", St1).await;
    assert_eq!(r.json, json!({ "untitled": [], "open_attendance": [] }));
}

/// The in-app list: the jobs write entries; unread count; mark one read
/// (not another user's); mark all read.
#[tokio::test]
async fn t_in_app_list() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    sqlx::query("DELETE FROM in_app_notifications WHERE user_id = $1").bind(f.id(T2)).execute(&f.pool).await.unwrap();
    let room = f.series(T2, "online").await;
    f.enrol(room, &[St1]).await;
    f.session(room, mct(2030, 6, 10, 20, 0), 24).await;
    f.session(room, mct(2030, 6, 17, 20, 0), 25).await;
    f.run(mct(2030, 6, 10, 21, 0)).await; // due + title stage 7 of the 17th
    let r = f.get("/api/me/notifications", T2).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["unread"], json!(2), "{}", r.text);
    let kinds: Vec<Value> = r.json["items"].as_array().unwrap().iter().map(|x| x["kind"].clone()).collect();
    assert!(kinds.contains(&json!("attendance_due")) && kinds.contains(&json!("title_reminder")), "{kinds:?}");
    let first = r.json["items"][0]["id"].as_str().unwrap().to_string();
    let r = f.post(&format!("/api/me/notifications/{first}/read"), json!({}), T1).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "not hers");
    let r = f.post(&format!("/api/me/notifications/{first}/read"), json!({}), T2).await;
    assert_eq!(r.json["unread"], json!(1));
    let r = f.get("/api/me/notifications/unread", T2).await;
    assert_eq!(r.json["unread"], json!(1));
    f.post("/api/me/notifications/read-all", json!({}), T2).await;
    assert_eq!(f.get("/api/me/notifications/unread", T2).await.json["unread"], json!(0));
}

// ---------------------------------------------------------------------------
// Certificates (D36)
// ---------------------------------------------------------------------------

/// The attendance certificate of a course series counts confirmed حلقات
/// only (present and late attended; excused and «لم تُعقد» left out) against
/// the مقرر's 75%, and is refused while any حلقة is open.
#[tokio::test]
async fn t_certificate_counts_confirmed_halaqat() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let room = f.series(T1, "online").await;
    f.enrol(room, &[St1, St2]).await;
    let now = Utc::now();
    let mut s = Vec::new();
    for i in 0..6 {
        s.push(f.session(room, now - Duration::days(40 - i * 5), (i + 1) as i32).await);
    }
    // St1: P L E P, then A → 3 of 4 = 75%; St2: A A P P, then E → 2 of 4 = 50%.
    let marks = [
        (Status::Present, Status::Absent),
        (Status::Late, Status::Absent),
        (Status::Excused, Status::Present),
        (Status::Present, Status::Present),
    ];
    for (i, (a, b)) in marks.iter().enumerate() {
        let changes = vec![(f.id(St1), Some(*a)), (f.id(St2), Some(*b))];
        f.write(s[i], A, Editor::Admin, Write::Statuses { changes, notes: None, confirm: true }, now)
            .await
            .unwrap();
    }
    f.write(s[4], A, Editor::Admin, Write::NotHeld { reason: "عطلة".into() }, now).await.unwrap();
    // s[5] still open.
    let t = f
        .post(
            "/api/certificate-templates/from-starter",
            json!({ "starter": "classic", "name": "حضور", "kind": "attendance" }),
            A,
        )
        .await;
    assert_eq!(t.status, StatusCode::CREATED, "{}", t.text);
    let tid = t.json["id"].as_str().unwrap().to_string();
    let p = f.post(&format!("/api/certificate-templates/{tid}/publish"), json!({}), A).await;
    assert_eq!(p.status, StatusCode::OK, "{}", p.text);
    let today = Utc::now().with_timezone(&MUSCAT).date_naive();
    let (y, m, d) = maqraa::certificates::hijri::gregorian_to_hijri(today);
    let body = |students: &[Who]| {
        json!({
            "template_id": tid, "room_id": room, "issued_on": today, "hijri": { "y": y, "m": m, "d": d },
            "achievement": "حضور مقرر سورة مريم",
            "students": students.iter().map(|w| json!({ "id": f.id(*w) })).collect::<Vec<_>>(),
        })
    };
    let r = f.post("/api/certificates", body(&[St1]), A).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "attendance_open");
    assert_eq!(r.json["sessions"][0]["id"], json!(s[5]));
    // The candidates show each share.
    let c = f.get(&format!("/api/certificates/issue-candidates?template_id={tid}&room_id={room}"), A).await;
    assert_eq!(c.status, StatusCode::OK, "{}", c.text);
    let st1 = c.json.as_array().unwrap().iter().find(|x| x["id"] == json!(f.id(St1))).unwrap().clone();
    // Before the last one: P L E P (the excused one left out, «لم تُعقد» too).
    assert_eq!(st1["attendance"]["attended"], json!(3));
    assert_eq!(st1["attendance"]["counted"], json!(3));
    assert_eq!(st1["attendance"]["percent"], json!(100));
    assert_eq!(st1["attendance"]["required"], json!(75));
    assert_eq!(st1["attendance"]["open_sessions"], json!(1));
    // AF-024 phase E: and which one, for the links on the issue screen.
    assert_eq!(st1["attendance"]["open_list"][0]["id"], json!(s[5]));
    // The last one taken: St1 at exactly 75% passes, St2 at 50% is refused.
    let changes = vec![(f.id(St1), Some(Status::Absent)), (f.id(St2), Some(Status::Excused))];
    f.write(s[5], A, Editor::Admin, Write::Statuses { changes, notes: None, confirm: true }, now).await.unwrap();
    let r = f.post("/api/certificates", body(&[St1, St2]), A).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "attendance_below_required");
    assert_eq!(r.json["students"][0]["id"], json!(f.id(St2)));
    assert_eq!(r.json["students"][0]["percent"], json!(50));
    let r = f.post("/api/certificates", body(&[St1]), A).await;
    assert!(r.status.is_success(), "{}", r.text);
}

/// Before phase D a join set `attended` whatever the teacher had saved.
/// A status saved on a sheet nobody has resolved (a free room's old sheet,
/// or an open course sheet) still gives way to a later join: the row goes
/// back to undecided and the sheet proposes again. A resolved sheet keeps
/// what was taken (`t_triggers_protect_taken_sheets`).
#[tokio::test]
async fn t_join_after_an_unconfirmed_save_wins() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::new().await else { return };
    f.start().await;
    let join_live = "UPDATE session_attendance SET attended = true, joined_at = COALESCE(joined_at, NOW()), \
         attendance_source = COALESCE(attendance_source, 'livekit') WHERE session_id = $1 AND student_id = $2";
    let join_meet = "INSERT INTO session_attendance (session_id, student_id, attended, joined_at, join_clicks, attendance_source) \
         VALUES ($1, $2, true, now(), 1, 'meet_click') \
         ON CONFLICT (session_id, student_id) DO UPDATE SET attended = true, \
         joined_at = COALESCE(session_attendance.joined_at, now()), \
         join_clicks = session_attendance.join_clicks + 1, attendance_source = 'meet_click'";
    let row = |s: Uuid, st: Uuid| {
        let pool = f.pool.clone();
        async move {
            sqlx::query_as::<_, (bool, Option<String>, Option<Uuid>)>(
                "SELECT attended, status, marked_by FROM session_attendance WHERE session_id = $1 AND student_id = $2",
            )
            .bind(s)
            .bind(st)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };

    // A free room: the old sheet saved before the حلقة (St1 unticked → absent,
    // St2 excused), then both join.
    let free = f.free_room(T1).await;
    f.enrol(free, &[St1, St2]).await;
    let s = f.session(free, Utc::now() + Duration::minutes(10), 1).await;
    let changes = vec![(f.id(St1), Some(Status::Absent)), (f.id(St2), Some(Status::Excused))];
    f.write(s, T1, Editor::Owner, Write::Statuses { changes, notes: None, confirm: false }, Utc::now())
        .await
        .unwrap();
    assert_eq!(row(s, f.id(St1)).await.1.as_deref(), Some("absent"));
    sqlx::query(join_live).bind(s).bind(f.id(St1)).execute(&f.pool).await.unwrap();
    sqlx::query(join_meet).bind(s).bind(f.id(St2)).execute(&f.pool).await.unwrap();
    assert_eq!(row(s, f.id(St1)).await, (true, None, None), "the join wins on an unresolved sheet");
    assert_eq!(row(s, f.id(St2)).await, (true, None, None));

    // An open course sheet saved but not confirmed: the same.
    let room = f.series(T1, "online").await;
    f.enrol(room, &[St3]).await;
    let c = f.session(room, Utc::now() - Duration::minutes(20), 1).await;
    let changes = vec![(f.id(St3), Some(Status::Absent))];
    f.write(c, T1, Editor::Owner, Write::Statuses { changes, notes: None, confirm: false }, Utc::now())
        .await
        .unwrap();
    sqlx::query(join_live).bind(c).bind(f.id(St3)).execute(&f.pool).await.unwrap();
    assert_eq!(row(c, f.id(St3)).await, (true, None, None));
    // A status saved after the join stays, and a second join leaves it.
    let changes = vec![(f.id(St3), Some(Status::Excused))];
    f.write(c, T1, Editor::Owner, Write::Statuses { changes, notes: None, confirm: false }, Utc::now())
        .await
        .unwrap();
    sqlx::query(join_live).bind(c).bind(f.id(St3)).execute(&f.pool).await.unwrap();
    let (attended, status, _) = row(c, f.id(St3)).await;
    assert_eq!((attended, status.as_deref()), (false, Some("excused")), "no new evidence, nothing changes");
}

/// E-mail off: the jobs write the in-app entries but queue no e-mail and
/// claim no e-mail stage, so nothing is burnt for the day it is turned on.
#[tokio::test]
async fn t_email_off_in_app_only() {
    let _g = lock().lock().await;
    let Some(mut f) = Fx::with(|c| c.notifications_enabled = false).await else { return };
    f.start().await;
    let room = f.series(T1, "online").await;
    f.enrol(room, &[St1]).await;
    // Monday 2030-05-06 20:00 Muscat, untitled; a free room's حلقة the same evening.
    let s = f.session(room, mct(2030, 5, 6, 20, 0), 5).await;
    let free = f.free_room(T2).await;
    f.enrol(free, &[St2]).await;
    let _ = f.session(free, mct(2030, 5, 6, 20, 0), 1).await;
    for at in [
        mct(2030, 4, 29, 9, 0), // title stage 7
        mct(2030, 5, 5, 20, 0), // 24 h before
        mct(2030, 5, 6, 19, 0), // 1 h before
        mct(2030, 5, 6, 22, 0), // 60 minutes after the end
        mct(2030, 5, 7, 8, 0),  // the مشرفة notice
    ] {
        f.run(at).await;
    }
    let mails: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE recipient_user_id = ANY($1)",
    )
    .bind(ALL.iter().map(|w| f.id(*w)).collect::<Vec<_>>())
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(mails, 0, "no e-mail queued");
    // Fix pass 1 (finding 17): the in-app title entries claim their own
    // stages (`title_app:`); no e-mail stage is claimed.
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT claim_key FROM reminder_claims WHERE session_id = $1 OR user_id = ANY($2) ORDER BY 1",
    )
    .bind(s)
    .bind(ALL.iter().map(|w| f.id(*w)).collect::<Vec<_>>())
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert!(keys.iter().all(|k| k.starts_with("title_app:")), "no e-mail stage claimed: {keys:?}");
    let logged: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM session_reminder_log l JOIN sessions x ON x.id = l.session_id WHERE x.room_id = ANY($1)",
    )
    .bind(vec![room, free])
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(logged, 0, "the old reminders did not run");
    // One title entry a day on the stage days the clock passed (7, 1, 0).
    assert_eq!(f.in_app("title_reminder", T1).await, 3);
    assert_eq!(f.in_app("attendance_due", T1).await, 1);
    assert_eq!(f.in_app("attendance_notice", S1).await, 1);
}
