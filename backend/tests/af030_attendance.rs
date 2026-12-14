// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-030 phase B2, item 9: the attendance sheet meets the join link
//! (`plans/AF-030-join-link.md` 6.2 and 7.1; build notes, contract 2.5).
//!
//! - The Meet proposal follows the مقرر's `late_after_minutes` on her first
//!   opening (inclusive at the limit; an opening before the start is on
//!   time; never → absent).
//! - A حلقة switched while it ran uses her earliest arrival, whichever way it
//!   came, in both directions; the sheet carries `venue_switched_at`.
//! - Every row carries `link_openings` and `first_link_opening_at` (the
//!   openings that counted as an arrival: `enter`, `wait_start`).
//! - `GET /api/sessions/{id}/join-hits`: whoever may see the sheet; the log
//!   of the حلقة, oldest first, `[{user_id, name, relation, mode, outcome,
//!   hit_at}]`.
//!
//! Fixture: admin A; supervisor S1 over T1, supervisor S2 with no أميرة;
//! teachers T1 (the series' أميرة) and T2; students St1-St4 (approved
//! seats), St5 (no seat). `meet_delivery_enabled` is one global setting,
//! so every test holds one lock. Needs `TEST_DATABASE_URL`; without it the
//! tests pass without checking.

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, SubsecRound, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;
use maqraa::api::handlers::join_link::open_link;
use maqraa::authz::{Actor, Role, RoleSettings};

const PW: &str = "long-enough-password";
const LINK: &str = "https://meet.google.com/abc-defg-hij";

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
}
use Who::*;

const ALL: [Who; 10] = [A, S1, S2, T1, T2, St1, St2, St3, St4, St5];
const SEATED: [Who; 4] = [St1, St2, St3, St4];

fn role(w: Who) -> &'static str {
    match w {
        A => "admin",
        S1 | S2 => "supervisor",
        T1 | T2 => "teacher",
        St1 | St2 | St3 | St4 | St5 => "student",
    }
}

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn time_of(v: &Value) -> Option<DateTime<Utc>> {
    v.as_str().map(utc)
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    state: maqraa::api::AppState,
    app: axum::Router,
    ids: HashMap<Who, Uuid>,
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let cfg = default_config();
        let mut state = state(pool.clone(), cfg.clone());
        // The delayed room close of a switch is not under test here.
        state.venue_switch_grace = std::time::Duration::from_secs(3600);
        let app = app(state.clone());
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
        // Meet delivery on (its default).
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
            &[("authorization", &bearer), ("x-real-ip", "10.30.9.1")],
        )
        .await
    }

    async fn get(&self, uri: &str, w: Who) -> Reply {
        self.req(Method::GET, uri, None, w).await
    }

    /// Seats for St1-St4 and their rows on the sheet of `session`.
    async fn seat(&self, room: Uuid, session: Uuid) {
        for w in SEATED {
            sqlx::query(
                "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
            )
            .bind(room)
            .bind(self.id(w))
            .execute(&self.pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO session_attendance (session_id, student_id, attended) VALUES ($1, $2, false) \
                 ON CONFLICT DO NOTHING",
            )
            .bind(session)
            .bind(self.id(w))
            .execute(&self.pool)
            .await
            .unwrap();
        }
    }

    /// A confirmed series of T1 on Google Meet (pasted link) in a published
    /// مقرر whose late limit is `late_after`, with one scheduled حلقة of 60
    /// minutes at `at`. Returns (room, session).
    async fn meet_course_series(&self, late_after: i32, at: DateTime<Utc>) -> (Uuid, Uuid) {
        let course: Uuid = sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at, late_after_minutes) \
             VALUES ('مقرر الحضور', '2029/2030', 'Asia/Muscat', '2029-12-01T04:00:00Z', '2029-12-20T04:00:00Z', \
             '2030-01-05', '2030-06-27', NOW(), $1) RETURNING id",
        )
        .bind(late_after)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        let room = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, course_id, delivery_mode, venue, meet_link, series_state, \
             series_weekday, series_start_minute, series_duration_minutes, requires_approval, is_public, \
             website_listed, timezone, max_students) \
             VALUES ($1, $2, $3, $4, 'online', 'google_meet', $5, 'confirmed', 0, 1200, 60, false, false, false, \
             'Asia/Muscat', 15)",
        )
        .bind(room)
        .bind(format!("سلسلة الحضور {}", &room.simple().to_string()[..4]))
        .bind(self.id(T1))
        .bind(course)
        .bind(LINK)
        .execute(&self.pool)
        .await
        .unwrap();
        let session = self.session(room, at, "scheduled").await;
        self.seat(room, session).await;
        (room, session)
    }

    /// A free halaqah of T1 in the Afifa room with one حلقة at `at`.
    async fn free_room(&self, at: DateTime<Utc>, status: &str) -> (Uuid, Uuid) {
        let room = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, delivery_mode, venue, timezone, is_public) \
             VALUES ($1, $2, $3, 'online', 'livekit', 'Asia/Muscat', true)",
        )
        .bind(room)
        .bind(format!("حلقة حرة {}", &room.simple().to_string()[..4]))
        .bind(self.id(T1))
        .execute(&self.pool)
        .await
        .unwrap();
        let session = self.session(room, at, status).await;
        self.seat(room, session).await;
        (room, session)
    }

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

    async fn actor(&self, w: Who) -> Actor {
        let r = Role::parse(role(w)).unwrap();
        Actor {
            id: self.id(w),
            role: r,
            settings: RoleSettings::for_role(&self.pool, r).await.unwrap(),
        }
    }

    /// `POST /api/join/{code}` by `w` at a moved clock; returns the state.
    async fn open_at(&self, room: Uuid, w: Who, now: DateTime<Utc>) -> String {
        let code: String = sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap();
        match open_link(
            &self.state,
            self.actor(w).await,
            role(w),
            &code,
            true,
            false,
            now,
        )
        .await
        {
            Ok(a) => a.state.to_string(),
            Err(_) => "refused".to_string(),
        }
    }

    async fn sheet(&self, session: Uuid) -> Value {
        let r = self
            .get(&format!("/api/sessions/{session}/attendance-sheet"), T1)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r.json
    }

    async fn set_venue(&self, session: Uuid, body: Value) {
        let r = self
            .req(
                Method::PUT,
                &format!("/api/sessions/{session}/venue"),
                Some(body),
                T1,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["switched"], true, "{}", r.text);
    }

    /// The sheet row of `w`.
    fn row<'a>(&self, sheet: &'a Value, w: Who) -> &'a Value {
        let id = self.id(w).to_string();
        sheet["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["student_id"] == json!(id))
            .unwrap_or_else(|| panic!("no row for {w:?}: {sheet}"))
    }
}

/// The Meet proposal on her first opening with the مقرر's limit (15 here):
/// before the start → present, at the limit → present, a second after →
/// late, never → absent. Openings outside the window (`not_open`) are logged
/// but are not openings on the sheet.
#[tokio::test]
async fn t_meet_proposal_follows_the_course_late_limit() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let t0 = utc("2030-01-06T16:00:00Z");
    let (room, s) = f.meet_course_series(15, t0).await;

    // St3 too early (the window opens 15 minutes before): logged, not counted.
    assert_eq!(
        f.open_at(room, St3, t0 - Duration::minutes(20)).await,
        "not_open"
    );
    assert_eq!(
        f.open_at(room, St1, t0 - Duration::minutes(10)).await,
        "enter"
    );
    assert_eq!(
        f.open_at(room, St2, t0 + Duration::minutes(15)).await,
        "enter"
    );
    assert_eq!(
        f.open_at(room, St3, t0 + Duration::minutes(15) + Duration::seconds(1))
            .await,
        "enter"
    );
    assert_eq!(
        f.open_at(room, St1, t0 + Duration::minutes(30)).await,
        "enter"
    );

    let sheet = f.sheet(s).await;
    assert_eq!(sheet["kind"], "meet", "{sheet}");
    assert_eq!(sheet["late_after_minutes"], 15);
    assert!(sheet["venue_switched_at"].is_null(), "never switched");
    assert!(sheet.as_object().unwrap().contains_key("venue_switched_at"));

    let expect = [
        (St1, "present", 2, Some(t0 - Duration::minutes(10))),
        (St2, "present", 1, Some(t0 + Duration::minutes(15))),
        (
            St3,
            "late",
            1,
            Some(t0 + Duration::minutes(15) + Duration::seconds(1)),
        ),
        (St4, "absent", 0, None),
    ];
    for (w, proposed, openings, first) in expect {
        let row = f.row(&sheet, w);
        assert_eq!(row["proposed"], proposed, "{w:?}: {row}");
        assert_eq!(row["link_openings"], openings, "{w:?}: {row}");
        assert_eq!(
            time_of(&row["first_link_opening_at"]),
            first,
            "{w:?}: {row}"
        );
        assert!(row
            .as_object()
            .unwrap()
            .contains_key("first_link_opening_at"));
    }
    // The arrival is the first opening; the count includes the second.
    assert_eq!(
        time_of(&f.row(&sheet, St1)["joined_at"]),
        Some(t0 - Duration::minutes(10))
    );
    assert_eq!(f.row(&sheet, St1)["join_clicks"], 2);

    // The series moves to the Afifa room afterwards (not a switch: the
    // حلقة is not running). The sheet follows the mode in effect now
    // (`live`), so her Meet openings are no longer openings on it; her
    // arrival, her clicks and the proposals stay (display only).
    sqlx::query("UPDATE rooms SET venue = 'livekit' WHERE id = $1")
        .bind(room)
        .execute(&f.pool)
        .await
        .unwrap();
    let sheet = f.sheet(s).await;
    assert_eq!(sheet["kind"], "live", "{sheet}");
    assert!(sheet["venue_switched_at"].is_null());
    let st1 = f.row(&sheet, St1);
    assert_eq!(st1["link_openings"], 0, "{st1}");
    assert!(st1["first_link_opening_at"].is_null());
    assert_eq!(time_of(&st1["joined_at"]), Some(t0 - Duration::minutes(10)));
    assert_eq!(st1["join_clicks"], 2);
    for (w, proposed) in [
        (St1, "present"),
        (St2, "present"),
        (St3, "late"),
        (St4, "absent"),
    ] {
        assert_eq!(f.row(&sheet, w)["proposed"], proposed, "{w:?}");
    }

    // A free halaqah on Meet uses the default limit of 10 minutes.
    let (free, fs) = f.free_room(t0 + Duration::days(1), "scheduled").await;
    sqlx::query("UPDATE rooms SET venue = 'google_meet', meet_link = $2 WHERE id = $1")
        .bind(free)
        .bind(LINK)
        .execute(&f.pool)
        .await
        .unwrap();
    let t1 = t0 + Duration::days(1);
    assert_eq!(
        f.open_at(free, St1, t1 + Duration::minutes(10)).await,
        "enter"
    );
    assert_eq!(
        f.open_at(free, St2, t1 + Duration::minutes(11)).await,
        "enter"
    );
    let sheet = f.sheet(fs).await;
    assert_eq!(
        (sheet["kind"].as_str(), sheet["late_after_minutes"].as_i64()),
        (Some("meet"), Some(10))
    );
    assert_eq!(f.row(&sheet, St1)["proposed"], "present");
    assert_eq!(f.row(&sheet, St2)["proposed"], "late");
    assert_eq!(f.row(&sheet, St3)["proposed"], "absent");
}

/// A حلقة switched while it ran: one rule for both halves, her earliest
/// arrival whichever way it came; the sheet carries `venue_switched_at`.
/// The openings on the sheet are those in the mode it is held in now, so a
/// Meet sheet shows her room entry, then her Meet openings (plan 6.2:
/// «دخلت الغرفة 16:01، ثم فتحت رابط Meet 16:25»), and «لم تفتح الرابط» for a
/// student who stayed in the room.
#[tokio::test]
async fn t_switched_session_uses_the_earliest_arrival_either_way() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    // Whole seconds: the database keeps microseconds.
    let t0 = (Utc::now() - Duration::minutes(20)).trunc_subsecs(0);
    let (room, s) = f.free_room(t0, "in_progress").await;

    // St1 opens the link a minute in and enters the Afifa room a minute
    // later (the room entry as the WebSocket join writes it); St3 opens it
    // 11 minutes in and enters at 12.
    for (w, opened, entered) in [
        (St1, t0 + Duration::minutes(1), t0 + Duration::minutes(2)),
        (St3, t0 + Duration::minutes(11), t0 + Duration::minutes(12)),
    ] {
        assert_eq!(f.open_at(room, w, opened).await, "enter");
        sqlx::query(
            "UPDATE session_attendance SET attended = true, joined_at = $3, attendance_source = 'livekit' \
             WHERE session_id = $1 AND student_id = $2",
        )
        .bind(s)
        .bind(f.id(w))
        .bind(entered)
        .execute(&f.pool)
        .await
        .unwrap();
    }
    let sheet = f.sheet(s).await;
    assert_eq!(sheet["kind"], "live");
    assert!(sheet["venue_switched_at"].is_null());
    assert_eq!(f.row(&sheet, St1)["link_openings"], 1);
    assert_eq!(
        time_of(&f.row(&sheet, St1)["first_link_opening_at"]),
        Some(t0 + Duration::minutes(1))
    );
    assert_eq!(f.row(&sheet, St1)["proposed"], "present");
    assert_eq!(f.row(&sheet, St3)["proposed"], "late");

    // The أميرة moves the running حلقة to Meet.
    f.set_venue(s, json!({ "venue": "google_meet", "meet_link": LINK }))
        .await;
    let switched_at: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT venue_changed_at FROM sessions WHERE id = $1")
            .bind(s)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert!(switched_at.is_some());

    // St1 and St2 open the link now (about 20 minutes after the start); St3
    // stays in the room and never opens it again.
    let now = Utc::now().trunc_subsecs(0);
    assert_eq!(f.open_at(room, St1, now).await, "enter");
    assert_eq!(f.open_at(room, St2, now).await, "enter");

    let sheet = f.sheet(s).await;
    assert_eq!(sheet["kind"], "meet", "{sheet}");
    assert_eq!(time_of(&sheet["venue_switched_at"]), switched_at);
    let st1 = f.row(&sheet, St1);
    assert_eq!(st1["proposed"], "present", "her room arrival stands: {st1}");
    assert_eq!(
        st1["attendance_source"], "livekit",
        "the source stays the room"
    );
    assert_eq!(time_of(&st1["joined_at"]), Some(t0 + Duration::minutes(2)));
    assert_eq!(st1["link_openings"], 1, "her Meet openings only: {st1}");
    assert_eq!(time_of(&st1["first_link_opening_at"]), Some(now));
    assert_eq!(st1["join_clicks"], 2, "every opening is still a click");
    let st2 = f.row(&sheet, St2);
    assert_eq!(st2["proposed"], "late", "first arrival 20 minutes in");
    assert_eq!(st2["attendance_source"], "meet_click");
    assert_eq!(st2["link_openings"], 1);
    let st3 = f.row(&sheet, St3);
    assert_eq!(
        st3["proposed"], "late",
        "her room arrival stands on a Meet sheet"
    );
    assert_eq!(st3["link_openings"], 0, "she never opened Meet: {st3}");
    assert!(st3["first_link_opening_at"].is_null());
    assert_eq!(f.row(&sheet, St4)["proposed"], "absent");

    // Back to the Afifa room: the same arrivals, the same proposals; the
    // openings are those of the room link again.
    f.set_venue(s, json!({ "venue": "livekit" })).await;
    let sheet = f.sheet(s).await;
    assert_eq!(sheet["kind"], "live", "{sheet}");
    assert!(time_of(&sheet["venue_switched_at"]) >= switched_at);
    for (w, proposed) in [
        (St1, "present"),
        (St2, "late"),
        (St3, "late"),
        (St4, "absent"),
    ] {
        assert_eq!(f.row(&sheet, w)["proposed"], proposed, "{w:?}");
    }
    assert_eq!(
        time_of(&f.row(&sheet, St1)["first_link_opening_at"]),
        Some(t0 + Duration::minutes(1))
    );
    assert_eq!(f.row(&sheet, St2)["link_openings"], 0);
    // An opening of the link on the Afifa room is logged and counted; her
    // arrival is still the Meet opening.
    let later = Utc::now().trunc_subsecs(0);
    assert_eq!(f.open_at(room, St2, later).await, "enter");
    let sheet = f.sheet(s).await;
    let st2 = f.row(&sheet, St2);
    assert_eq!(st2["link_openings"], 1);
    assert_eq!(time_of(&st2["first_link_opening_at"]), Some(later));
    assert_eq!(time_of(&st2["joined_at"]), Some(now));
    assert_eq!(st2["proposed"], "late");
}

/// `GET /api/sessions/{id}/join-hits`: whoever may see the sheet; the log of
/// the حلقة, oldest first, in the contract's shape.
#[tokio::test]
async fn t_join_hits_access_and_shape() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let t0 = utc("2030-02-03T16:00:00Z");
    let (room, s) = f.meet_course_series(10, t0).await;

    assert_eq!(
        f.open_at(room, St3, t0 - Duration::minutes(30)).await,
        "not_open"
    );
    assert_eq!(
        f.open_at(room, T1, t0 - Duration::minutes(5)).await,
        "enter"
    );
    assert_eq!(
        f.open_at(room, St1, t0 - Duration::minutes(1)).await,
        "enter"
    );
    assert_eq!(f.open_at(room, A, t0 + Duration::minutes(3)).await, "enter");
    // A student without a seat: logged without a حلقة, not in this list.
    assert_eq!(
        f.open_at(room, St5, t0 + Duration::minutes(4)).await,
        "refused"
    );

    let url = format!("/api/sessions/{s}/join-hits");
    for w in [T1, S1, A] {
        let r = f.get(&url, w).await;
        assert_eq!(r.status, StatusCode::OK, "{w:?}: {}", r.text);
    }
    for (w, status) in [
        (T2, StatusCode::FORBIDDEN),
        (St1, StatusCode::FORBIDDEN),
        (S2, StatusCode::NOT_FOUND),
    ] {
        let r = f.get(&url, w).await;
        assert_eq!(r.status, status, "{w:?}: {}", r.text);
        assert!(!r.text.contains("hit_at"), "{w:?}: {}", r.text);
    }
    let r = f
        .get(&format!("/api/sessions/{}/join-hits", Uuid::new_v4()), T1)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let r = call(
        &f.app,
        Method::GET,
        &url,
        None,
        &[("x-real-ip", "10.30.9.2")],
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    let r = f.get(&url, T1).await;
    let hits = r.json.as_array().unwrap();
    // (user_id, name, relation, mode, outcome, hit_at)
    type Hit<'a> = (
        Uuid,
        &'a str,
        &'a str,
        Option<&'a str>,
        &'a str,
        DateTime<Utc>,
    );
    let got: Vec<Hit> = hits
        .iter()
        .map(|h| {
            let keys: Vec<&str> = h.as_object().unwrap().keys().map(String::as_str).collect();
            let mut keys = keys;
            keys.sort_unstable();
            assert_eq!(
                keys,
                ["hit_at", "mode", "name", "outcome", "relation", "user_id"],
                "{h}"
            );
            (
                h["user_id"].as_str().unwrap().parse().unwrap(),
                h["name"].as_str().unwrap(),
                h["relation"].as_str().unwrap(),
                h["mode"].as_str(),
                h["outcome"].as_str().unwrap(),
                time_of(&h["hit_at"]).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                f.id(St3),
                "St3",
                "student",
                Some("google_meet"),
                "not_open",
                t0 - Duration::minutes(30)
            ),
            (
                f.id(T1),
                "T1",
                "teacher",
                Some("google_meet"),
                "enter",
                t0 - Duration::minutes(5)
            ),
            (
                f.id(St1),
                "St1",
                "student",
                Some("google_meet"),
                "enter",
                t0 - Duration::minutes(1)
            ),
            (
                f.id(A),
                "A",
                "observer",
                Some("google_meet"),
                "enter",
                t0 + Duration::minutes(3)
            ),
        ],
        "{}",
        r.text
    );
    // Never the Meet address.
    assert!(!r.text.contains("meet.google.com"), "{}", r.text);

    // The sheet counts only St1's opening (the others are staff or too early).
    let sheet = f.sheet(s).await;
    assert_eq!(f.row(&sheet, St1)["link_openings"], 1);
    assert_eq!(f.row(&sheet, St3)["link_openings"], 0);
    assert!(f.row(&sheet, St3)["first_link_opening_at"].is_null());
}
