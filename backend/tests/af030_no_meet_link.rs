// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-030 phase B2, item 8: the raw Meet address never leaves the server
//! except in the answer of `POST /api/join/{code}` (and to staff in the venue
//! answers). Plan 5.3, 6.4, 7; build notes contract 2.5.
//!
//! Three sentinel addresses sit in the three columns that can hold one
//! (`rooms.meet_link`, `sessions.meet_link`, AF-009's `sessions.meet_url`);
//! every payload, feed, page, `.ics`, audit row and queued e-mail is checked
//! for `meet.google.com`, and the positive controls show the sentinels are
//! real (the venue answer to the أميرة, the join answer to the student).
//!
//! Every test holds one lock (the course list and the admin switch are
//! global). Needs `TEST_DATABASE_URL`; without it the tests pass without
//! checking.
//!
//! AF-035 (phase B1): each test runs twice, the second time with the links
//! made by Afifa in the أميرة's Google account (`meet_link_source =
//! 'google'` and their `meet_spaces` rows).

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";
const ROOM_LINK: &str = "https://meet.google.com/roo-mlin-kxx";
const SESSION_LINK: &str = "https://meet.google.com/ses-mlin-kxx";
const CAL_URL: &str = "https://meet.google.com/cal-murl-xxx";
const SENTENCE_AR: &str = "ادخلي إلى الحلقة من رابط عفيفة دائمًا: به يُسجَّل حضوركِ، ومنه تصلين إلى الغرفة أو إلى Google Meet أينما عُقدت الحلقة.";

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    A,
    S1,
    T1,
    St1,
    St2,
    St4,
}
use Who::*;

const ALL: [Who; 6] = [A, S1, T1, St1, St2, St4];

fn role(w: Who) -> &'static str {
    match w {
        A => "admin",
        S1 => "supervisor",
        T1 => "teacher",
        St1 | St2 | St4 => "student",
    }
}

/// No Meet address in this text.
#[track_caller]
fn no_meet(label: &str, text: &str) {
    assert!(
        !text.contains("meet.google.com"),
        "{label}: Meet address leaked: {text}"
    );
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    ids: HashMap<Who, Uuid>,
    place: Uuid,
    /// AF-035: the links are Google-made rooms.
    google: bool,
}

impl Fx {
    async fn new(google: bool) -> Option<Fx> {
        let pool = test_pool().await?;
        let mut cfg = default_config();
        cfg.notifications_enabled = true;
        cfg.public_base_url = "https://afifa.test".into();
        cfg.app_base_url = "https://afifa.test".into();
        let state = state(pool.clone(), cfg.clone());
        let app = app(state);
        let mut ids = HashMap::new();
        for w in ALL {
            let (id, _) = insert_password_user(&pool, role(w), PW).await;
            sqlx::query("UPDATE users SET email_verified_at = NOW(), name = $2 WHERE id = $1")
                .bind(id)
                .bind(format!("{w:?}"))
                .execute(&pool)
                .await
                .unwrap();
            ids.insert(w, id);
        }
        sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
            .bind(ids[&T1])
            .bind(ids[&S1])
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM app_settings WHERE key = 'meet_delivery_enabled'")
            .execute(&pool)
            .await
            .unwrap();
        let inst = format!("af30n_{}", &Uuid::new_v4().simple().to_string()[..8]);
        sqlx::query("INSERT INTO institutions (code, name_ar, kind, enabled) VALUES ($1, $2, 'university', FALSE)")
            .bind(&inst)
            .bind(format!("جامعة {inst}"))
            .execute(&pool)
            .await
            .unwrap();
        let place: Uuid = sqlx::query_scalar(
            "INSERT INTO places (institution_code, name_ar) VALUES ($1, 'قاعة الضياء') RETURNING id",
        )
        .bind(&inst)
        .fetch_one(&pool)
        .await
        .unwrap();
        Some(Fx {
            pool,
            cfg,
            app,
            ids,
            place,
            google,
        })
    }

    /// AF-035: marks a link as made by Afifa in T1's Google account.
    async fn google_made(&self, room: Uuid, session: Option<Uuid>, link: &str) {
        if !self.google {
            return;
        }
        match session {
            None => sqlx::query("UPDATE rooms SET meet_link_source = 'google' WHERE id = $1").bind(room),
            Some(s) => sqlx::query("UPDATE sessions SET meet_link_source = 'google' WHERE id = $1").bind(s),
        }
        .execute(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO meet_spaces (owner_id, room_id, session_id, space_name, meeting_uri, access_type) \
             VALUES ($1, $2, $3, $4, $5, 'TRUSTED')",
        )
        .bind(self.id(T1))
        .bind(room)
        .bind(session)
        .bind(format!("spaces/af30n{}", Uuid::new_v4().simple()))
        .bind(link)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    fn id(&self, w: Who) -> Uuid {
        self.ids[&w]
    }

    fn token(&self, w: Who) -> String {
        maqraa::auth::jwt::create_token(self.id(w), role(w), &self.cfg.jwt_secret).unwrap()
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, w: Option<Who>) -> Reply {
        let bearer = w.map(|w| format!("Bearer {}", self.token(w)));
        let mut headers: Vec<(&str, &str)> = vec![("x-real-ip", "10.30.3.1")];
        if let Some(b) = bearer.as_deref() {
            headers.push(("authorization", b));
        }
        call(&self.app, method, uri, body, &headers).await
    }

    async fn get(&self, uri: &str, w: Who) -> Reply {
        self.req(Method::GET, uri, None, Some(w)).await
    }

    /// A series of T1 on Google Meet with the room's sentinel link.
    async fn meet_room(&self, course: Option<Uuid>) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, course_id, delivery_mode, venue, meet_link, timezone, is_public, \
             website_listed, setup_completed_at, series_state, series_weekday, series_start_minute, \
             series_duration_minutes, requires_approval, max_students) \
             VALUES ($1, $2, $3, $4, 'online', 'google_meet', $5, 'Asia/Muscat', true, true, NOW(), \
                     CASE WHEN $4::uuid IS NULL THEN NULL ELSE 'confirmed' END, \
                     CASE WHEN $4::uuid IS NULL THEN NULL ELSE 2 END, \
                     CASE WHEN $4::uuid IS NULL THEN NULL ELSE 1200 END, \
                     CASE WHEN $4::uuid IS NULL THEN NULL ELSE 60 END, false, 15)",
        )
        .bind(id)
        .bind(format!("سلسلة Meet {}", &id.simple().to_string()[..4]))
        .bind(self.id(T1))
        .bind(course)
        .bind(ROOM_LINK)
        .execute(&self.pool)
        .await
        .unwrap();
        self.google_made(id, None, ROOM_LINK).await;
        id
    }

    async fn enroll(&self, room: Uuid, w: Who, status: &str, course: Option<Uuid>) {
        sqlx::query("INSERT INTO enrollments (room_id, student_id, status, course_id) VALUES ($1, $2, $3, $4)")
            .bind(room)
            .bind(self.id(w))
            .bind(status)
            .bind(course)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn session(
        &self,
        room: Uuid,
        at: DateTime<Utc>,
        status: &str,
        own_link: Option<&str>,
    ) -> Uuid {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status, meet_link, meet_url) \
             VALUES ($1, $2, 60, $3::session_status, $4, $5) RETURNING id",
        )
        .bind(room)
        .bind(at)
        .bind(status)
        .bind(own_link)
        .bind(CAL_URL)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        if let Some(link) = own_link {
            self.google_made(room, Some(id), link).await;
        }
        id
    }

    async fn join_url(&self, room: Uuid) -> String {
        let c: String = sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap();
        format!("https://afifa.test/j/{}-{}", &c[..4], &c[4..])
    }

    /// (template, subject + html + text) of the e-mails queued to `w`.
    async fn mails(&self, w: Who) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT template_key, subject || ' ' || body_html || ' ' || body_text FROM notifications \
             WHERE recipient_user_id = $1 ORDER BY created_at, id",
        )
        .bind(self.id(w))
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }
}

/// Session and room payloads, the live hub, the status call, the public
/// feed, the share pages, the `.ics` and the audit rows carry no Meet
/// address; the venue answer (staff) and the join answer (student, in the
/// window) do.
#[tokio::test]
async fn t_no_raw_meet_link_in_payloads_feeds_share_ics_status_and_audit() {
    no_raw_link_in_payloads(false).await;
}

/// AF-035: the same with links made by Afifa in the أميرة's Google account.
#[tokio::test]
async fn t_af035_no_raw_google_made_link_in_payloads_feeds_share_ics_status_and_audit() {
    no_raw_link_in_payloads(true).await;
}

async fn no_raw_link_in_payloads(google: bool) {
    let _g = lock().lock().await;
    let Some(f) = Fx::new(google).await else { return };
    let room = f.meet_room(None).await;
    f.enroll(room, St1, "approved", None).await;
    f.enroll(room, St2, "pending", None).await;
    let live = f
        .session(
            room,
            Utc::now() - Duration::minutes(5),
            "in_progress",
            Some(SESSION_LINK),
        )
        .await;
    let next = f
        .session(room, Utc::now() + Duration::days(3), "scheduled", None)
        .await;
    let join = f.join_url(room).await;
    let code = join.rsplit('/').next().unwrap().to_string();

    // Positive controls: the sentinels are real.
    let r = f.get(&format!("/api/rooms/{room}/venue"), T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet_link"], ROOM_LINK);
    let r = f.get(&format!("/api/sessions/{live}/venue"), T1).await;
    assert_eq!(r.json["meet_link"], SESSION_LINK);
    let r = f
        .req(
            Method::POST,
            &format!("/api/join/{code}"),
            Some(json!({})),
            Some(St1),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    if google {
        // AF-035 (plan 5.8 point 6): a Google-made link carries Google's
        // account hint after it (fix pass 1, review 4: only such a link).
        assert_eq!(
            r.json["url"].as_str().and_then(|u| u.split_once('?')).map(|(b, q)| (b, q.starts_with("authuser="))),
            Some((SESSION_LINK, true)),
            "the join answer is the one place a student gets it"
        );
    } else {
        assert_eq!(
            r.json["url"], SESSION_LINK,
            "the join answer is the one place a student gets it"
        );
    }

    // Session and room payloads, as students (approved, pending, none) and staff.
    let uris = [
        format!("/api/sessions/{live}"),
        format!("/api/sessions/{next}"),
        "/api/sessions?limit=100".to_string(),
        "/api/sessions/upcoming".to_string(),
        format!("/api/rooms/{room}/sessions"),
        "/api/sessions/live-public".to_string(),
        format!("/api/rooms/{room}"),
        "/api/rooms?limit=100".to_string(),
        format!("/api/join/{code}/status"),
    ];
    for w in [St1, St2, St4, T1, S1, A] {
        for uri in &uris {
            let r = f.get(uri, w).await;
            no_meet(&format!("{w:?} GET {uri} ({})", r.status), &r.text);
        }
    }
    for w in [St1, T1, A] {
        let r = f.get(&format!("/api/sessions/{live}"), w).await;
        assert_eq!(r.status, StatusCode::OK, "{w:?}");
        assert_eq!(r.json["venue"], "google_meet");
        assert_eq!(r.json["has_meet_link"], true);
        assert!(r.json.as_object().unwrap().contains_key("meet_url"));
        assert!(r.json["meet_url"].is_null(), "{w:?}: {}", r.text);
    }
    // The public feed and its detail (no sign-in).
    for uri in [
        "/api/public/halaqat?limit=1000".to_string(),
        format!("/api/public/halaqat/{room}"),
    ] {
        let r = f.req(Method::GET, &uri, None, None).await;
        assert!(r.status.is_success(), "{uri}: {}", r.status);
        no_meet(&uri, &r.text);
    }
    // The share pages of the series and of a حلقة.
    for (target_type, target) in [("halaqah", room), ("session", next)] {
        let token = format!("af30{}", Uuid::new_v4().simple());
        sqlx::query(
            "INSERT INTO share_links (token, target_type, target_id, created_by, auto_approve) VALUES ($1, $2, $3, $4, true)",
        )
        .bind(&token)
        .bind(target_type)
        .bind(target)
        .bind(f.id(T1))
        .execute(&f.pool)
        .await
        .unwrap();
        for uri in [
            format!("/api/public/share/{token}"),
            format!("/s/{token}"),
            format!("/s/{token}/ics"),
        ] {
            let r = f.req(Method::GET, &uri, None, None).await;
            no_meet(&format!("{uri} ({})", r.status), &r.text);
        }
    }
    // The `.ics` of a حلقة: the join link and the sentence.
    for w in [St1, T1] {
        let r = f.get(&format!("/api/sessions/{next}/ics"), w).await;
        assert_eq!(r.status, StatusCode::OK, "{w:?}");
        let unfolded = r.text.replace("\r\n ", "");
        no_meet("ics", &unfolded);
        assert!(unfolded.contains(&format!("URL:{join}")), "{unfolded}");
        assert!(
            unfolded.contains(&format!("{join}\\n{SENTENCE_AR}")),
            "{unfolded}"
        );
    }

    // Audit rows of a link change and of a switch: never the address.
    let r = f
        .req(
            Method::PUT,
            &format!("/api/rooms/{room}/venue"),
            Some(json!({ "venue": "google_meet", "meet_link": "https://meet.google.com/new-roomx-lnk" })),
            Some(T1),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{live}/venue"),
            Some(json!({ "venue": "livekit" })),
            Some(T1),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["switched"], true);
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT row_to_json(a)::text FROM audit_log a WHERE a.target_id = ANY($1)",
    )
    .bind(vec![room, live, next])
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert!(rows.len() >= 2, "{rows:?}");
    for row in &rows {
        no_meet("audit", row);
    }
}

/// Every e-mail of plan 7.2 rows 1-5 to a Meet series carries the join link
/// (with the sentence online, the place for حضوري) and no Meet address; the
/// series-choice list carries none either.
#[tokio::test]
async fn t_every_mail_carries_the_join_link_and_never_a_meet_link() {
    every_mail_without_a_meet_link(false).await;
}

/// AF-035: the same with links made by Afifa in the أميرة's Google account.
#[tokio::test]
async fn t_af035_every_mail_without_a_google_made_link() {
    every_mail_without_a_meet_link(true).await;
}

async fn every_mail_without_a_meet_link(google: bool) {
    let _g = lock().lock().await;
    let Some(f) = Fx::new(google).await else { return };
    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL")
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM courses")
        .execute(&f.pool)
        .await
        .unwrap();
    // A far-future instant only this test uses (the jobs read every session).
    let salt = (Uuid::new_v4().as_u128() % 20_000) as i64;
    let t0 = Utc.with_ymd_and_hms(2031, 3, 3, 8, 0, 0).unwrap() + Duration::minutes(salt * 7);
    let now = Utc::now();
    let course: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on, published_at) \
         VALUES ('مقرر Meet', '2030/2031', 'Asia/Muscat', $1, $2, $3, $4, NOW()) RETURNING id",
    )
    .bind(now - Duration::days(10))
    .bind(now + Duration::days(10))
    .bind((now + Duration::days(20)).date_naive())
    .bind((t0 + Duration::days(200)).date_naive())
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let free = f.meet_room(None).await;
    let series = f.meet_room(Some(course)).await;
    f.enroll(free, St1, "approved", None).await;
    f.enroll(series, St1, "approved", Some(course)).await;
    let in_person = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO rooms (id, name, teacher_id, course_id, delivery_mode, venue, meet_link, place_id, timezone, \
         series_state, series_weekday, series_start_minute, series_duration_minutes, requires_approval, max_students) \
         VALUES ($1, 'سلسلة حضورية', $2, $3, 'in_person', 'livekit', $4, $5, 'Asia/Muscat', 'confirmed', 3, 1200, 60, false, 15)",
    )
    .bind(in_person)
    .bind(f.id(T1))
    .bind(course)
    .bind(ROOM_LINK)
    .bind(f.place)
    .execute(&f.pool)
    .await
    .unwrap();
    f.enroll(in_person, St2, "approved", Some(course)).await;
    let sf = f
        .session(
            free,
            t0 + Duration::minutes(30),
            "scheduled",
            Some(SESSION_LINK),
        )
        .await;
    let sc = f
        .session(
            series,
            t0 + Duration::minutes(30),
            "scheduled",
            Some(SESSION_LINK),
        )
        .await;
    let free_join = f.join_url(free).await;
    let series_join = f.join_url(series).await;
    let in_person_join = f.join_url(in_person).await;

    // Rows 1-3: the reminders (student, the أميرة, the course حلقة). AF-036:
    // stage B, 15 minutes before; the أميرة's nudge is gone (R7).
    maqraa::notifications::run_jobs(&f.pool, &f.cfg, t0 + Duration::minutes(15))
        .await
        .unwrap();
    let st1 = f.mails(St1).await;
    let t1 = f.mails(T1).await;
    for (key, body) in st1.iter().chain(t1.iter()) {
        no_meet(key, body);
    }
    let reminders: Vec<&String> = st1
        .iter()
        .filter(|(k, _)| k == "session_reminder")
        .map(|(_, b)| b)
        .collect();
    assert_eq!(reminders.len(), 2, "free and course reminders: {st1:?}");
    assert!(
        reminders
            .iter()
            .any(|b| b.contains(&format!("href=\"{free_join}\""))),
        "{reminders:?}"
    );
    assert!(
        reminders
            .iter()
            .any(|b| b.contains(&format!("href=\"{series_join}\""))),
        "{reminders:?}"
    );
    assert!(reminders.iter().all(|b| b.contains(SENTENCE_AR)));
    let teacher_reminder = t1
        .iter()
        .find(|(k, b)| k == "session_reminder" && b.contains(&free_join))
        .unwrap_or_else(|| panic!("{t1:?}"));
    assert!(teacher_reminder.1.contains("رابط الانضمام لطالباتكِ"));
    assert!(!teacher_reminder.1.contains(SENTENCE_AR));
    // AF-036 (R7): her button is the join link (it leads her to the start).
    assert!(teacher_reminder.1.contains(&format!("href=\"{free_join}\"")));
    assert!(
        !t1.iter().any(|(k, _)| k == "teacher_session_nudge"),
        "no nudge any more: {t1:?}"
    );

    // Row 4: a rescheduled حلقة (the route and an approved request).
    let r = f
        .req(
            Method::PUT,
            &format!("/api/sessions/{sf}"),
            Some(json!({ "scheduled_at": t0 + Duration::days(1) })),
            Some(T1),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let mut tx = f.pool.begin().await.unwrap();
    maqraa::courses::requests::email_students(
        &mut tx,
        &f.cfg,
        series,
        &maqraa::courses::requests::StudentNotice::Moved {
            session_id: sc,
            title: None,
            at: t0 + Duration::days(2),
        },
    )
    .await
    .unwrap();
    // Row 5: the seat, the new time of the series, the new place.
    maqraa::courses::emails::enqueue_seat_mail(
        &mut tx,
        &f.cfg,
        maqraa::courses::emails::SeatMail::Subscribed,
        series,
        f.id(St1),
        None,
        now,
    )
    .await
    .unwrap();
    maqraa::courses::emails::enqueue_series_retimed(
        &mut tx,
        &f.cfg,
        series,
        maqraa::courses::emails::Retimed::Slot {
            weekday: 2,
            start_minute: 1140,
        },
        now,
    )
    .await
    .unwrap();
    maqraa::courses::emails::enqueue_place_changed(
        &mut tx,
        &f.cfg,
        in_person,
        "قاعة الضياء",
        &maqraa::courses::emails::PlaceScope::AllFuture,
        now,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let st1 = f.mails(St1).await;
    for (key, body) in &st1 {
        no_meet(key, body);
    }
    let rescheduled: Vec<&String> = st1
        .iter()
        .filter(|(k, _)| k == "session_rescheduled")
        .map(|(_, b)| b)
        .collect();
    assert_eq!(rescheduled.len(), 2, "{st1:?}");
    assert!(rescheduled
        .iter()
        .any(|b| b.contains(&format!("href=\"{free_join}\""))));
    assert!(rescheduled
        .iter()
        .any(|b| b.contains(&format!("href=\"{series_join}\""))));
    assert!(rescheduled.iter().all(|b| b.contains(SENTENCE_AR)));
    for key in ["series_subscribed", "series_retimed"] {
        let (_, body) = st1
            .iter()
            .find(|(k, _)| k == key)
            .unwrap_or_else(|| panic!("{key}: {st1:?}"));
        assert!(
            body.contains(&series_join) && body.contains(SENTENCE_AR),
            "{key}: {body}"
        );
        assert!(
            body.contains(&format!("/rooms/{series}")),
            "{key}: the series page stays the button"
        );
    }
    let st2 = f.mails(St2).await;
    let (_, place_mail) = st2
        .iter()
        .find(|(k, _)| k == "place_changed")
        .unwrap_or_else(|| panic!("{st2:?}"));
    no_meet("place_changed", place_mail);
    assert!(place_mail.contains(&in_person_join), "{place_mail}");
    assert!(
        !place_mail.contains(SENTENCE_AR),
        "حضوري: the place, not the sentence"
    );

    // The series-choice list (her own seat and the list).
    for w in [St1, St4] {
        let r = f.get("/api/courses/current/series-choice", w).await;
        no_meet(&format!("{w:?} series-choice ({})", r.status), &r.text);
    }
    let r = f.get("/api/courses/current/series-choice", St1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL")
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM courses")
        .execute(&f.pool)
        .await
        .unwrap();
}
