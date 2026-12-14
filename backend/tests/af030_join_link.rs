// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-030 phase B1: the join link (`plans/AF-030-join-link.md`; build notes,
//! contract 2.1-2.3; D1, D4, D7).
//!
//! Fixture: admin A; supervisor S1 over T1; supervisor S2 with no أميرة;
//! teachers T1 (the series' أميرة) and T2; students St1 and St5 (approved
//! seats), St2 (pending), St3 (rejected), St4 (no seat). Free halaqat of T1
//! (no مقرر), except where a course is needed.
//!
//! The HTTP tests place حلقات relative to the real clock, only in states that
//! do not depend on the calendar day (in the window, started, days ahead).
//! "Ended", "cancelled today" and the window edges run through
//! `open_link` with a fixed instant in 2030.
//!
//! `meet_delivery_enabled` is one global setting and the stuck-حلقة job sees
//! every session, so every test holds one lock. Needs `TEST_DATABASE_URL`;
//! without it the tests pass without checking.

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;
use maqraa::api::handlers::join_link::{open_link, JoinAnswer, Refusal};
use maqraa::authz::{Actor, Role, RoleSettings};

const PW: &str = "long-enough-password";
const MUSCAT: chrono_tz::Tz = chrono_tz::Asia::Muscat;
const LINK: &str = "https://meet.google.com/abc-defg-hij";

/// AF-035 (plan 5.8 point 6): the Meet address a student is given carries
/// Google's account hint (`authuser=<her e-mail>`); the address before it is
/// the link. The أميرة and observers get the bare link.
#[track_caller]
fn assert_student_url(url: &Value, link: &str) {
    let url = url.as_str().expect("a Meet address");
    let (base, query) = url.split_once('?').expect("an account hint");
    assert_eq!(base, link);
    assert!(query.starts_with("authuser=") && query.contains("%40"), "{url}");
}

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    A,
    S1,
    S2,
    T1,
    T2,
    St1,
    St2,
    St3,
    St4,
    St5,
    /// AF-038: a مشرفة المنصة (AF-031); not in [`ALL`], so the AF-030
    /// matrices keep their rows.
    P,
}
use Who::*;

const ALL: [Who; 10] = [A, S1, S2, T1, T2, St1, St2, St3, St4, St5];

fn role(w: Who) -> &'static str {
    match w {
        A => "admin",
        S1 | S2 => "supervisor",
        T1 | T2 => "teacher",
        St1 | St2 | St3 | St4 | St5 => "student",
        P => "platform_staff",
    }
}

/// Muscat wall clock → UTC.
fn mct(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
    MUSCAT
        .with_ymd_and_hms(y, m, d, h, min, 0)
        .single()
        .unwrap()
        .with_timezone(&Utc)
}

fn code_of(r: &Reply) -> &str {
    r.json["code"].as_str().unwrap_or("")
}

/// A refusal body holds the code and nothing else.
fn assert_bare(r: &Reply, code: &str) {
    assert_eq!(r.json, json!({ "error": code, "code": code }), "{}", r.text);
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    state: maqraa::api::AppState,
    app: axum::Router,
    ids: HashMap<Who, Uuid>,
    place: Uuid,
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let cfg = default_config();
        let state = state(pool.clone(), cfg.clone());
        let app = app(state.clone());
        let mut ids = HashMap::new();
        for w in ALL.into_iter().chain([P]) {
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
        let inst = format!("af30_{}", &Uuid::new_v4().simple().to_string()[..8]);
        sqlx::query("INSERT INTO institutions (code, name_ar, kind, enabled) VALUES ($1, $2, 'university', FALSE)")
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
        // Every test starts with Meet delivery on (its default).
        sqlx::query("DELETE FROM app_settings WHERE key = 'meet_delivery_enabled' OR starts_with(key, 'role.')")
            .execute(&pool)
            .await
            .unwrap();
        Some(Fx {
            pool,
            cfg,
            state,
            app,
            ids,
            place,
        })
    }

    fn id(&self, w: Who) -> Uuid {
        self.ids[&w]
    }

    fn token(&self, w: Who) -> String {
        maqraa::auth::jwt::create_token(self.id(w), role(w), &self.cfg.jwt_secret).unwrap()
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, w: Who) -> Reply {
        let bearer = format!("Bearer {}", self.token(w));
        call(
            &self.app,
            method,
            uri,
            body,
            &[("authorization", &bearer), ("x-real-ip", "10.30.0.1")],
        )
        .await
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

    /// A free halaqah of `teacher`. `mode`: `afifa`, `meet` (with a pasted
    /// link), `meet_nolink`, `in_person`. Students: St1 and St5 approved,
    /// St2 pending, St3 rejected.
    async fn room(&self, teacher: Who, mode: &str) -> Uuid {
        let id = Uuid::new_v4();
        let (delivery, venue, link, place) = match mode {
            "meet" => ("online", "google_meet", Some(LINK), None),
            "meet_nolink" => ("online", "google_meet", None, None),
            "in_person" => ("in_person", "livekit", None, Some(self.place)),
            _ => ("online", "livekit", None, None),
        };
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, delivery_mode, venue, meet_link, place_id, timezone, is_public) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'Asia/Muscat', true)",
        )
        .bind(id)
        .bind(format!("سلسلة الانضمام {}", &id.simple().to_string()[..4]))
        .bind(self.id(teacher))
        .bind(delivery)
        .bind(venue)
        .bind(link)
        .bind(place)
        .execute(&self.pool)
        .await
        .unwrap();
        for (w, status) in [
            (St1, "approved"),
            (St5, "approved"),
            (St2, "pending"),
            (St3, "rejected"),
        ] {
            sqlx::query(
                "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, $3)",
            )
            .bind(id)
            .bind(self.id(w))
            .bind(status)
            .execute(&self.pool)
            .await
            .unwrap();
        }
        id
    }

    /// A حلقة of 60 minutes at `at`.
    async fn session(&self, room: Uuid, at: DateTime<Utc>, status: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
             VALUES ($1, $2, 60, $3::session_status) RETURNING id",
        )
        .bind(room)
        .bind(at)
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn code(&self, room: Uuid) -> String {
        sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// The dashed form, as in a link.
    async fn link(&self, room: Uuid) -> String {
        let c = self.code(room).await;
        format!("{}-{}", &c[..4], &c[4..])
    }

    async fn join(&self, room: Uuid, w: Who) -> Reply {
        let link = self.link(room).await;
        self.post(&format!("/api/join/{link}"), json!({}), w).await
    }

    async fn status(&self, room: Uuid, w: Who) -> Reply {
        let link = self.link(room).await;
        self.get(&format!("/api/join/{link}/status"), w).await
    }

    async fn actor(&self, w: Who) -> Actor {
        let r = Role::parse(role(w)).unwrap();
        Actor {
            id: self.id(w),
            role: r,
            settings: RoleSettings::for_role(&self.pool, r).await.unwrap(),
        }
    }

    /// The join decision at a moved clock.
    async fn open(
        &self,
        room: Uuid,
        w: Who,
        write: bool,
        now: DateTime<Utc>,
    ) -> Result<JoinAnswer, Refusal> {
        let code = self.code(room).await;
        open_link(
            &self.state,
            self.actor(w).await,
            role(w),
            &code,
            write,
            false,
            now,
        )
        .await
    }

    async fn hits(&self, room: Uuid) -> Vec<(Uuid, Option<Uuid>, String, Option<String>, String)> {
        sqlx::query_as(
            "SELECT user_id, session_id, relation, mode, outcome FROM join_link_hits WHERE room_id = $1 ORDER BY id",
        )
        .bind(room)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// (attended, joined_at, join_clicks, source, status) of her row.
    async fn row(
        &self,
        session: Uuid,
        w: Who,
    ) -> Option<(
        bool,
        Option<DateTime<Utc>>,
        i32,
        Option<String>,
        Option<String>,
    )> {
        sqlx::query_as(
            "SELECT attended, joined_at, join_clicks, attendance_source, status FROM session_attendance \
             WHERE session_id = $1 AND student_id = $2",
        )
        .bind(session)
        .bind(self.id(w))
        .fetch_optional(&self.pool)
        .await
        .unwrap()
    }

    async fn session_status(&self, session: Uuid) -> String {
        sqlx::query_scalar("SELECT status::text FROM sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn set_meet_delivery(&self, on: bool) {
        let r = self
            .put(
                "/api/admin/settings",
                json!({ "meet_delivery_enabled": on }),
                A,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["meet_delivery_enabled"], json!(on));
    }

    /// Puts a participant in the session's live room in memory.
    async fn live(&self, session: Uuid, room: Uuid, teacher: Who, w: Who) {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        // Keep the receiver alive for the test's duration.
        std::mem::forget(_rx);
        self.state
            .rooms
            .join_session(
                session,
                room,
                self.id(teacher),
                self.id(w),
                format!("{w:?}"),
                maqraa::rooms::STUDENT_ROLE.to_string(),
                "student".to_string(),
                tx,
                20,
                "mushaf".to_string(),
            )
            .await
            .unwrap();
    }
}

// ───────────────────────── refusals ─────────────────────────

#[tokio::test]
async fn t_signed_out_is_401() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "afifa").await;
    let link = f.link(room).await;
    let r = call(
        &f.app,
        Method::POST,
        &format!("/api/join/{link}"),
        Some(json!({})),
        &[],
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = call(
        &f.app,
        Method::GET,
        &format!("/api/join/{link}/status"),
        None,
        &[],
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = call(
        &f.app,
        Method::POST,
        &format!("/api/join/{link}"),
        Some(json!({})),
        &[("authorization", "Bearer not-a-token")],
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert!(f.hits(room).await.is_empty());
}

#[tokio::test]
async fn t_unknown_code_is_404_with_a_bare_body() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    for link in [
        "zzzz-zzzz",
        "k7m2-p9x",
        "not-a-code",
        "abcd-efgi",
        "ABCD-1234",
    ] {
        let r = f.post(&format!("/api/join/{link}"), json!({}), St1).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{link}");
        assert_bare(&r, "unknown_link");
        let r = f.get(&format!("/api/join/{link}/status"), St1).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{link}");
        assert_bare(&r, "unknown_link");
    }
    // The dash, spaces and capitals are ignored.
    let room = f.room(T1, "afifa").await;
    let code = f.code(room).await.to_uppercase();
    let r = f
        .post(
            &format!("/api/join/{}%20{}", &code[..4], &code[4..]),
            json!({}),
            St1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.post(&format!("/api/join/{code}"), json!({}), St1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

/// No seat, a pending or rejected request, another أميرة, a مشرفة out of
/// scope: the same bare 403, a log row (relation none) for the POST only.
#[tokio::test]
async fn t_strangers_get_a_bare_403_and_one_log_row() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "meet").await;
    let s = f
        .session(room, Utc::now() - Duration::minutes(5), "in_progress")
        .await;
    for w in [St4, St2, St3, T2, S2] {
        let r = f.join(room, w).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?} {}", r.text);
        assert_bare(&r, "not_enrolled");
        assert!(
            !r.text.contains("meet.google.com") && !r.text.contains("سلسلة"),
            "{w:?}"
        );
        let r = f.status(room, w).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?}");
        assert_bare(&r, "not_enrolled");
    }
    let hits = f.hits(room).await;
    assert_eq!(hits.len(), 5, "one row per POST, none for the status calls");
    for (who, (user, session, relation, mode, outcome)) in [St4, St2, St3, T2, S2].iter().zip(hits)
    {
        assert_eq!(user, f.id(*who));
        assert_eq!(
            (session, relation.as_str(), mode, outcome.as_str()),
            (None, "none", None, "not_enrolled")
        );
    }
    // Nothing written to the sheet for them.
    for w in [St4, St2, St3] {
        assert!(f.row(s, w).await.is_none_or(|r| r.2 == 0), "{w:?}");
    }
}

// ───────────────────────── students ─────────────────────────

/// Afifa room: in the window and not started → wait_start (one click, no
/// arrival); started → enter; twenty status calls write nothing.
#[tokio::test]
async fn t_student_afifa_room_waits_then_enters() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "afifa").await;
    let s = f
        .session(room, Utc::now() - Duration::minutes(5), "scheduled")
        .await;
    let r = f.join(room, St1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["state"], "wait_start");
    assert_eq!(r.json["mode"], "livekit");
    assert_eq!(r.json["relation"], "student");
    assert_eq!(r.json["session"]["id"], json!(s));
    assert_eq!(r.json["session"]["status"], "scheduled");
    assert_eq!(r.json["session"]["timezone"], "Asia/Muscat");
    assert_eq!(r.json["needs_start"], false);
    assert!(r.json["url"].is_null());
    assert!(
        r.json.get("room_id").is_none() && r.json.get("can_manage").is_none(),
        "staff fields: {}",
        r.text
    );
    assert!(r.json["series_title"]
        .as_str()
        .unwrap()
        .starts_with("سلسلة الانضمام"));
    let row = f.row(s, St1).await.unwrap();
    assert_eq!(
        (row.0, row.1, row.2, row.3.as_deref()),
        (false, None, 1, None),
        "a click only"
    );

    // The waiting screen polls: twenty status calls, no row, no click.
    for _ in 0..20 {
        let r = f.status(room, St1).await;
        assert_eq!(r.status, StatusCode::OK);
        assert_eq!(r.json["state"], "wait_start");
    }
    assert_eq!(f.hits(room).await.len(), 1);
    assert_eq!(f.row(s, St1).await.unwrap().2, 1);

    // The أميرة starts it: the page enters the live room.
    sqlx::query("UPDATE sessions SET status = 'in_progress' WHERE id = $1")
        .bind(s)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.status(room, St1).await;
    assert_eq!(
        (r.json["state"].as_str(), r.json["mode"].as_str()),
        (Some("enter"), Some("livekit"))
    );
    assert!(r.json["url"].is_null());
    let r = f.join(room, St1).await;
    assert_eq!(r.json["state"], "enter");
    assert_eq!(r.json["session"]["status"], "in_progress");
    let row = f.row(s, St1).await.unwrap();
    assert_eq!(
        (row.0, row.2),
        (false, 2),
        "the arrival is the live room's, not the link's"
    );
    let hits = f.hits(room).await;
    assert_eq!(hits.len(), 2);
    assert_eq!(
        (
            hits[1].1,
            hits[1].2.as_str(),
            hits[1].3.as_deref(),
            hits[1].4.as_str()
        ),
        (Some(s), "student", Some("livekit"), "enter")
    );
}

/// Meet: the first opening sets the arrival (source meet_click), later ones
/// only count; the address is only in the POST answer.
#[tokio::test]
async fn t_student_meet_is_recorded_and_sent_to_meet() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "meet").await;
    let s = f
        .session(room, Utc::now() + Duration::minutes(10), "scheduled")
        .await;
    let r = f.join(room, St1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        r.json["state"], "enter",
        "a scheduled Meet حلقة in its window: enter"
    );
    assert_eq!(r.json["mode"], "google_meet");
    assert_student_url(&r.json["url"], LINK);
    let (attended, joined, clicks, source, _) = f.row(s, St1).await.unwrap();
    assert!(attended);
    let first = joined.unwrap();
    assert_eq!((clicks, source.as_deref()), (1, Some("meet_click")));

    let r = f.join(room, St1).await;
    assert_student_url(&r.json["url"], LINK);
    let (_, joined, clicks, source, _) = f.row(s, St1).await.unwrap();
    assert_eq!(
        (joined, clicks, source.as_deref()),
        (Some(first), 2, Some("meet_click")),
        "joined_at never moves"
    );

    // The status call never carries the address.
    let r = f.status(room, St1).await;
    assert_eq!(
        (r.json["state"].as_str(), r.json["mode"].as_str()),
        (Some("enter"), Some("google_meet"))
    );
    assert!(r.json["url"].is_null());
    assert!(!r.text.contains("meet.google.com"), "{}", r.text);
    assert_eq!(f.row(s, St1).await.unwrap().2, 2);
    let hits = f.hits(room).await;
    assert_eq!(hits.len(), 2);
    assert!(hits
        .iter()
        .all(|h| h.3.as_deref() == Some("google_meet") && h.4 == "enter"));
}

/// Too early: not open, the opening time, nothing on the sheet; nothing
/// scheduled: none.
#[tokio::test]
async fn t_too_early_and_nothing_scheduled() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "meet").await;
    let at = Utc::now() + Duration::days(3);
    let s = f.session(room, at, "scheduled").await;
    let r = f.join(room, St1).await;
    assert_eq!(r.json["state"], "not_open", "{}", r.text);
    assert_eq!(r.json["mode"], "google_meet");
    let opens: DateTime<Utc> = serde_json::from_value(r.json["opens_at"].clone()).unwrap();
    assert_eq!(
        opens.timestamp_micros(),
        (at - Duration::minutes(15)).timestamp_micros()
    );
    assert!(r.json["url"].is_null());
    assert!(r.json["next"].is_null());
    assert!(
        f.row(s, St1).await.is_none(),
        "nothing written before the window"
    );
    assert_eq!(f.hits(room).await[0].4, "not_open");

    let empty = f.room(T1, "afifa").await;
    let r = f.join(empty, St1).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["state"], "none");
    assert!(r.json["mode"].is_null() && r.json["session"].is_null() && r.json["next"].is_null());
    let h = f.hits(empty).await;
    assert_eq!(
        (h[0].1, h[0].3.as_deref(), h[0].4.as_str()),
        (None, None, "none")
    );
}

/// Ended, cancelled today, two a day and the window edges, at a moved clock.
#[tokio::test]
async fn t_ended_cancelled_and_edges_at_a_moved_clock() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "meet").await;
    // 2030-01-07 (Monday) 10:00 and 16:00 Muscat; next Monday 16:00.
    let morning = f.session(room, mct(2030, 1, 7, 10, 0), "completed").await;
    let afternoon = f.session(room, mct(2030, 1, 7, 16, 0), "scheduled").await;
    let next = f.session(room, mct(2030, 1, 14, 16, 0), "scheduled").await;

    let a = f
        .open(room, St1, true, mct(2030, 1, 7, 12, 0))
        .await
        .unwrap();
    assert_eq!(
        (a.state, a.session.as_ref().map(|s| s.id)),
        ("ended", Some(morning))
    );
    assert_eq!(a.next.as_ref().map(|n| n.id), Some(afternoon));
    assert!(a.url.is_none());
    // 15 minutes before: still closed; at the minute: open.
    let a = f
        .open(room, St1, true, mct(2030, 1, 7, 15, 44))
        .await
        .unwrap();
    assert_eq!(a.state, "ended", "15:44 is before the window");
    assert!(
        f.row(afternoon, St1).await.is_none(),
        "nothing outside the window"
    );
    let a = f
        .open(room, St1, true, mct(2030, 1, 7, 15, 45))
        .await
        .unwrap();
    assert_eq!(a.state, "enter");
    assert_student_url(&json!(a.url), LINK);
    assert_eq!(
        f.row(afternoon, St1).await.unwrap().1,
        Some(mct(2030, 1, 7, 15, 45))
    );
    // End + 30 included; a minute later it has ended.
    let a = f
        .open(room, St5, true, mct(2030, 1, 7, 17, 30))
        .await
        .unwrap();
    assert_eq!(a.state, "enter");
    let a = f
        .open(room, St5, false, mct(2030, 1, 7, 17, 31))
        .await
        .unwrap();
    assert_eq!(
        (a.state, a.session.map(|s| s.id), a.next.map(|n| n.id)),
        ("ended", Some(afternoon), Some(next))
    );
    // Before the week's one: not open, with its opening.
    let a = f
        .open(room, St1, false, mct(2030, 1, 10, 9, 0))
        .await
        .unwrap();
    assert_eq!(
        (a.state, a.opens_at),
        ("not_open", Some(mct(2030, 1, 14, 15, 45)))
    );

    // Cancelled today (from its window on), with the next one; nothing written.
    sqlx::query("UPDATE sessions SET status = 'cancelled' WHERE id = $1")
        .bind(next)
        .execute(&f.pool)
        .await
        .unwrap();
    let later = f.session(room, mct(2030, 1, 21, 16, 0), "scheduled").await;
    let a = f
        .open(room, St1, false, mct(2030, 1, 14, 15, 0))
        .await
        .unwrap();
    assert_eq!(
        (a.state, a.session.map(|s| s.id)),
        ("not_open", Some(later)),
        "before its time"
    );
    let a = f
        .open(room, St1, true, mct(2030, 1, 14, 16, 5))
        .await
        .unwrap();
    assert_eq!(
        (a.state, a.session.map(|s| s.id), a.next.map(|n| n.id)),
        ("cancelled", Some(next), Some(later))
    );
    assert_eq!(a.mode, Some("google_meet"));
    assert!(a.url.is_none());
    assert!(
        f.row(next, St1).await.is_none(),
        "nothing for a cancelled حلقة"
    );
    let outcomes: Vec<String> = f.hits(room).await.into_iter().map(|h| h.4).collect();
    assert_eq!(
        outcomes,
        ["ended", "ended", "enter", "enter", "cancelled"],
        "the status-only opens wrote nothing"
    );
}

/// حضوري: the place and the time; nothing recorded.
#[tokio::test]
async fn t_in_person_shows_the_place() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "in_person").await;
    let s = f
        .session(room, Utc::now() - Duration::minutes(5), "scheduled")
        .await;
    let r = f.join(room, St1).await;
    assert_eq!(r.json["state"], "in_person", "{}", r.text);
    assert_eq!(r.json["mode"], "in_person");
    assert_eq!(r.json["place_name"], "قاعة النور");
    assert_eq!(r.json["session"]["id"], json!(s));
    assert!(f.row(s, St1).await.is_none(), "حضوري: nothing recorded");
    let h = f.hits(room).await;
    assert_eq!(
        (h[0].2.as_str(), h[0].3.as_deref(), h[0].4.as_str()),
        ("student", Some("in_person"), "in_person")
    );
}

// ───────────────────────── staff ─────────────────────────

#[tokio::test]
async fn t_teacher_afifa_room_and_meet_start() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    // Afifa room, not started: wait_start (the page sends her to the حلقة's page).
    let room = f.room(T1, "afifa").await;
    let s = f
        .session(room, Utc::now() - Duration::minutes(2), "scheduled")
        .await;
    let r = f.join(room, T1).await;
    assert_eq!(r.json["state"], "wait_start", "{}", r.text);
    assert_eq!(r.json["relation"], "teacher");
    assert_eq!(r.json["room_id"], json!(room));
    assert_eq!(r.json["can_manage"], true);
    assert_eq!(r.json["needs_start"], false);
    assert_eq!(
        f.session_status(s).await,
        "scheduled",
        "opening the link never starts a حلقة"
    );
    assert!(f.row(s, T1).await.is_none());

    // Meet, scheduled: enter, needs_start, no address until she asks.
    let meet = f.room(T1, "meet").await;
    let m = f
        .session(meet, Utc::now() + Duration::minutes(5), "scheduled")
        .await;
    let r = f.join(meet, T1).await;
    assert_eq!(
        (r.json["state"].as_str(), r.json["mode"].as_str()),
        (Some("enter"), Some("google_meet"))
    );
    assert_eq!(r.json["needs_start"], true);
    assert!(r.json["url"].is_null());
    assert_eq!(f.session_status(m).await, "scheduled");
    // The status call ignores `start`.
    let r = f.status(meet, T1).await;
    assert_eq!(r.json["needs_start"], true);
    // {"start": true}: started, the address given.
    let link = f.link(meet).await;
    let r = f
        .post(&format!("/api/join/{link}"), json!({ "start": true }), T1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["url"], LINK);
    assert_eq!(r.json["needs_start"], false);
    assert_eq!(r.json["session"]["status"], "in_progress");
    assert_eq!(f.session_status(m).await, "in_progress");
    assert!(r.json.get("start_refused").is_none(), "{}", r.text);
    // Review L3: a second Meet حلقة of hers while this one runs: the start is
    // refused and says so; the address is still given.
    let meet2 = f.room(T1, "meet").await;
    let m2 = f
        .session(meet2, Utc::now() + Duration::minutes(5), "scheduled")
        .await;
    let link2 = f.link(meet2).await;
    let r = f
        .post(&format!("/api/join/{link2}"), json!({ "start": true }), T1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        r.json["start_refused"], "session_already_in_progress",
        "{}",
        r.text
    );
    assert_eq!(r.json["url"], LINK);
    assert_eq!(f.session_status(m2).await, "scheduled");
    // Started: the next opening goes straight to Meet.
    let r = f.join(meet, T1).await;
    assert_eq!(
        (r.json["url"].as_str(), r.json["needs_start"].as_bool()),
        (Some(LINK), Some(false))
    );
    assert!(f.row(m, T1).await.is_none(), "no attendance for staff");
    // A student's body `start` is ignored.
    let r = f
        .post(&format!("/api/join/{link}"), json!({ "start": true }), St1)
        .await;
    assert_eq!(r.json["relation"], "student");
    // A body that is not JSON.
    let r = call(
        &f.app,
        Method::POST,
        &format!("/api/join/{link}"),
        None,
        &[("authorization", &format!("Bearer {}", f.token(St5)))],
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "no body at all is fine: {}",
        r.text
    );
}

#[tokio::test]
async fn t_observers_admin_and_supervisor_in_scope() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "meet").await;
    let s = f
        .session(room, Utc::now() - Duration::minutes(5), "in_progress")
        .await;
    for w in [A, S1] {
        let r = f.join(room, w).await;
        assert_eq!(r.status, StatusCode::OK, "{w:?} {}", r.text);
        assert_eq!(r.json["relation"], "observer");
        assert_eq!(r.json["state"], "enter");
        assert_eq!(r.json["url"], LINK, "{w:?}: Meet address for an observer");
        assert_eq!(r.json["room_id"], json!(room));
        assert_eq!(r.json["can_manage"], true, "{w:?}");
        assert!(f.row(s, w).await.is_none(), "{w:?}: no attendance row");
    }
    // Her switch off: she still observes, without managing.
    let r = f
        .put(
            "/api/admin/role-settings",
            json!({ "key": "supervisor_manage", "enabled": false }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.join(room, S1).await;
    assert_eq!(
        (r.json["relation"].as_str(), r.json["can_manage"].as_bool()),
        (Some("observer"), Some(false))
    );
    // Afifa room in progress: the observer enters the live page.
    let afifa = f.room(T1, "afifa").await;
    f.session(afifa, Utc::now() - Duration::minutes(5), "in_progress")
        .await;
    let r = f.join(afifa, A).await;
    assert_eq!(
        (r.json["state"].as_str(), r.json["mode"].as_str()),
        (Some("enter"), Some("livekit"))
    );
    let rel: Vec<String> = f.hits(room).await.into_iter().map(|h| h.2).collect();
    assert_eq!(rel, ["observer", "observer", "observer"]);
    // Leave the global switch as other suites expect it.
    let r = f
        .put(
            "/api/admin/role-settings",
            json!({ "key": "supervisor_manage", "enabled": true }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

#[tokio::test]
async fn t_twenty_posts_a_minute() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "afifa").await;
    for i in 0..20 {
        let r = f.join(room, St5).await;
        assert_eq!(r.status, StatusCode::OK, "call {i}");
    }
    let r = f.join(room, St5).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_bare(&r, "rate_limited");
    // The limit counts unknown codes too, and is per user.
    let r = f.post("/api/join/zzzz-zzzz", json!({}), St5).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(f.join(room, St1).await.status, StatusCode::OK);
    // The status call is never limited.
    assert_eq!(f.status(room, St5).await.status, StatusCode::OK);
    assert_eq!(f.hits(room).await.len(), 21);
}

// ───────────────────────── attendance rules ─────────────────────────

/// A later Meet opening never replaces `livekit` or a teacher's source, nor
/// an earlier arrival.
#[tokio::test]
async fn t_meet_opening_never_downgrades_the_source() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "meet").await;
    let s = f
        .session(room, Utc::now() - Duration::minutes(5), "in_progress")
        .await;
    let earlier = Utc::now() - Duration::minutes(4);
    for (w, source) in [(St1, "livekit"), (St5, "teacher")] {
        sqlx::query(
            "INSERT INTO session_attendance (session_id, student_id, attended, joined_at, attendance_source) \
             VALUES ($1, $2, true, $3, $4)",
        )
        .bind(s)
        .bind(f.id(w))
        .bind(earlier)
        .bind(source)
        .execute(&f.pool)
        .await
        .unwrap();
        let r = f.join(room, w).await;
        assert_student_url(&r.json["url"], LINK);
        let (attended, joined, clicks, src, _) = f.row(s, w).await.unwrap();
        assert!(attended);
        assert_eq!(
            joined.map(|j| j.timestamp_micros()),
            Some(earlier.timestamp_micros()),
            "{w:?}"
        );
        assert_eq!((clicks, src.as_deref()), (1, Some(source)), "{w:?}");
    }
}

/// Migration 077: a first arrival on a sheet nobody confirmed puts a decided
/// row back to undecided; a confirmed sheet keeps what was taken.
#[tokio::test]
async fn t_meet_opening_and_the_077_triggers() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    // Undecided row (placeholder): arrival written, still undecided.
    let room = f.room(T1, "meet").await;
    let s = f
        .session(room, Utc::now() - Duration::minutes(5), "in_progress")
        .await;
    sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended) VALUES ($1, $2, false), ($1, $3, false)")
        .bind(s)
        .bind(f.id(St1))
        .bind(f.id(St5))
        .execute(&f.pool)
        .await
        .unwrap();
    f.join(room, St1).await;
    let (attended, joined, clicks, _, status) = f.row(s, St1).await.unwrap();
    assert_eq!(
        (attended, joined.is_some(), clicks, status),
        (true, true, 1, None)
    );

    // Decided absent, sheet not confirmed: the first arrival makes it undecided.
    sqlx::query(
        "UPDATE session_attendance SET status = 'absent' WHERE session_id = $1 AND student_id = $2",
    )
    .bind(s)
    .bind(f.id(St5))
    .execute(&f.pool)
    .await
    .unwrap();
    f.join(room, St5).await;
    let (attended, joined, _, _, status) = f.row(s, St5).await.unwrap();
    assert_eq!(
        (attended, joined.is_some(), status),
        (true, true, None),
        "back to undecided"
    );

    // Confirmed sheet: what was taken stays.
    let room2 = f.room(T1, "meet").await;
    let c = f
        .session(room2, Utc::now() - Duration::minutes(5), "in_progress")
        .await;
    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended, status) VALUES ($1, $2, false, 'absent')",
    )
    .bind(c)
    .bind(f.id(St1))
    .execute(&f.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE sessions SET attendance_confirmed_at = now(), attendance_confirmed_by = $2 WHERE id = $1")
        .bind(c)
        .bind(f.id(T1))
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.join(room2, St1).await;
    assert_student_url(&r.json["url"], LINK);
    let (attended, _, clicks, _, status) = f.row(c, St1).await.unwrap();
    assert_eq!(
        (attended, clicks, status.as_deref()),
        (false, 1, Some("absent")),
        "a confirmed sheet keeps its mark"
    );
}

// ───────────────────────── Meet in effect ─────────────────────────

#[tokio::test]
async fn t_meet_without_a_link_or_with_the_switch_off_is_the_afifa_room() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    // Mode Meet without a link.
    let nolink = f.room(T1, "meet_nolink").await;
    let s = f
        .session(nolink, Utc::now() - Duration::minutes(5), "scheduled")
        .await;
    let r = f.join(nolink, St1).await;
    assert_eq!(
        (r.json["state"].as_str(), r.json["mode"].as_str()),
        (Some("wait_start"), Some("livekit"))
    );
    let r = f.get(&format!("/api/sessions/{s}"), St1).await;
    assert_eq!(r.json["venue"], "livekit", "{}", r.text);
    assert_eq!(r.json["has_meet_link"], false);
    let r = f
        .get(&format!("/api/sessions/{s}/attendance-sheet"), T1)
        .await;
    assert_eq!(r.json["kind"], "live", "{}", r.text);
    use maqraa::join_link::{session_mode, Mode};
    assert_eq!(session_mode(&f.pool, s).await.unwrap(), Some(Mode::Livekit));
    assert_eq!(session_mode(&f.pool, Uuid::new_v4()).await.unwrap(), None);

    // With a link: Meet everywhere.
    let meet = f.room(T1, "meet").await;
    let m = f
        .session(meet, Utc::now() - Duration::minutes(5), "scheduled")
        .await;
    assert_eq!(f.join(meet, St1).await.json["mode"], "google_meet");
    let r = f.get(&format!("/api/sessions/{m}"), St1).await;
    assert_eq!(
        (r.json["venue"].as_str(), r.json["has_meet_link"].as_bool()),
        (Some("google_meet"), Some(true))
    );
    assert_eq!(
        f.get(&format!("/api/sessions/{m}/attendance-sheet"), T1)
            .await
            .json["kind"],
        "meet"
    );
    assert_eq!(
        session_mode(&f.pool, m).await.unwrap(),
        Some(Mode::GoogleMeet)
    );

    // The admin switch off: every حلقة is the Afifa room; Meet is refused.
    let r = f.get("/api/config", St1).await;
    assert_eq!(r.json["meet_delivery_enabled"], true);
    assert_eq!(r.json["google_meet_enabled"], false, "stays false");
    f.set_meet_delivery(false).await;
    let r = f.get("/api/admin/settings", A).await;
    assert_eq!(r.json["meet_delivery_enabled"], false);
    assert_eq!(
        f.get("/api/config", St1).await.json["meet_delivery_enabled"],
        false
    );
    let r = f.join(meet, St5).await;
    assert_eq!(
        (r.json["state"].as_str(), r.json["mode"].as_str()),
        (Some("wait_start"), Some("livekit"))
    );
    assert!(r.json["url"].is_null());
    let row = f.row(m, St5).await.unwrap();
    assert_eq!(
        (row.0, row.2, row.3),
        (false, 1, None),
        "a room click, not a Meet arrival"
    );
    assert_eq!(
        f.get(&format!("/api/sessions/{m}"), St1).await.json["venue"],
        "livekit"
    );
    assert_eq!(
        f.get(&format!("/api/sessions/{m}/attendance-sheet"), T1)
            .await
            .json["kind"],
        "live"
    );
    assert_eq!(session_mode(&f.pool, m).await.unwrap(), Some(Mode::Livekit));
    let r = f
        .put(
            &format!("/api/rooms/{meet}/venue"),
            json!({ "venue": "google_meet" }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(code_of(&r), "meet_delivery_disabled");
    let r = f.get(&format!("/api/rooms/{meet}/venue"), T1).await;
    assert_eq!(r.json["meet_delivery_enabled"], false);
    // The change is audited.
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'setting_changed' AND target_label = 'meet_delivery_enabled'",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(n >= 1);
    f.set_meet_delivery(true).await;
    assert_eq!(f.join(meet, St5).await.json["mode"], "google_meet");
    // Only the admin changes it.
    let r = f
        .put(
            "/api/admin/settings",
            json!({ "meet_delivery_enabled": false }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

// ───────────────────────── venue endpoints ─────────────────────────

#[tokio::test]
async fn t_room_venue_get_and_put() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "afifa").await;
    // Who reads it.
    for (w, want) in [
        (T1, 200),
        (A, 200),
        (S1, 200),
        (T2, 403),
        (S2, 404),
        (St1, 403),
    ] {
        let r = f.get(&format!("/api/rooms/{room}/venue"), w).await;
        assert_eq!(r.status.as_u16(), want, "{w:?} {}", r.text);
    }
    let r = f.get(&format!("/api/rooms/{room}/venue"), T1).await;
    assert_eq!(
        r.json,
        json!({ "room_id": room, "venue": "livekit", "delivery_mode": "online", "meet_link": null,
                "meet_delivery_enabled": true,
                // AF-035: the source of the link and Afifa's Meet room (none here).
                "meet_link_source": null, "meet_space": null, "meet_create_offered": false })
    );
    // Meet without a link.
    let r = f
        .put(
            &format!("/api/rooms/{room}/venue"),
            json!({ "venue": "google_meet" }),
            T1,
        )
        .await;
    assert_eq!(
        (r.status, code_of(&r)),
        (StatusCode::BAD_REQUEST, "meet_link_required")
    );
    // An invalid link.
    for bad in [
        "http://meet.google.com/abc-defg-hij",
        "https://meet.google.com.evil.example/abc-defg-hij",
        "https://meet.google.com/new",
        "https://zoom.us/j/1",
    ] {
        let r = f
            .put(
                &format!("/api/rooms/{room}/venue"),
                json!({ "venue": "google_meet", "meet_link": bad }),
                T1,
            )
            .await;
        assert_eq!(
            (r.status, code_of(&r)),
            (StatusCode::BAD_REQUEST, "invalid_meet_link"),
            "{bad}"
        );
    }
    // A pasted joining-info text: stored canonical.
    let text =
        "Video call link: https://meet.google.com/ABC-DEFG-HIJ?authuser=0\nOr dial: +1 555 0100";
    let r = f
        .put(
            &format!("/api/rooms/{room}/venue"),
            json!({ "venue": "google_meet", "meet_link": text }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        (r.json["venue"].as_str(), r.json["meet_link"].as_str()),
        (Some("google_meet"), Some(LINK))
    );
    let by: Option<Uuid> = sqlx::query_scalar("SELECT meet_link_set_by FROM rooms WHERE id = $1")
        .bind(room)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(by, Some(f.id(T1)));
    // Absent link: kept. Back to the Afifa room keeps the link.
    let r = f
        .put(
            &format!("/api/rooms/{room}/venue"),
            json!({ "venue": "livekit" }),
            T1,
        )
        .await;
    assert_eq!(
        (r.json["venue"].as_str(), r.json["meet_link"].as_str()),
        (Some("livekit"), Some(LINK))
    );
    let r = f
        .put(
            &format!("/api/rooms/{room}/venue"),
            json!({ "venue": "google_meet" }),
            T1,
        )
        .await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "stored link is enough: {}",
        r.text
    );
    // Clearing the link while on Meet: refused; on the Afifa room: cleared.
    let r = f
        .put(
            &format!("/api/rooms/{room}/venue"),
            json!({ "venue": "google_meet", "meet_link": null }),
            T1,
        )
        .await;
    assert_eq!(code_of(&r), "meet_link_required");
    let r = f
        .put(
            &format!("/api/rooms/{room}/venue"),
            json!({ "venue": "livekit", "meet_link": "" }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.json["meet_link"].is_null());
    // Who may set it.
    for (w, want) in [(T2, 403), (S2, 404), (St1, 403), (A, 200), (S1, 200)] {
        let r = f
            .put(
                &format!("/api/rooms/{room}/venue"),
                json!({ "venue": "livekit" }),
                w,
            )
            .await;
        assert_eq!(r.status.as_u16(), want, "{w:?} {}", r.text);
    }
    // حضوري: no Meet.
    let hall = f.room(T1, "in_person").await;
    let r = f
        .put(
            &format!("/api/rooms/{hall}/venue"),
            json!({ "venue": "google_meet", "meet_link": LINK }),
            T1,
        )
        .await;
    assert_eq!(
        (r.status, code_of(&r)),
        (StatusCode::CONFLICT, "in_person_session")
    );
    // No calendar connection is needed (T1 never connected one), and the
    // audit rows never hold the link.
    let details: Vec<Value> = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'venue_changed' AND target_id = $1 ORDER BY id",
    )
    .bind(room)
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert!(details.len() >= 3, "{details:?}");
    assert!(
        details
            .iter()
            .all(|d| !d.to_string().contains("meet.google.com")),
        "{details:?}"
    );
    assert_eq!(details[0]["link_changed"], true);
}

#[tokio::test]
async fn t_session_venue_get_put_switch_and_series() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "afifa").await;
    let s = f
        .session(room, Utc::now() + Duration::days(2), "scheduled")
        .await;
    let link = f.link(room).await;
    for (w, want) in [
        (T1, 200),
        (A, 200),
        (S1, 200),
        (T2, 403),
        (S2, 404),
        (St1, 403),
    ] {
        let r = f.get(&format!("/api/sessions/{s}/venue"), w).await;
        assert_eq!(r.status.as_u16(), want, "{w:?} {}", r.text);
    }
    let r = f.get(&format!("/api/sessions/{s}/venue"), T1).await;
    assert_eq!(
        r.json,
        json!({ "session_id": s, "status": "scheduled", "venue_override": null, "venue": "livekit",
                "meet_link": null, "room_meet_link": null, "venue_changed_at": null, "join_code": link,
                // AF-035: the source of the link and Afifa's Meet room (none here).
                "meet_link_source": null, "meet_space": null, "meet_create_offered": false })
    );
    // This حلقة on Meet, with its own link.
    let r = f
        .put(
            &format!("/api/sessions/{s}/venue"),
            json!({ "venue": "google_meet" }),
            T1,
        )
        .await;
    assert_eq!(code_of(&r), "meet_link_required");
    let r = f
        .put(
            &format!("/api/sessions/{s}/venue"),
            json!({ "venue": "google_meet", "meet_link": "meet.google.com/xyz-abcd-efg" }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["venue"], "google_meet");
    assert_eq!(r.json["venue_override"], "google_meet");
    assert_eq!(r.json["meet_link"], "https://meet.google.com/xyz-abcd-efg");
    assert_eq!(r.json["switched"], false, "not in progress");
    // The student is sent to this حلقة's own link.
    sqlx::query("UPDATE sessions SET scheduled_at = now() - interval '5 minutes' WHERE id = $1")
        .bind(s)
        .execute(&f.pool)
        .await
        .unwrap();
    assert_student_url(
        &f.join(room, St1).await.json["url"],
        "https://meet.google.com/xyz-abcd-efg"
    );
    // Absent venue keeps the override; null follows the series.
    let r = f
        .put(
            &format!("/api/sessions/{s}/venue"),
            json!({ "meet_link": "meet.google.com/xyz-abcd-efg" }),
            T1,
        )
        .await;
    assert_eq!(r.json["venue_override"], "google_meet");
    // In progress: a change of the mode in effect is a switch.
    sqlx::query("UPDATE sessions SET status = 'in_progress' WHERE id = $1")
        .bind(s)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f
        .put(
            &format!("/api/sessions/{s}/venue"),
            json!({ "venue": null }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        (r.json["venue"].as_str(), r.json["switched"].as_bool()),
        (Some("livekit"), Some(true))
    );
    assert!(r.json["venue_changed_at"].is_string());
    let by: Option<Uuid> =
        sqlx::query_scalar("SELECT venue_changed_by FROM sessions WHERE id = $1")
            .bind(s)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(by, Some(f.id(T1)));
    assert_eq!(
        f.session_status(s).await,
        "in_progress",
        "a switch never ends the حلقة"
    );
    let r = f
        .put(
            &format!("/api/sessions/{s}/venue"),
            json!({ "venue": null }),
            T1,
        )
        .await;
    assert_eq!(r.json["switched"], false, "no change, no switch");
    // Who may set it.
    for (w, want) in [(T2, 403), (S2, 404), (St1, 403)] {
        let r = f
            .put(
                &format!("/api/sessions/{s}/venue"),
                json!({ "venue": null }),
                w,
            )
            .await;
        assert_eq!(r.status.as_u16(), want, "{w:?}");
    }
    // apply_to_series: the series takes the choice and the link.
    let r = f
        .put(
            &format!("/api/sessions/{s}/venue"),
            json!({ "venue": "google_meet", "meet_link": LINK, "apply_to_series": true }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["venue_override"], Value::Null);
    assert_eq!(
        (
            r.json["room_meet_link"].as_str(),
            r.json["meet_link"].as_str()
        ),
        (Some(LINK), None)
    );
    assert_eq!(r.json["venue"], "google_meet");
    let r = f.get(&format!("/api/rooms/{room}/venue"), T1).await;
    assert_eq!(
        (r.json["venue"].as_str(), r.json["meet_link"].as_str()),
        (Some("google_meet"), Some(LINK))
    );
    // apply_to_series without a link: the حلقة's own link goes to the series,
    // so the coming weeks are never on Meet without one.
    let own_only = f.room(T1, "afifa").await;
    let o = f
        .session(own_only, Utc::now() + Duration::days(2), "scheduled")
        .await;
    let own_link = "https://meet.google.com/own-link-abc";
    let r = f
        .put(
            &format!("/api/sessions/{o}/venue"),
            json!({ "venue": "google_meet", "meet_link": own_link }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f
        .put(
            &format!("/api/sessions/{o}/venue"),
            json!({ "venue": "google_meet", "apply_to_series": true }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        (
            r.json["venue"].as_str(),
            r.json["venue_override"].as_str(),
            r.json["meet_link"].as_str(),
            r.json["room_meet_link"].as_str()
        ),
        (Some("google_meet"), None, None, Some(own_link))
    );
    let r = f.get(&format!("/api/rooms/{own_only}/venue"), T1).await;
    assert_eq!(
        (r.json["venue"].as_str(), r.json["meet_link"].as_str()),
        (Some("google_meet"), Some(own_link))
    );
    // Neither the حلقة nor the series has a link: refused.
    let bare = f.room(T1, "afifa").await;
    let b = f
        .session(bare, Utc::now() + Duration::days(2), "scheduled")
        .await;
    let r = f
        .put(
            &format!("/api/sessions/{b}/venue"),
            json!({ "venue": "google_meet", "apply_to_series": true }),
            T1,
        )
        .await;
    assert_eq!(
        (r.status, code_of(&r)),
        (StatusCode::BAD_REQUEST, "meet_link_required")
    );
    assert_eq!(
        f.get(&format!("/api/rooms/{bare}/venue"), T1).await.json["venue"],
        "livekit"
    );
    // A completed حلقة is not changed.
    sqlx::query("UPDATE sessions SET status = 'completed' WHERE id = $1")
        .bind(s)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f
        .put(
            &format!("/api/sessions/{s}/venue"),
            json!({ "venue": "livekit" }),
            T1,
        )
        .await;
    assert_eq!(code_of(&r), "session_completed");
    // حضوري: no Meet for one حلقة either.
    let hall = f.room(T1, "in_person").await;
    let h = f
        .session(hall, Utc::now() + Duration::days(2), "scheduled")
        .await;
    let r = f
        .put(
            &format!("/api/sessions/{h}/venue"),
            json!({ "venue": "google_meet", "meet_link": LINK }),
            T1,
        )
        .await;
    assert_eq!(
        (r.status, code_of(&r)),
        (StatusCode::CONFLICT, "in_person_session")
    );
    let r = f
        .put(
            &format!("/api/sessions/{h}/venue"),
            json!({ "venue": "google_meet", "meet_link": "nope" }),
            T1,
        )
        .await;
    assert_eq!(code_of(&r), "invalid_meet_link");
    // Audit rows without the link.
    let details: Vec<Value> =
        sqlx::query_scalar("SELECT details FROM audit_log WHERE action = 'venue_changed' AND (target_id = $1 OR target_id = $2)")
            .bind(s)
            .bind(room)
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert!(!details.is_empty());
    assert!(
        details
            .iter()
            .all(|d| !d.to_string().contains("meet.google.com")),
        "{details:?}"
    );
}

// ───────────────────────── stuck حلقة ─────────────────────────

#[tokio::test]
async fn t_stuck_sessions_are_completed_in_both_modes_unless_live() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let afifa = f.room(T1, "afifa").await;
    let meet = f.room(T1, "meet").await;
    let busy = f.room(T2, "afifa").await;
    let old = Utc::now() - Duration::minutes(95); // end + 30 = 5 minutes ago
    let a = f.session(afifa, old, "in_progress").await;
    let m = f.session(meet, old, "in_progress").await;
    let b = f.session(busy, old, "in_progress").await;
    let fresh = f
        .session(afifa, Utc::now() + Duration::days(1), "scheduled")
        .await;
    f.live(b, busy, T2, St1).await;

    // Rule 1 does not pick a stuck one (today's, it is "ended"; near
    // midnight it is yesterday's and the next one shows); it does pick a
    // live one running over.
    let r = f.status(afifa, St1).await;
    assert_ne!(r.json["state"], "enter", "{}", r.text);
    if r.json["state"] == "ended" {
        assert_eq!(
            (
                r.json["session"]["id"].clone(),
                r.json["next"]["id"].clone()
            ),
            (json!(a), json!(fresh))
        );
    } else {
        assert_eq!(
            (r.json["state"].as_str(), r.json["session"]["id"].clone()),
            (Some("not_open"), json!(fresh))
        );
    }
    let r = f.status(busy, St1).await;
    assert_eq!(
        (r.json["state"].as_str(), r.json["session"]["id"].clone()),
        (Some("enter"), json!(b))
    );

    let done = maqraa::google::handlers::complete_stale_sessions(&f.state, Utc::now()).await;
    assert!(done.contains(&a) && done.contains(&m), "{done:?}");
    assert!(!done.contains(&b));
    assert_eq!(f.session_status(a).await, "completed");
    assert_eq!(f.session_status(m).await, "completed");
    assert_eq!(
        f.session_status(b).await,
        "in_progress",
        "a room in memory with people is left alone"
    );
    // Not yet past end + 30: left alone.
    let recent = f
        .session(meet, Utc::now() - Duration::minutes(80), "in_progress")
        .await;
    maqraa::google::handlers::complete_stale_sessions(&f.state, Utc::now()).await;
    assert_eq!(f.session_status(recent).await, "in_progress");
    maqraa::google::handlers::complete_stale_sessions(&f.state, Utc::now() + Duration::minutes(11))
        .await;
    assert_eq!(f.session_status(recent).await, "completed");
}

// ───────────────────────── the join link of a room ─────────────────────────

#[tokio::test]
async fn t_join_link_get_and_regenerate() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "afifa").await;
    let link = f.link(room).await;
    for (w, want) in [
        (T1, 200),
        (A, 200),
        (S1, 200),
        (St1, 200),
        (St2, 403),
        (St3, 403),
        (St4, 403),
        (T2, 403),
        (S2, 404),
    ] {
        let r = f.get(&format!("/api/rooms/{room}/join-link"), w).await;
        assert_eq!(r.status.as_u16(), want, "{w:?} {}", r.text);
    }
    let r = f.get(&format!("/api/rooms/{room}/join-link"), St1).await;
    assert_eq!(r.json["display"], json!(link));
    assert_eq!(r.json["code"], json!(link.replace('-', "")));
    assert_eq!(
        r.json["url"],
        json!(format!(
            "{}/j/{link}",
            f.cfg.public_base_url.trim_end_matches('/')
        ))
    );

    // Only the admin replaces it.
    for w in [T1, S1, St1] {
        let r = f
            .post(
                &format!("/api/rooms/{room}/join-link/regenerate"),
                json!({}),
                w,
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?}");
    }
    let r = f
        .post(
            &format!("/api/rooms/{}/join-link/regenerate", Uuid::new_v4()),
            json!({}),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    // Calendar re-sync is queued when the أميرة is connected.
    sqlx::query(
        "INSERT INTO google_credentials (user_id, refresh_token_enc, scopes, status) VALUES ($1, '\\x00', '', 'active')",
    )
    .bind(f.id(T1))
    .execute(&f.pool)
    .await
    .unwrap();
    let r = f
        .post(
            &format!("/api/rooms/{room}/join-link/regenerate"),
            json!({}),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let new = r.json["display"].as_str().unwrap().to_string();
    assert_ne!(new, link);
    assert_eq!(f.link(room).await, new);
    // The old link is unknown; the new one works.
    let r = f.post(&format!("/api/join/{link}"), json!({}), St1).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let r = f.post(&format!("/api/join/{new}"), json!({}), St1).await;
    assert_eq!(r.status, StatusCode::OK);
    let audit: Value = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'join_code_regenerated' AND target_id = $1",
    )
    .bind(room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(audit, json!({ "from": link, "to": new }));
    let jobs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM calendar_sync_jobs WHERE kind = 'room_sync' AND payload->>'room_id' = $1::text",
    )
    .bind(room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(jobs, 1);
}

/// `join_code` in room and session answers only for staff and approved
/// students (contract 2.2).
#[tokio::test]
async fn t_join_code_in_payloads_only_for_staff_and_approved_students() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T1, "afifa").await;
    let link = f.link(room).await;
    let s = f
        .session(room, Utc::now() - Duration::minutes(5), "in_progress")
        .await;
    // The room detail.
    for (w, sees) in [
        (T1, true),
        (A, true),
        (S1, true),
        (St1, true),
        (St2, false),
        (St4, false),
    ] {
        let r = f.get(&format!("/api/rooms/{room}"), w).await;
        assert_eq!(r.status, StatusCode::OK, "{w:?} {}", r.text);
        assert_eq!(
            r.json["join_code"],
            if sees { json!(link) } else { Value::Null },
            "{w:?}"
        );
    }
    // The rooms list (a public room: St4 sees it without the code).
    for (w, sees) in [(T1, true), (St1, true), (St4, false), (St2, false)] {
        let r = f.get("/api/rooms?limit=100", w).await;
        let item = r.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == json!(room))
            .cloned();
        let item = item.unwrap_or_else(|| panic!("{w:?} does not list the room: {}", r.text));
        assert_eq!(
            item["join_code"],
            if sees { json!(link) } else { Value::Null },
            "{w:?}"
        );
    }
    // Session detail and lists.
    for w in [T1, A, S1, St1] {
        let r = f.get(&format!("/api/sessions/{s}"), w).await;
        assert_eq!(r.json["join_code"], json!(link), "{w:?} {}", r.text);
        let r = f.get(&format!("/api/rooms/{room}/sessions"), w).await;
        assert_eq!(r.json[0]["join_code"], json!(link), "{w:?}");
    }
    // The live hub lists every public room's live حلقة: the code only to members.
    for (w, sees) in [(St1, true), (St4, false), (T2, false), (T1, true)] {
        let r = f.get("/api/sessions/live-public", w).await;
        let item = r
            .json
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == json!(s))
            .cloned();
        let item = item.unwrap_or_else(|| panic!("{w:?}: {}", r.text));
        assert_eq!(
            item["join_code"],
            if sees { json!(link) } else { Value::Null },
            "{w:?}"
        );
    }
}

/// The series rows for staff and the student's own seat on «اختاري حلقتك».
#[tokio::test]
async fn t_join_code_in_series_rows_and_her_own_seat() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL")
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM courses")
        .execute(&f.pool)
        .await
        .unwrap();
    let now = Utc::now();
    let course: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on, published_at) \
         VALUES ('مقرر الانضمام', '2026/2027', 'Asia/Muscat', $1, $2, $3, $4, NOW()) RETURNING id",
    )
    .bind(now - Duration::days(10))
    .bind(now + Duration::days(10))
    .bind((now + Duration::days(20)).date_naive())
    .bind((now + Duration::days(200)).date_naive())
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let mut series = Vec::new();
    for _ in 0..2 {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, course_id, delivery_mode, venue, series_state, series_weekday, \
             series_start_minute, series_duration_minutes, requires_approval, is_public, website_listed, timezone, max_students) \
             VALUES ($1, 'سلسلة', $2, $3, 'online', 'livekit', 'confirmed', 6, 1200, 60, false, false, false, 'Asia/Muscat', 15)",
        )
        .bind(id)
        .bind(f.id(T1))
        .bind(course)
        .execute(&f.pool)
        .await
        .unwrap();
        series.push(id);
    }
    let (mine, other) = (series[0], series[1]);
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status, course_id) VALUES ($1, $2, 'approved', $3), ($1, $4, 'pending', $3)")
        .bind(mine)
        .bind(f.id(St1))
        .bind(course)
        .bind(f.id(St2))
        .execute(&f.pool)
        .await
        .unwrap();
    let mine_link = f.link(mine).await;
    // Staff rows.
    for w in [T1, A, S1] {
        let r = f.get(&format!("/api/courses/{course}/series"), w).await;
        assert_eq!(r.status, StatusCode::OK, "{w:?} {}", r.text);
        let row = r
            .json
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == json!(mine))
            .cloned()
            .unwrap();
        assert_eq!(row["join_code"], json!(mine_link), "{w:?}");
    }
    // Her own approved seat carries it; the list of series never does.
    let r = f.get("/api/courses/current/series-choice", St1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["mine"]["id"], json!(mine), "{}", r.text);
    assert_eq!(r.json["mine"]["join_code"], json!(mine_link));
    assert!(r.json["series"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["join_code"].is_null()));
    assert!(!r.text.contains(&f.link(other).await));
    // A pending seat: not yet.
    let r = f.get("/api/courses/current/series-choice", St2).await;
    assert_eq!(r.json["mine"]["id"], json!(mine), "{}", r.text);
    assert!(r.json["mine"]["join_code"].is_null());
    assert!(!r.text.contains(&mine_link));
    // A student without a seat: nothing.
    let r = f.get("/api/courses/current/series-choice", St4).await;
    assert!(!r.text.contains(&mine_link) && !r.text.contains(&f.link(other).await));
    sqlx::query("DELETE FROM rooms WHERE course_id IS NOT NULL")
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM courses")
        .execute(&f.pool)
        .await
        .unwrap();
}

// ───────────────────── AF-038: مشرفة المنصة (AF-031) on the join link ─────────────────────

/// Audit rows of `action` written by `w`.
async fn audit_count(f: &Fx, action: &str, w: Who) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE action = $1 AND actor_id = $2")
        .bind(action)
        .bind(f.id(w))
        .fetch_one(&f.pool)
        .await
        .unwrap()
}

/// AF-038: a مشرفة المنصة is to every series what the admin is
/// (`RoomRelation::Admin`): she observes, may manage, her opening is logged
/// as an observer's and never writes attendance, in every join state.
#[tokio::test]
async fn t_af038_platform_staff_join_answers_like_the_admin() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    // Meet in progress: the Meet address, observer, can manage.
    let room = f.room(T1, "meet").await;
    let s = f
        .session(room, Utc::now() - Duration::minutes(5), "in_progress")
        .await;
    for w in [A, P] {
        let r = f.join(room, w).await;
        assert_eq!(r.status, StatusCode::OK, "{w:?} {}", r.text);
        assert_eq!(r.json["relation"], "observer", "{w:?}");
        assert_eq!(r.json["state"], "enter", "{w:?}");
        assert_eq!(r.json["url"], LINK, "{w:?}");
        assert_eq!(r.json["room_id"], json!(room), "{w:?}");
        assert_eq!(r.json["can_manage"], true, "{w:?}");
        assert!(f.row(s, w).await.is_none(), "{w:?}: no attendance row");
    }
    let r = f.status(room, P).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["state"], "enter");
    let hits = f.hits(room).await;
    assert_eq!(hits.len(), 2, "one opening each, none for the status call");
    assert_eq!((hits[1].0, hits[1].2.as_str()), (f.id(P), "observer"));

    // Afifa room in progress: the live page.
    let afifa = f.room(T1, "afifa").await;
    f.session(afifa, Utc::now() - Duration::minutes(5), "in_progress")
        .await;
    let r = f.join(afifa, P).await;
    assert_eq!(
        (r.json["state"].as_str(), r.json["mode"].as_str(), r.json["relation"].as_str()),
        (Some("enter"), Some("livekit"), Some("observer")),
        "{}",
        r.text
    );
    // Scheduled in the window: she waits for the أميرة, as the admin does.
    let soon = f.room(T1, "afifa").await;
    f.session(soon, Utc::now() + Duration::minutes(5), "scheduled")
        .await;
    for w in [A, P] {
        let r = f.join(soon, w).await;
        assert_eq!(r.json["state"], "wait_start", "{w:?} {}", r.text);
    }
    // Days ahead: not open yet.
    let later = f.room(T1, "afifa").await;
    f.session(later, Utc::now() + Duration::days(3), "scheduled")
        .await;
    let r = f.join(later, P).await;
    assert_eq!(r.json["state"], "not_open", "{}", r.text);
    // In person: the place.
    let hall = f.room(T1, "in_person").await;
    f.session(hall, Utc::now() + Duration::minutes(5), "scheduled")
        .await;
    let r = f.join(hall, P).await;
    assert_eq!(r.json["state"], "in_person", "{}", r.text);
    // A series of another أميرة, out of every supervisor's scope: still hers.
    let other = f.room(T2, "afifa").await;
    f.session(other, Utc::now() + Duration::days(3), "scheduled")
        .await;
    let r = f.join(other, P).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["relation"], "observer");
}

/// AF-038: the reads and writes of AF-030 for a مشرفة المنصة: the link, the
/// venues, the openings, the code in payloads, a series and a حلقة moved
/// to Meet and back, the switch of a حلقة in progress, and «رابط جديد»
/// (`share_links_all`, which she holds).
#[tokio::test]
async fn t_af038_platform_staff_links_venues_and_regenerate() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let room = f.room(T2, "afifa").await;
    let link = f.link(room).await;
    let s = f
        .session(room, Utc::now() + Duration::days(2), "scheduled")
        .await;
    for uri in [
        format!("/api/rooms/{room}/join-link"),
        format!("/api/rooms/{room}/venue"),
        format!("/api/sessions/{s}/venue"),
        format!("/api/sessions/{s}/join-hits"),
        format!("/api/rooms/{room}"),
        format!("/api/sessions/{s}"),
    ] {
        let r = f.get(&uri, P).await;
        assert_eq!(r.status, StatusCode::OK, "{uri} {}", r.text);
    }
    let r = f.get(&format!("/api/rooms/{room}"), P).await;
    assert_eq!(r.json["join_code"], json!(link));
    let r = f.get(&format!("/api/sessions/{s}"), P).await;
    assert_eq!(r.json["join_code"], json!(link));

    // The series to Meet and back.
    let r = f
        .put(
            &format!("/api/rooms/{room}/venue"),
            json!({ "venue": "google_meet", "meet_link": LINK }),
            P,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f
        .put(&format!("/api/rooms/{room}/venue"), json!({ "venue": "livekit" }), P)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(audit_count(&f, "venue_changed", P).await, 2);

    // A حلقة in progress switched to Meet by her.
    let live = f
        .session(room, Utc::now() - Duration::minutes(5), "in_progress")
        .await;
    let r = f
        .put(
            &format!("/api/sessions/{live}/venue"),
            json!({ "venue": "google_meet", "meet_link": LINK }),
            P,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(audit_count(&f, "session_venue_switched", P).await, 1);

    // «رابط جديد»: hers and the admin's; not the أميرة's or her مشرفة's.
    for w in [T2, S1, St1] {
        let r = f
            .post(&format!("/api/rooms/{room}/join-link/regenerate"), json!({}), w)
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?}");
    }
    let r = f
        .post(&format!("/api/rooms/{room}/join-link/regenerate"), json!({}), P)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let new = r.json["display"].as_str().unwrap().to_string();
    assert_ne!(new, link);
    assert_eq!(f.link(room).await, new);
    assert_eq!(audit_count(&f, "join_code_regenerated", P).await, 1);
}

/// AF-038: AF-030's «السماح بالحلقات على Google Meet» is a platform switch
/// (AF-031 plan 2): a مشرفة المنصة reads it and is refused a change, also in
/// a body that mixes it with the support contact she may change; the super
/// admin changes it, with a `setting_changed` row.
#[tokio::test]
async fn t_af038_meet_delivery_switch_is_the_super_admins() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let r = f.get("/api/admin/settings", P).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet_delivery_enabled"], true);
    let email_before = r.json["support_email"].clone();
    for body in [
        json!({ "meet_delivery_enabled": false }),
        json!({ "meet_delivery_enabled": false, "support_email": "help-af038@example.org" }),
    ] {
        let r = f.put("/api/admin/settings", body.clone(), P).await;
        assert_eq!(
            (r.status, code_of(&r)),
            (StatusCode::FORBIDDEN, "app_settings_required"),
            "{body} {}",
            r.text
        );
    }
    let r = f.get("/api/admin/settings", A).await;
    assert_eq!(r.json["meet_delivery_enabled"], true, "nothing written");
    assert_eq!(r.json["support_email"], email_before, "nothing written");
    assert_eq!(audit_count(&f, "setting_changed", P).await, 0);
    // The support contact alone stays hers.
    let r = f
        .put("/api/admin/settings", json!({ "support_email": email_before }), P)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Neither أميرة nor مشرفة الأميرات reads the page.
    for w in [T1, S1] {
        let r = f.get("/api/admin/settings", w).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{w:?}");
    }
    // The super admin.
    let before = audit_count(&f, "setting_changed", A).await;
    f.set_meet_delivery(false).await;
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'setting_changed' AND actor_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(f.id(A))
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(details, json!({ "key": "meet_delivery_enabled", "from": true, "to": false }));
    assert_eq!(audit_count(&f, "setting_changed", A).await, before + 1);
    f.set_meet_delivery(true).await;
}
