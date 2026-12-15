// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-036 (plan section 13; build notes 1.2, 1.4 "AF-036", 1.6): two
//! reminders before every online حلقة, the night rule, claims keyed by the
//! start, moved/cancelled/switched حلقات, late seats, the opt-out, حضوري
//! unchanged, no Meet address anywhere, the budget (B first), the forecast,
//! the month's count, and the settings.
//!
//! The jobs run on a moved clock in 2040-2042 (Muscat), far from every other
//! test's حلقات. The settings, the day counts and the jobs are global: one
//! lock, and [`clean`] removes what an earlier run of this file left (rooms
//! named `AF036 …`, their claims and the days it uses). Needs
//! `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;
use maqraa::notifications::reminders;

const PW: &str = "long-enough-password";
const MEET: &str = "https://meet.google.com/abc-defg-hij";
const MUSCAT: chrono_tz::Tz = chrono_tz::Asia::Muscat;

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Muscat wall clock → UTC.
fn mct(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
    MUSCAT
        .with_ymd_and_hms(y, m, d, h, min, 0)
        .single()
        .unwrap()
        .with_timezone(&Utc)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    A,
    Ps,
    S,
    T1,
    T2,
    St1,
    St2,
    St3,
}
use Who::*;

const ALL: [Who; 8] = [A, Ps, S, T1, T2, St1, St2, St3];

fn role(w: Who) -> &'static str {
    match w {
        A => "admin",
        Ps => "platform_staff",
        S => "supervisor",
        T1 | T2 => "teacher",
        St1 | St2 | St3 => "student",
    }
}

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM rooms WHERE name LIKE 'AF036 %'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM courses WHERE name_ar LIKE 'AF036 %'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "DELETE FROM reminder_claims WHERE kind IN ('reminder_forecast', 'reminder_b_off') AND for_date >= '2040-01-01'",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM email_daily_counts WHERE day >= '2040-01-01'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM app_settings WHERE starts_with(key, 'reminder_')")
        .execute(pool)
        .await
        .unwrap();
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    ids: HashMap<Who, Uuid>,
}

impl Fx {
    async fn new() -> Option<Fx> {
        Self::with(|_| {}).await
    }

    async fn with(tweak: impl FnOnce(&mut maqraa::config::AppConfig)) -> Option<Fx> {
        let pool = test_pool().await?;
        clean(&pool).await;
        let mut cfg = default_config();
        cfg.notifications_enabled = true;
        cfg.public_base_url = "https://afifa.example".into();
        tweak(&mut cfg);
        let app = app(state(pool.clone(), cfg.clone()));
        let mut ids = HashMap::new();
        for w in ALL {
            let (id, _) = insert_password_user(&pool, role(w), PW).await;
            sqlx::query("UPDATE users SET email_verified_at = NOW(), name = $2, preferred_language = 'ar' WHERE id = $1")
                .bind(id)
                .bind(format!("{w:?}"))
                .execute(&pool)
                .await
                .unwrap();
            ids.insert(w, id);
        }
        Some(Fx {
            pool,
            cfg,
            app,
            ids,
        })
    }

    fn id(&self, w: Who) -> Uuid {
        self.ids[&w]
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, w: Who) -> Reply {
        let token =
            maqraa::auth::jwt::create_token(self.id(w), role(w), &self.cfg.jwt_secret).unwrap();
        let bearer = format!("Bearer {token}");
        call(
            &self.app,
            method,
            uri,
            body,
            &[("authorization", &bearer), ("x-real-ip", "10.36.0.1")],
        )
        .await
    }

    /// A free online series of `teacher` with approved seats for `students`.
    async fn free(&self, teacher: Who, students: &[Who]) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, delivery_mode, venue, timezone) \
             VALUES ($1, $2, $3, 'online', 'livekit', 'Asia/Muscat')",
        )
        .bind(id)
        .bind(format!("AF036 حرة {}", &id.simple().to_string()[..6]))
        .bind(self.id(teacher))
        .execute(&self.pool)
        .await
        .unwrap();
        for s in students {
            self.seat(id, self.id(*s)).await;
        }
        id
    }

    async fn seat(&self, room: Uuid, student: Uuid) {
        sqlx::query(
            "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
        )
        .bind(room)
        .bind(student)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// A confirmed series in a published مقرر (`delivery`: online or
    /// in_person).
    async fn course_series(&self, teacher: Who, delivery: &str, students: &[Who]) -> Uuid {
        let course: Uuid = sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at) \
             VALUES ($1, '2039/2040', 'Asia/Muscat', '2039-12-01T04:00:00Z', '2039-12-20T04:00:00Z', \
             '2040-01-05', '2040-06-27', NOW()) RETURNING id",
        )
        .bind(format!("AF036 مقرر {}", &Uuid::new_v4().simple().to_string()[..6]))
        .fetch_one(&self.pool)
        .await
        .unwrap();
        let place: Option<Uuid> = if delivery == "in_person" {
            let inst = format!("af36_{}", &Uuid::new_v4().simple().to_string()[..8]);
            sqlx::query(
                "INSERT INTO institutions (code, name_ar, kind) VALUES ($1, $2, 'university')",
            )
            .bind(&inst)
            .bind(format!("جامعة {inst}"))
            .execute(&self.pool)
            .await
            .unwrap();
            Some(
                sqlx::query_scalar("INSERT INTO places (institution_code, name_ar) VALUES ($1, 'قاعة النور') RETURNING id")
                    .bind(&inst)
                    .fetch_one(&self.pool)
                    .await
                    .unwrap(),
            )
        } else {
            None
        };
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, course_id, delivery_mode, venue, place_id, series_state, \
             series_weekday, series_start_minute, series_duration_minutes, requires_approval, is_public, \
             website_listed, timezone, max_students) \
             VALUES ($1, $2, $3, $4, $5, 'livekit', $6, 'confirmed', 6, 1200, 60, false, false, false, 'Asia/Muscat', 15)",
        )
        .bind(id)
        .bind(format!("AF036 مقرر {}", &id.simple().to_string()[..6]))
        .bind(self.id(teacher))
        .bind(course)
        .bind(delivery)
        .bind(place)
        .execute(&self.pool)
        .await
        .unwrap();
        for s in students {
            self.seat(id, self.id(*s)).await;
        }
        id
    }

    /// A حلقة of 60 minutes at `at`.
    async fn session(&self, room: Uuid, at: DateTime<Utc>) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO sessions (room_id, title, scheduled_at, duration_minutes) \
             VALUES ($1, 'سورة الملك', $2, 60) RETURNING id",
        )
        .bind(room)
        .bind(at)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn run(&self, now: DateTime<Utc>) {
        maqraa::notifications::run_jobs(&self.pool, &self.cfg, now)
            .await
            .unwrap();
    }

    async fn run_b(&self, now: DateTime<Utc>) -> reminders::ReminderCounts {
        reminders::run_stage_b(&self.pool, &self.cfg, now)
            .await
            .unwrap()
    }

    /// The `session_reminder` e-mails of `w` for `session` (by its join link
    /// in the body, or by the session's id in the claims): (subject, html,
    /// text, status).
    async fn mails(&self, w: Who, session: Uuid) -> Vec<(String, String, String, String)> {
        sqlx::query_as(
            "SELECT n.subject, n.body_html, n.body_text, n.status FROM notifications n \
             JOIN reminder_claims rc ON rc.notification_id = n.id \
             WHERE n.recipient_user_id = $1 AND rc.session_id = $2 ORDER BY n.created_at, rc.claim_key",
        )
        .bind(self.id(w))
        .bind(session)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn all_mails(&self, w: Who) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT template_key, body_html FROM notifications WHERE recipient_user_id = $1",
        )
        .bind(self.id(w))
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// In-app notices of `kind` for `w` about `session`.
    async fn notices(&self, w: Who, kind: &str, session: Uuid) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT payload FROM in_app_notifications WHERE user_id = $1 AND kind = $2 \
             AND payload->>'session_id' = $3::text ORDER BY created_at",
        )
        .bind(self.id(w))
        .bind(kind)
        .bind(session)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn join_url(&self, room: Uuid) -> String {
        let c: String = sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap();
        format!("https://afifa.example/j/{}-{}", &c[..4], &c[4..])
    }

    async fn opt_out(&self, w: Who) {
        sqlx::query(
            "INSERT INTO notification_preferences (user_id, session_reminders) VALUES ($1, false) \
             ON CONFLICT (user_id) DO UPDATE SET session_reminders = false",
        )
        .bind(self.id(w))
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn set_sent(&self, day: NaiveDate, sent: i32) {
        sqlx::query(
            "INSERT INTO email_daily_counts (day, sent) VALUES ($1, $2) \
             ON CONFLICT (day) DO UPDATE SET sent = EXCLUDED.sent",
        )
        .bind(day)
        .bind(sent)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// Fifteen more verified students.
    async fn fifteen(&self) -> Vec<Uuid> {
        let mut out = Vec::new();
        for _ in 0..15 {
            let (id, _) = insert_password_user(&self.pool, "student", PW).await;
            sqlx::query("UPDATE users SET email_verified_at = NOW() WHERE id = $1")
                .bind(id)
                .execute(&self.pool)
                .await
                .unwrap();
            out.push(id);
        }
        out
    }
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

// ───────────────────────── the stages ─────────────────────────

/// A free online حلقة at 19:00 (Muscat): stage A at 16:00 to the two students
/// and the أميرة, stage B at 18:45; one each, whatever the runs in between;
/// in-app notices at both stages with the join link; the subjects of plan
/// 13.3; the أميرة gets two e-mails (no third nudge).
#[tokio::test]
async fn t_each_stage_at_its_minute() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.free(T1, &[St1, St2]).await;
    let at = mct(2040, 3, 5, 19, 0);
    let s = f.session(room, at).await;
    let join = f.join_url(room).await;

    f.run(mct(2040, 3, 5, 15, 50)).await;
    assert!(f.mails(St1, s).await.is_empty(), "nothing before 16:00");
    f.run(mct(2040, 3, 5, 16, 0)).await;
    for w in [St1, St2, T1] {
        assert_eq!(f.mails(w, s).await.len(), 1, "{w:?}: stage A");
        assert_eq!(
            f.notices(w, "session_reminder_a", s).await.len(),
            1,
            "{w:?}"
        );
    }
    let (subject, html, text, _) = f.mails(St1, s).await.remove(0);
    assert_eq!(subject, "تذكير: حلقتكِ اليوم الساعة ٧:٠٠ م");
    assert!(
        html.contains(&format!("href=\"{join}\"")),
        "the button is the join link: {html}"
    );
    assert!(html.contains("ادخلي إلى الحلقة"));
    assert!(
        text.contains("ادخلي إلى الحلقة من رابط عفيفة دائمًا"),
        "AF-030's sentence: {text}"
    );
    let (t_subject, t_html, _, _) = f.mails(T1, s).await.remove(0);
    assert_eq!(t_subject, "تذكير: حلقتكِ اليوم الساعة ٧:٠٠ م، طالبتان");
    assert!(
        t_html.contains("افتحي الحلقة") && t_html.contains(&format!("href=\"{join}\"")),
        "{t_html}"
    );
    assert!(t_html.contains("رابط الانضمام لطالباتكِ"));
    let notice = f.notices(St1, "session_reminder_a", s).await.remove(0);
    let code = join.rsplit('/').next().unwrap();
    assert_eq!(notice["link"], format!("/j/{code}"));
    assert_eq!(notice["stage"], "a");
    assert_eq!(notice["audience"], "student");
    assert_eq!(
        f.notices(T1, "session_reminder_a", s).await[0]["students"],
        2
    );

    for (h, m) in [(16, 10), (17, 0), (18, 0), (18, 44)] {
        f.run(mct(2040, 3, 5, h, m)).await;
    }
    assert_eq!(f.mails(St1, s).await.len(), 1, "no B before 18:45");
    f.run(mct(2040, 3, 5, 18, 45)).await;
    f.run_b(mct(2040, 3, 5, 18, 46)).await;
    f.run(mct(2040, 3, 5, 18, 50)).await;
    for w in [St1, St2, T1] {
        assert_eq!(f.mails(w, s).await.len(), 2, "{w:?}: A and B, once each");
        assert_eq!(
            f.notices(w, "session_reminder_b", s).await.len(),
            1,
            "{w:?}"
        );
    }
    let (b_subject, b_html, _, _) = f.mails(St2, s).await.remove(1);
    assert_eq!(b_subject, "تبدأ حلقتكِ بعد ١٥ دقيقة");
    assert!(b_html.contains(&format!("href=\"{join}\"")));
    assert_eq!(f.mails(T1, s).await[1].0, "تبدأ حلقتكِ بعد ١٥ دقيقة");
    // R7: the أميرة's two e-mails, no third nudge.
    let t1: Vec<String> = f
        .all_mails(T1)
        .await
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| k == "session_reminder" || k == "teacher_session_nudge")
        .collect();
    assert_eq!(t1, vec!["session_reminder", "session_reminder"], "{t1:?}");
    // At the start and after: nothing more.
    f.run(at).await;
    f.run_b(at + Duration::minutes(1)).await;
    assert_eq!(f.mails(St1, s).await.len(), 2);
}

/// A حلقة made two hours before its start gets B only; a حلقة at 07:30 gets
/// its A at 20:00 the evening before («غدًا»), never in the night.
#[tokio::test]
async fn t_two_hours_away_and_the_night_rule() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.free(T1, &[St1]).await;
    let at = mct(2040, 3, 6, 19, 0);
    let s = f.session(room, at).await;
    sqlx::query("UPDATE sessions SET created_at = $2 WHERE id = $1")
        .bind(s)
        .bind(mct(2040, 3, 6, 17, 0))
        .execute(&f.pool)
        .await
        .unwrap();
    for (h, m) in [(17, 0), (17, 10), (18, 0), (18, 40), (18, 45)] {
        f.run(mct(2040, 3, 6, h, m)).await;
    }
    let mails = f.mails(St1, s).await;
    assert_eq!(mails.len(), 1, "B only");
    assert!(mails[0].0.starts_with("تبدأ حلقتكِ"), "{}", mails[0].0);
    assert!(f.notices(St1, "session_reminder_a", s).await.is_empty());

    let early = f.session(room, mct(2040, 3, 8, 7, 30)).await;
    f.run(mct(2040, 3, 7, 19, 50)).await;
    assert!(f.mails(St1, early).await.is_empty());
    f.run(mct(2040, 3, 7, 20, 0)).await;
    let mails = f.mails(St1, early).await;
    assert_eq!(mails.len(), 1, "A at 20:00 the evening before");
    assert_eq!(mails[0].0, "تذكير: حلقتكِ غدًا الساعة ٧:٣٠ ص");
    for (d, h) in [(7, 23), (8, 4), (8, 6)] {
        f.run(mct(2040, 3, d, h, 30)).await;
    }
    assert_eq!(
        f.mails(St1, early).await.len(),
        1,
        "nothing in the night, no second A"
    );
}

/// Two runs at once send each stage once.
#[tokio::test]
async fn t_once_only_under_two_runs_at_once() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.free(T1, &[St1, St2]).await;
    let s = f.session(room, mct(2040, 3, 9, 19, 0)).await;
    let now = mct(2040, 3, 9, 16, 0);
    let (a, b) = tokio::join!(
        maqraa::notifications::run_jobs(&f.pool, &f.cfg, now),
        maqraa::notifications::run_jobs(&f.pool, &f.cfg, now)
    );
    a.unwrap();
    b.unwrap();
    let now = mct(2040, 3, 9, 18, 45);
    let (a, b) = tokio::join!(f.run_b(now), f.run_b(now));
    assert_eq!(a.b_notices + b.b_notices, 3);
    for w in [St1, St2, T1] {
        assert_eq!(f.mails(w, s).await.len(), 2, "{w:?}");
        assert_eq!(f.notices(w, "session_reminder_a", s).await.len(), 1);
        assert_eq!(f.notices(w, "session_reminder_b", s).await.len(), 1);
    }
}

/// Moved: the queued reminder of the old time is dropped (never sent) and
/// the new time gets its own A and B (claims keyed by the start); moved to
/// under an hour away: B only. Cancelled: dropped, nothing more. Switched to
/// Meet: nothing new, B still goes with the Afifa link only.
#[tokio::test]
async fn t_moved_cancelled_switched() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.free(T1, &[St1]).await;
    let at = mct(2040, 3, 12, 19, 0);
    let s = f.session(room, at).await;
    f.run(mct(2040, 3, 12, 16, 0)).await;
    assert_eq!(f.mails(St1, s).await.len(), 1);
    // Moved to 21:00 by its أميرة.
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{s}"),
            Some(json!({ "scheduled_at": mct(2040, 3, 12, 21, 0) })),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        f.mails(St1, s).await[0].3,
        "dropped",
        "the old time's A is dropped"
    );
    f.run(mct(2040, 3, 12, 18, 0)).await;
    let mails = f.mails(St1, s).await;
    assert_eq!(mails.len(), 2, "the new time's A");
    assert_eq!(mails[1].0, "تذكير: حلقتكِ اليوم الساعة ٩:٠٠ م");
    assert_eq!(mails[1].3, "queued");
    let keys: Vec<String> =
        sqlx::query_scalar(
            "SELECT claim_key FROM reminder_claims WHERE session_id = $1 AND user_id = $2 AND kind = 'remind_a' ORDER BY 1",
        )
        .bind(s)
        .bind(f.id(St1))
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!(
        keys[0].ends_with("20400312T150000Z") && keys[1].ends_with("20400312T170000Z"),
        "{keys:?}"
    );

    // Moved at 20:20 to 20:50: under an hour away, A skipped, B goes.
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{s}"),
            Some(json!({ "scheduled_at": mct(2040, 3, 12, 20, 50) })),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    f.run(mct(2040, 3, 12, 20, 20)).await;
    f.run(mct(2040, 3, 12, 20, 35)).await;
    let mails = f.mails(St1, s).await;
    assert_eq!(
        mails.len(),
        3,
        "{:?}",
        mails.iter().map(|m| &m.0).collect::<Vec<_>>()
    );
    assert!(mails[2].0.starts_with("تبدأ حلقتكِ بعد"), "{}", mails[2].0);

    // Cancelled after A: dropped, no B.
    let s2 = f.session(room, mct(2040, 3, 13, 19, 0)).await;
    f.run(mct(2040, 3, 13, 16, 0)).await;
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{s2}"),
            Some(json!({ "status": "cancelled" })),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    f.run(mct(2040, 3, 13, 18, 45)).await;
    let mails = f.mails(St1, s2).await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].3, "dropped");
    assert!(f.notices(St1, "session_reminder_b", s2).await.is_empty());

    // Switched to Meet after A: nothing new; B as usual, no Meet address.
    let s3 = f.session(room, mct(2040, 3, 14, 19, 0)).await;
    f.run(mct(2040, 3, 14, 16, 0)).await;
    sqlx::query("UPDATE sessions SET venue = 'google_meet', meet_link = $2 WHERE id = $1")
        .bind(s3)
        .bind(MEET)
        .execute(&f.pool)
        .await
        .unwrap();
    f.run(mct(2040, 3, 14, 17, 0)).await;
    assert_eq!(f.mails(St1, s3).await.len(), 1, "a switch sends nothing");
    f.run_b(mct(2040, 3, 14, 18, 45)).await;
    let mails = f.mails(St1, s3).await;
    assert_eq!(mails.len(), 2);
    assert!(!mails[1].1.contains("meet.google.com"));
}

/// A seat approved after A's moment: B only. A student who switched
/// reminders off (AF-013): neither e-mail, both in-app notices.
#[tokio::test]
async fn t_late_seat_and_opt_out() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    f.opt_out(St2).await;
    let room = f.free(T1, &[St1, St2]).await;
    let s = f.session(room, mct(2040, 3, 15, 19, 0)).await;
    f.run(mct(2040, 3, 15, 16, 0)).await;
    f.seat(room, f.id(St3)).await;
    f.run(mct(2040, 3, 15, 16, 10)).await;
    f.run(mct(2040, 3, 15, 18, 45)).await;
    assert_eq!(f.mails(St1, s).await.len(), 2);
    let late = f.mails(St3, s).await;
    assert_eq!(late.len(), 1, "late seat: B only");
    assert!(late[0].0.starts_with("تبدأ"));
    assert!(f.notices(St3, "session_reminder_a", s).await.is_empty());
    assert_eq!(f.notices(St3, "session_reminder_b", s).await.len(), 1);
    // Opted out: no e-mail, the notices still go.
    let st2: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE recipient_user_id = $1 AND template_key = 'session_reminder'",
    )
        .bind(f.id(St2))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(st2, 0);
    assert_eq!(f.notices(St2, "session_reminder_a", s).await.len(), 1);
    assert_eq!(f.notices(St2, "session_reminder_b", s).await.len(), 1);
}

/// حضوري keeps its one message at 20:00 the evening before (no stage, no
/// notice); an online course series gets A and B like a free one.
#[tokio::test]
async fn t_in_person_unchanged_and_course_online_staged() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let hall = f.course_series(T1, "in_person", &[St1]).await;
    let s = f.session(hall, mct(2040, 3, 20, 7, 30)).await;
    for (d, h, m) in [
        (19, 19, 59),
        (19, 20, 0),
        (19, 23, 0),
        (20, 4, 30),
        (20, 7, 15),
        (20, 7, 20),
    ] {
        f.run(mct(2040, 3, d, h, m)).await;
    }
    let mails: Vec<(String, String)> = sqlx::query_as(
        "SELECT n.subject, rc.kind FROM notifications n JOIN reminder_claims rc ON rc.notification_id = n.id \
         WHERE rc.session_id = $1 AND n.recipient_user_id = $2",
    )
    .bind(s)
    .bind(f.id(St1))
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert_eq!(mails[0].1, "course_reminder");
    assert!(mails[0].0.contains("الحضورية"), "{}", mails[0].0);
    assert!(f.notices(St1, "session_reminder_a", s).await.is_empty());
    assert!(f.notices(St1, "session_reminder_b", s).await.is_empty());

    let online = f.course_series(T2, "online", &[St2]).await;
    let c = f.session(online, mct(2040, 3, 21, 19, 0)).await;
    for (h, m) in [(16, 0), (18, 0), (18, 45)] {
        f.run(mct(2040, 3, 21, h, m)).await;
    }
    let mails = f.mails(St2, c).await;
    assert_eq!(mails.len(), 2, "A and B, no 60-minute course reminder");
    let course_claims: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM reminder_claims WHERE session_id = $1 AND kind = 'course_reminder'",
    )
    .bind(c)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(course_claims, 0);
    assert_eq!(f.mails(T2, c).await.len(), 2);
}

/// No Meet address anywhere: a series on Meet with a pasted link (and a
/// Google-made-looking address on the حلقة too): both stages, students and
/// the أميرة, HTML and text and subject, and the in-app payloads, never carry
/// `meet.google.com`, nor the mode.
#[tokio::test]
async fn t_no_meet_address_in_any_reminder() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.free(T1, &[St1]).await;
    sqlx::query("UPDATE rooms SET venue = 'google_meet', meet_link = $2 WHERE id = $1")
        .bind(room)
        .bind(MEET)
        .execute(&f.pool)
        .await
        .unwrap();
    let s = f.session(room, mct(2040, 3, 22, 19, 0)).await;
    sqlx::query(
        "UPDATE sessions SET meet_link = 'https://meet.google.com/xyz-abcd-efg' WHERE id = $1",
    )
    .bind(s)
    .execute(&f.pool)
    .await
    .unwrap();
    for (h, m) in [(16, 0), (18, 45)] {
        f.run(mct(2040, 3, 22, h, m)).await;
    }
    for w in [St1, T1] {
        let mails = f.mails(w, s).await;
        assert_eq!(mails.len(), 2, "{w:?}");
        for (subject, html, text, _) in &mails {
            for part in [subject, html, text] {
                assert!(!part.contains("meet.google.com"), "{w:?}: {part}");
                assert!(
                    !part.contains("Google Meet") || part.contains("رابط عفيفة"),
                    "{w:?}: names Meet: {part}"
                );
            }
        }
        for kind in ["session_reminder_a", "session_reminder_b"] {
            for n in f.notices(w, kind, s).await {
                assert!(!n.to_string().contains("meet.google.com"), "{n}");
                assert!(n.get("venue").is_none() && n.get("mode").is_none(), "{n}");
            }
        }
    }
    // The English and French renderings: `t_templates_render_every_stage`.
}

/// Every stage renders in ar, en and fr for both audiences without a Meet
/// address and with every value escaped.
#[test]
fn t_templates_render_every_stage() {
    let evil = "<b>\"x'";
    for locale in ["ar", "en", "fr"] {
        for stage in ["a", "b"] {
            for teacher in [false, true] {
                let mut v = maqraa::notifications::TemplateVars::new()
                    .with("stage", stage)
                    .with("room_name", evil)
                    .with("session_title", evil)
                    .with("session_time", "Tue")
                    .with("time", "7:00 PM")
                    .with("day", "today")
                    .with("minutes", "15")
                    .with("count", "2")
                    .with(
                        "students_phrase",
                        match locale {
                            "ar" => "طالبتان",
                            "fr" => "2 étudiantes",
                            _ => "2 students",
                        },
                    )
                    .with("join_url", "https://afifa.example/j/abcd-efgh")
                    .with("meet_url", MEET);
                if teacher {
                    v = v.with("audience", "teacher");
                }
                let r = maqraa::notifications::render("session_reminder", locale, &v);
                let all = format!("{}{}{}", r.subject, r.html, r.text);
                assert!(
                    !all.contains("meet.google.com"),
                    "{locale}/{stage}/{teacher}"
                );
                assert!(
                    !r.html.contains("<b>"),
                    "{locale}/{stage}/{teacher}: markup"
                );
                assert!(r
                    .html
                    .contains("href=\"https://afifa.example/j/abcd-efgh\""));
                assert!(!r.subject.is_empty());
                if stage == "a" && teacher {
                    let phrase = match locale {
                        "ar" => "طالبتان",
                        "fr" => "2 étudiantes",
                        _ => "2 students",
                    };
                    assert!(r.subject.contains(phrase), "{}", r.subject);
                }
            }
        }
    }
}

// ───────────────────────── budget ─────────────────────────

/// R9 at run time: B's e-mails leave room for the A e-mails still due
/// today. 60 sent of the 70 allowed, 8 A e-mails due at 13:00: at 11:45
/// only two of the three B e-mails go (the third is left out, its in-app
/// notice goes). A forecast that switched B off: no B e-mail at all.
#[tokio::test]
async fn t_budget_holds_b_first() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let d = day(2040, 4, 2);
    f.set_sent(d, 60).await;
    // X at 12:00: St1, St2 and T1 (three B e-mails at 11:45).
    let x_room = f.free(T1, &[St1, St2]).await;
    let x = f.session(x_room, mct(2040, 4, 2, 12, 0)).await;
    // Y at 16:00 (A at 13:00): T2 and seven more students.
    let more = f.fifteen().await;
    let y_room = f.free(T2, &[]).await;
    for id in &more[..7] {
        f.seat(y_room, *id).await;
    }
    let y = f.session(y_room, mct(2040, 4, 2, 16, 0)).await;
    let c = f.run_b(mct(2040, 4, 2, 11, 45)).await;
    assert_eq!(
        (c.b_notices, c.b_mails, c.b_mails_held_back),
        (3, 2, 1),
        "{c:?}"
    );
    let sent_b =
        f.mails(T1, x).await.len() + f.mails(St1, x).await.len() + f.mails(St2, x).await.len();
    assert_eq!(sent_b, 2);
    // A of Y still goes in full.
    f.run(mct(2040, 4, 2, 13, 0)).await;
    let a_y: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM reminder_claims WHERE session_id = $1 AND kind = 'remind_a' AND notification_id IS NOT NULL",
    )
    .bind(y)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(a_y, 8);

    // B switched off by the forecast for the day: notices only.
    let d2 = day(2040, 4, 3);
    sqlx::query(
        "INSERT INTO reminder_claims (claim_key, kind, for_date) VALUES ($1, 'reminder_b_off', $2)",
    )
    .bind(reminders::b_off_key(d2))
    .bind(d2)
    .execute(&f.pool)
    .await
    .unwrap();
    let z = f.session(x_room, mct(2040, 4, 3, 12, 0)).await;
    let c = f.run_b(mct(2040, 4, 3, 11, 45)).await;
    assert_eq!((c.b_notices, c.b_mails), (3, 0), "{c:?}");
    assert!(f.mails(St1, z).await.is_empty());
    assert_eq!(f.notices(St1, "session_reminder_b", z).await.len(), 1);

    // No budget: no limit.
    let mut cfg = f.cfg.clone();
    cfg.email_daily_budget = 0;
    let w = f.session(x_room, mct(2040, 4, 4, 12, 0)).await;
    f.set_sent(day(2040, 4, 4), 500).await;
    let c = reminders::run_stage_b(&f.pool, &cfg, mct(2040, 4, 4, 11, 45))
        .await
        .unwrap();
    assert_eq!(c.b_mails, 3, "{c:?}");
    let _ = w;
}

/// The forecast at 20:00 for tomorrow: 2 حلقات of 15 (64 e-mails): nothing;
/// 3 (96): B's e-mail off for that day and the super admin told; 5 (160):
/// also «some get none» (10 without an e-mail, the latest حلقة short). Not
/// before 20:00, once a day, never to platform staff.
#[tokio::test]
async fn t_forecast_at_64_96_and_160() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let students = f.fifteen().await;
    let teachers = [T1, T2, T1, T2, T1];
    for (n, date) in [
        (2usize, day(2040, 5, 2)),
        (3, day(2040, 5, 3)),
        (5, day(2040, 5, 4)),
    ] {
        for (i, t) in teachers.iter().take(n).enumerate() {
            let room = f.free(*t, &[]).await;
            for id in &students {
                f.seat(room, *id).await;
            }
            let at = MUSCAT
                .from_local_datetime(&date.and_hms_opt(16 + i as u32, 0, 0).unwrap())
                .single()
                .unwrap()
                .with_timezone(&Utc);
            f.session(room, at).await;
        }
    }
    let eve = |d: NaiveDate| {
        MUSCAT
            .from_local_datetime(&(d - Duration::days(1)).and_hms_opt(20, 0, 0).unwrap())
            .single()
            .unwrap()
            .with_timezone(&Utc)
    };
    let notices = |date: NaiveDate| {
        let pool = f.pool.clone();
        let a = f.id(A);
        async move {
            let rows: Vec<Value> = sqlx::query_scalar(
                "SELECT payload FROM in_app_notifications WHERE user_id = $1 AND kind = 'reminder_forecast' \
                 AND payload->>'date' = $2",
            )
            .bind(a)
            .bind(date.to_string())
            .fetch_all(&pool)
            .await
            .unwrap();
            rows
        }
    };

    // Before 20:00: no forecast.
    let early = reminders::run_forecast(
        &f.pool,
        &f.cfg,
        eve(day(2040, 5, 2)) - Duration::minutes(10),
    )
    .await
    .unwrap();
    assert!(early.is_none());

    let f64_ = reminders::run_forecast(&f.pool, &f.cfg, eve(day(2040, 5, 2)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!((f64_.total(), f64_.b_off), (64, false));
    assert!(notices(day(2040, 5, 2)).await.is_empty());

    let f96 = reminders::run_forecast(&f.pool, &f.cfg, eve(day(2040, 5, 3)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (f96.total(), f96.a_mails, f96.b_off, f96.without_mail),
        (96, 48, true, 0)
    );
    let n = notices(day(2040, 5, 3)).await;
    assert_eq!(n.len(), 1);
    assert_eq!(n[0]["total"], 96);
    assert_eq!(n[0]["allowance"], 70);
    assert_eq!(n[0]["without_mail"], 0);
    // Once a day.
    assert!(reminders::run_forecast(
        &f.pool,
        &f.cfg,
        eve(day(2040, 5, 3)) + Duration::minutes(10)
    )
    .await
    .unwrap()
    .is_none());

    let f160 = reminders::run_forecast(&f.pool, &f.cfg, eve(day(2040, 5, 4)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            f160.total(),
            f160.a_mails,
            f160.without_mail,
            f160.sessions_short,
            f160.leaving()
        ),
        (160, 80, 10, 1, 70)
    );
    assert_eq!(notices(day(2040, 5, 4)).await[0]["without_mail"], 10);
    // Platform staff is not told.
    let ps: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM in_app_notifications WHERE user_id = $1 AND kind = 'reminder_forecast'",
    )
    .bind(f.id(Ps))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(ps, 0);
    // B's e-mail is off on the 96 day: its B run sends notices only.
    let c = f.run_b(mct(2040, 5, 3, 15, 45)).await;
    assert_eq!((c.b_mails, c.b_notices), (0, 16), "{c:?}");
}

/// The month: the sum of the day counts since the 1st; at 80% of
/// `EMAIL_MONTHLY_BUDGET` the super admin is told once that month; the
/// settings answer carries `email_month`.
#[tokio::test]
async fn t_month_count_and_notice() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    f.set_sent(day(2041, 6, 30), 999).await; // the month before: not counted
    f.set_sent(day(2041, 7, 1), 1200).await;
    f.set_sent(day(2041, 7, 2), 1199).await;
    let now = mct(2041, 7, 2, 12, 0);
    assert_eq!(
        maqraa::notifications::budget::sent_in_month(&f.pool, now)
            .await
            .unwrap(),
        2399
    );
    assert_eq!(
        reminders::run_month_notice(&f.pool, &f.cfg, now)
            .await
            .unwrap(),
        0
    );
    f.set_sent(day(2041, 7, 2), 1200).await;
    assert!(
        reminders::run_month_notice(&f.pool, &f.cfg, now)
            .await
            .unwrap()
            >= 1
    );
    assert_eq!(
        reminders::run_month_notice(&f.pool, &f.cfg, now + Duration::hours(1))
            .await
            .unwrap(),
        0,
        "once"
    );
    let mine: Vec<Value> = sqlx::query_scalar(
        "SELECT payload FROM in_app_notifications WHERE user_id = $1 AND kind = 'email_month_80'",
    )
    .bind(f.id(A))
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        mine,
        vec![json!({ "month": "2041-07", "sent": 2400, "budget": 3000 })]
    );
    let ps: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM in_app_notifications WHERE user_id = $1 AND kind = 'email_month_80'",
    )
    .bind(f.id(Ps))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(ps, 0);

    let r = f.req(Method::GET, "/api/admin/settings", None, A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["email_month"]["budget"], 3000);
    assert!(r.json["email_month"]["sent"].is_u64());
}

/// AF-037: in-app notices never make `notifications` rows (e-mail off: the
/// notices go, not one row); a reminder dropped before it went never reads
/// `sent`.
#[tokio::test]
async fn t_af037_counts_only_real_mail() {
    let _g = lock().lock().await;
    let Some(f) = Fx::with(|c| c.notifications_enabled = false).await else {
        return;
    };
    let room = f.free(T1, &[St1, St2]).await;
    let s = f.session(room, mct(2040, 6, 1, 19, 0)).await;
    for (h, m) in [(16, 0), (18, 45)] {
        f.run(mct(2040, 6, 1, h, m)).await;
    }
    let rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE recipient_user_id = ANY($1)")
            .bind(vec![f.id(St1), f.id(St2), f.id(T1)])
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(rows, 0);
    for w in [St1, St2, T1] {
        assert_eq!(f.notices(w, "session_reminder_a", s).await.len(), 1);
        assert_eq!(f.notices(w, "session_reminder_b", s).await.len(), 1);
    }
    // No e-mail claim is burnt while e-mail is off.
    let claims: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM reminder_claims WHERE session_id = $1 AND kind IN ('remind_a', 'remind_b')",
    )
    .bind(s)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(claims, 0);

    // E-mail on: a queued A dropped by a move stays `dropped`.
    let Some(g) = Fx::new().await else { return };
    let room = g.free(T1, &[St1]).await;
    let s = g.session(room, mct(2040, 6, 2, 19, 0)).await;
    g.run(mct(2040, 6, 2, 16, 0)).await;
    let r = g
        .req(
            Method::PUT,
            &format!("/api/sessions/{s}"),
            Some(json!({ "status": "cancelled" })),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let statuses: Vec<String> = g.mails(St1, s).await.into_iter().map(|m| m.3).collect();
    assert_eq!(statuses, vec!["dropped"]);
}

// ───────────────────────── settings ─────────────────────────

/// The four settings: defaults, a change by the super admin (audited), the
/// job follows them, every invalid value `400 invalid_setting` with nothing
/// written; platform staff, supervisor, teacher and student refused.
#[tokio::test]
async fn t_settings_validation_permission_and_effect() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let r = f.req(Method::GET, "/api/admin/settings", None, A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        (
            r.json["reminder_a_enabled"].clone(),
            r.json["reminder_a_minutes"].clone(),
            r.json["reminder_b_enabled"].clone(),
            r.json["reminder_b_minutes"].clone()
        ),
        (json!(true), json!(180), json!(true), json!(15))
    );

    for body in [
        json!({ "reminder_a_minutes": 59 }),
        json!({ "reminder_a_minutes": 1441 }),
        json!({ "reminder_b_minutes": 4 }),
        json!({ "reminder_b_minutes": 61 }),
        json!({ "reminder_a_minutes": "120" }),
        json!({ "reminder_b_minutes": 15.5 }),
        json!({ "reminder_a_enabled": "yes" }),
        json!({ "reminder_b_enabled": null, "reminder_a_minutes": 0 }),
        json!({ "reminder_a_minutes": 120, "reminder_b_minutes": 99 }),
    ] {
        let r = f
            .req(Method::PUT, "/api/admin/settings", Some(body.clone()), A)
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{body}: {}", r.text);
        assert_eq!(r.json["code"], "invalid_setting", "{body}");
    }
    let stored: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM app_settings WHERE starts_with(key, 'reminder_')")
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(stored, 0, "nothing written by a refused body");

    for w in [Ps, S, T1, St1] {
        let r = f
            .req(
                Method::PUT,
                "/api/admin/settings",
                Some(json!({ "reminder_b_minutes": 10 })),
                w,
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?}: {}", r.text);
    }
    let r = f
        .req(
            Method::PUT,
            "/api/admin/settings",
            Some(json!({ "reminder_b_minutes": 10 })),
            Ps,
        )
        .await;
    assert_eq!(r.json["code"], "app_settings_required");

    let r = f
        .req(
            Method::PUT,
            "/api/admin/settings",
            Some(json!({ "reminder_a_minutes": 120, "reminder_b_minutes": 10, "reminder_b_enabled": true })),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        (
            r.json["reminder_a_minutes"].clone(),
            r.json["reminder_b_minutes"].clone()
        ),
        (json!(120), json!(10))
    );
    let audit: Vec<Value> = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'setting_changed' AND actor_id = $1 ORDER BY id",
    )
    .bind(f.id(A))
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        audit,
        vec![
            json!({ "key": "reminder_a_minutes", "from": 180, "to": 120 }),
            json!({ "key": "reminder_b_minutes", "from": 15, "to": 10 }),
        ],
        "one row per real change (b_enabled was already on)"
    );

    // The job follows: A at 17:00 and B at 18:50 for a 19:00 حلقة.
    let room = f.free(T1, &[St1]).await;
    let s = f.session(room, mct(2040, 7, 1, 19, 0)).await;
    f.run(mct(2040, 7, 1, 16, 0)).await;
    assert!(f.mails(St1, s).await.is_empty());
    f.run(mct(2040, 7, 1, 17, 0)).await;
    assert_eq!(f.mails(St1, s).await.len(), 1);
    f.run_b(mct(2040, 7, 1, 18, 45)).await;
    assert_eq!(f.mails(St1, s).await.len(), 1);
    f.run_b(mct(2040, 7, 1, 18, 50)).await;
    let mails = f.mails(St1, s).await;
    assert_eq!(mails.len(), 2);
    assert_eq!(mails[1].0, "تبدأ حلقتكِ بعد ١٠ دقائق");

    // A stage switched off: nothing at all for it (no notice either).
    let r = f
        .req(
            Method::PUT,
            "/api/admin/settings",
            Some(json!({ "reminder_a_enabled": false })),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let s2 = f.session(room, mct(2040, 7, 2, 19, 0)).await;
    f.run(mct(2040, 7, 2, 17, 0)).await;
    assert!(f.mails(St1, s2).await.is_empty());
    assert!(f.notices(St1, "session_reminder_a", s2).await.is_empty());
    clean(&f.pool).await;
}
