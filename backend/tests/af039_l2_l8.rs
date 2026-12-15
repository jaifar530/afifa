// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-030 review L2 and L8 (AF-035 build notes D6, phase A):
//!
//! - L2: the admin's `meet_delivery_enabled` changed with `PUT
//!   /api/admin/settings` moves every running حلقة whose mode in effect
//!   changes through the switch protocol (the `venue-changed` notice, and
//!   towards Meet the close after the grace), as the أميرة's own switch.
//! - L8: on backend start the LiveKit rooms of running Meet حلقات are
//!   deleted.
//!
//! A real server on a local port (the WebSocket needs one), a stand-in
//! LiveKit (wiremock). The admin switch is global: one lock. Needs
//! `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration as StdDuration;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";
const LINK: &str = "https://meet.google.com/abc-defg-hij";

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    A,
    Ps,
    T1,
    St1,
    St2,
}
use Who::*;

fn role(w: Who) -> &'static str {
    match w {
        A => "admin",
        Ps => "platform_staff",
        T1 => "teacher",
        St1 | St2 => "student",
    }
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    state: maqraa::api::AppState,
    app: axum::Router,
    addr: std::net::SocketAddr,
    livekit: wiremock::MockServer,
    ids: HashMap<Who, Uuid>,
}

impl Fx {
    async fn new(livekit_status: u16) -> Option<Fx> {
        let pool = test_pool().await?;
        let livekit = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .respond_with(
                wiremock::ResponseTemplate::new(livekit_status)
                    .insert_header("content-type", "application/protobuf")
                    .set_body_bytes(Vec::<u8>::new()),
            )
            .mount(&livekit)
            .await;
        let mut cfg = default_config();
        cfg.livekit.http_url = livekit.uri();
        let mut state = state(pool.clone(), cfg.clone());
        state.venue_switch_grace = StdDuration::from_millis(400);
        let app = app(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = maqraa::api::router::build_router(state.clone());
        tokio::spawn(async move {
            axum::serve(
                listener,
                router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await
            .unwrap();
        });
        let mut ids = HashMap::new();
        for w in [A, Ps, T1, St1, St2] {
            let (id, _) = insert_password_user(&pool, role(w), PW).await;
            sqlx::query("UPDATE users SET email_verified_at = NOW(), name = $2 WHERE id = $1")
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
            state,
            app,
            addr,
            livekit,
            ids,
        })
    }

    fn id(&self, w: Who) -> Uuid {
        self.ids[&w]
    }

    fn token(&self, w: Who) -> String {
        maqraa::auth::jwt::create_token(self.id(w), role(w), &self.cfg.jwt_secret).unwrap()
    }

    async fn put_setting(&self, on: bool, w: Who) -> Reply {
        let bearer = format!("Bearer {}", self.token(w));
        call(
            &self.app,
            Method::PUT,
            "/api/admin/settings",
            Some(json!({ "meet_delivery_enabled": on })),
            &[("authorization", &bearer), ("x-real-ip", "10.39.2.1")],
        )
        .await
    }

    async fn set_switch_directly(&self, on: bool) {
        sqlx::query(
            "INSERT INTO app_settings (key, value) VALUES ('meet_delivery_enabled', $1) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(Value::Bool(on))
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// A series of T1 (Meet with a pasted link, or the Afifa room) with St1
    /// and St2 on approved seats, and one حلقة in `status`.
    async fn series(&self, meet: bool, status: &str) -> (Uuid, Uuid) {
        let room = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, delivery_mode, venue, meet_link, timezone, is_public) \
             VALUES ($1, $2, $3, 'online', $4, $5, 'Asia/Muscat', true)",
        )
        .bind(room)
        .bind(format!("سلسلة {}", &room.simple().to_string()[..6]))
        .bind(self.id(T1))
        .bind(if meet { "google_meet" } else { "livekit" })
        .bind(meet.then_some(LINK))
        .execute(&self.pool)
        .await
        .unwrap();
        for w in [St1, St2] {
            sqlx::query(
                "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
            )
            .bind(room)
            .bind(self.id(w))
            .execute(&self.pool)
            .await
            .unwrap();
        }
        let session: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
             VALUES ($1, $2, 60, $3::session_status) RETURNING id",
        )
        .bind(room)
        .bind(Utc::now() - Duration::minutes(5))
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        (room, session)
    }

    async fn display_code(&self, room: Uuid) -> String {
        let c: String = sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap();
        format!("{}-{}", &c[..4], &c[4..])
    }

    async fn switched_rows(&self, session: Uuid) -> Vec<(Value, Option<Uuid>)> {
        sqlx::query_as(
            "SELECT details, actor_id FROM audit_log \
             WHERE action = 'session_venue_switched' AND target_id = $1 ORDER BY id",
        )
        .bind(session)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn status(&self, session: Uuid) -> String {
        sqlx::query_scalar("SELECT status::text FROM sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn changed_at(&self, session: Uuid) -> Option<chrono::DateTime<Utc>> {
        sqlx::query_scalar("SELECT venue_changed_at FROM sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn deletes(&self, session: Uuid) -> usize {
        let needle = format!("session-{session}");
        self.livekit
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| {
                r.url.path() == "/twirp/livekit.RoomService/DeleteRoom"
                    && r.body.windows(needle.len()).any(|w| w == needle.as_bytes())
            })
            .count()
    }

    async fn wait_delete(&self, session: Uuid) -> bool {
        for _ in 0..60 {
            if self.deletes(session).await > 0 {
                return true;
            }
            tokio::time::sleep(StdDuration::from_millis(50)).await;
        }
        false
    }

    async fn ws(&self, session: Uuid, w: Who) -> (u16, Option<Value>, TcpStream) {
        let token = self.token(w);
        let addr = self.addr;
        tokio::task::spawn_blocking(move || ws_join(addr, session, &token))
            .await
            .unwrap()
    }
}

// ───────────────────────── WebSocket (raw, as in af030_switch) ─────────────────────────

fn ws_join(
    addr: std::net::SocketAddr,
    session: Uuid,
    token: &str,
) -> (u16, Option<Value>, TcpStream) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(StdDuration::from_secs(5))).unwrap();
    let req = format!(
        "GET /api/ws/session/{session}?token={token} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\n\
         Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    s.write_all(req.as_bytes()).unwrap();
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if s.read(&mut b).unwrap() == 0 {
            break;
        }
        head.push(b[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let code: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    if code != 101 {
        return (code, None, s);
    }
    let first = read_frame(&mut s).and_then(|(_, p)| serde_json::from_slice(&p).ok());
    (code, first, s)
}

fn read_frame(s: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
    let mut h = [0u8; 2];
    s.read_exact(&mut h).ok()?;
    let mut len = (h[1] & 0x7f) as usize;
    if len == 126 {
        let mut l = [0u8; 2];
        s.read_exact(&mut l).ok()?;
        len = u16::from_be_bytes(l) as usize;
    } else if len == 127 {
        let mut l = [0u8; 8];
        s.read_exact(&mut l).ok()?;
        len = u64::from_be_bytes(l) as usize;
    }
    let mut payload = vec![0u8; len];
    s.read_exact(&mut payload).ok()?;
    Some((h[0] & 0x0f, payload))
}

/// Text frames until one matches, or None (timeout, close, end).
fn wait_for(s: &mut TcpStream, pred: impl Fn(&Value) -> bool) -> Option<Value> {
    for _ in 0..50 {
        match read_frame(s)? {
            (8, _) => return None,
            (1, p) => {
                if let Ok(v) = serde_json::from_slice::<Value>(&p) {
                    if pred(&v) {
                        return Some(v);
                    }
                }
            }
            _ => continue,
        }
    }
    None
}

fn send_text(s: &mut TcpStream, text: &str) {
    let payload = text.as_bytes();
    let mask = [0x11u8, 0x22, 0x33, 0x44];
    let mut frame = vec![0x81u8];
    frame.push(0x80 | payload.len() as u8);
    frame.extend_from_slice(&mask);
    frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    s.write_all(&frame).unwrap();
}

/// The connection is still served and got no `venue-changed` before the
/// pong.
fn served_without_notice(s: &mut TcpStream) -> bool {
    send_text(s, r#"{"type":"ping"}"#);
    for _ in 0..50 {
        match read_frame(s) {
            Some((1, p)) => {
                let v: Value = serde_json::from_slice(&p).unwrap_or(Value::Null);
                if v["type"] == "venue-changed" {
                    return false;
                }
                if v["type"] == "pong" {
                    return true;
                }
            }
            Some((8, _)) | None => return false,
            Some(_) => continue,
        }
    }
    false
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

// ───────────────────────── L2 ─────────────────────────

/// The switch turned on with a Meet series running in the Afifa room (the
/// switch was off): its connections get `venue-changed` (google_meet, the
/// join code, no Meet address), the audit row names the admin switch, and
/// after the grace the Afifa room closes with `venue_is_meet` and LiveKit
/// is emptied; the حلقة stays in progress. A running Afifa-room series is
/// not told anything and keeps its room.
#[tokio::test]
async fn t_l2_switch_on_moves_running_meet_series_to_meet() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new(200).await else { return };
    f.set_switch_directly(false).await;
    let (meet_room, meet) = f.series(true, "in_progress").await;
    let (_lk_room, lk) = f.series(false, "in_progress").await;
    let (_, scheduled) = f.series(true, "scheduled").await;
    let display = f.display_code(meet_room).await;

    let (c1, first, mut st1) = f.ws(meet, St1).await;
    assert_eq!(c1, 101, "switch off: the Meet series is in the Afifa room");
    assert_eq!(first.unwrap()["type"], "room-state");
    let (c2, _, mut st2) = f.ws(lk, St2).await;
    assert_eq!(c2, 101);

    // Platform staff may not change the switch (AF-031): nothing moves.
    let r = f.put_setting(true, Ps).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert!(f.switched_rows(meet).await.is_empty());

    let r = f.put_setting(true, A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["meet_delivery_enabled"], true);

    let (got, mut st1) = blocking(move || {
        let got = wait_for(&mut st1, |v| v["type"] == "venue-changed");
        (got, st1)
    })
    .await;
    let v = got.expect("venue-changed on the Meet series");
    assert_eq!(
        v,
        json!({ "type": "venue-changed", "venue": "google_meet", "join_code": display })
    );

    let rows = f.switched_rows(meet).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].0,
        json!({ "from": "livekit", "to": "google_meet", "apply_to_series": false, "by": "admin_switch" })
    );
    assert_eq!(rows[0].1, Some(f.id(A)));
    assert!(f.changed_at(meet).await.is_some());
    // Untouched: the Afifa-room series and the scheduled one.
    assert!(f.switched_rows(lk).await.is_empty());
    assert!(f.changed_at(lk).await.is_none());
    assert!(f.switched_rows(scheduled).await.is_empty());
    let (ok, _st2) = blocking(move || (served_without_notice(&mut st2), st2)).await;
    assert!(
        ok,
        "the Afifa-room series heard nothing and is still served"
    );

    // After the grace: the coded error and the close; LiveKit emptied.
    let (closed, _) = blocking(move || {
        let err = wait_for(&mut st1, |v| {
            v["type"] == "error" && v["code"] == "venue_is_meet"
        });
        (err.is_some(), st1)
    })
    .await;
    assert!(closed, "venue_is_meet after the grace");
    assert!(f.wait_delete(meet).await);
    assert_eq!(f.deletes(lk).await, 0);
    assert_eq!(f.status(meet).await, "in_progress", "the حلقة is not ended");
    // A new WebSocket join is refused the Meet way.
    let (code, first, _s) = f.ws(meet, St2).await;
    assert_eq!(code, 101);
    assert_eq!(first.unwrap()["code"], "venue_is_meet");
}

/// The switch turned off with a Meet series running on Meet: the audit row
/// goes from Meet to the Afifa room, the room opens again (WebSocket and
/// token), nothing is closed. Storing the same value again moves nothing.
#[tokio::test]
async fn t_l2_switch_off_brings_running_meet_series_back() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new(200).await else { return };
    f.set_switch_directly(true).await;
    let (_, meet) = f.series(true, "in_progress").await;
    let (_, lk) = f.series(false, "in_progress").await;
    let (code, first, _s) = f.ws(meet, St1).await;
    assert_eq!(code, 101);
    assert_eq!(
        first.unwrap()["code"],
        "venue_is_meet",
        "on Meet: no Afifa room"
    );

    let r = f.put_setting(false, A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let rows = f.switched_rows(meet).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0["from"], "google_meet");
    assert_eq!(rows[0].0["to"], "livekit");
    assert!(f.switched_rows(lk).await.is_empty());

    let (code, first, mut s) = f.ws(meet, St1).await;
    assert_eq!(code, 101);
    assert_eq!(first.unwrap()["type"], "room-state", "the Afifa room again");
    tokio::time::sleep(StdDuration::from_millis(700)).await;
    assert_eq!(f.deletes(meet).await, 0, "nothing closes on the way back");
    let (ok, _s) = blocking(move || (served_without_notice(&mut s), s)).await;
    assert!(ok);

    // The same value again: no new rows.
    let r = f.put_setting(false, A).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(f.switched_rows(meet).await.len(), 1);
    f.set_switch_directly(true).await;
}

// ───────────────────────── L8 ─────────────────────────

/// On start, the LiveKit rooms of running Meet حلقات are deleted; running
/// Afifa-room حلقات and scheduled Meet ones are left alone; a second run
/// does it again harmlessly; with the switch off nothing is on Meet.
#[tokio::test]
async fn t_l8_start_deletes_livekit_rooms_of_running_meet_sessions() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new(200).await else { return };
    f.set_switch_directly(true).await;
    let (_, meet) = f.series(true, "in_progress").await;
    let (_, lk) = f.series(false, "in_progress").await;
    let (_, sched) = f.series(true, "scheduled").await;
    let ids = maqraa::join_link::switch::close_meet_livekit_rooms_at_start(&f.state).await;
    assert!(ids.contains(&meet));
    assert!(!ids.contains(&lk));
    assert!(!ids.contains(&sched));
    assert_eq!(f.deletes(meet).await, 1);
    assert_eq!(f.deletes(lk).await, 0);
    assert_eq!(f.deletes(sched).await, 0);
    // Idempotent.
    let again = maqraa::join_link::switch::close_meet_livekit_rooms_at_start(&f.state).await;
    assert!(again.contains(&meet));
    assert_eq!(f.deletes(meet).await, 2);
    assert_eq!(f.status(meet).await, "in_progress", "the حلقة is not ended");

    // The switch off: nothing is on Meet.
    f.set_switch_directly(false).await;
    let none = maqraa::join_link::switch::close_meet_livekit_rooms_at_start(&f.state).await;
    assert!(none.is_empty());
    f.set_switch_directly(true).await;
}

/// A LiveKit that answers an error (the room does not exist): the start-up
/// pass only logs and goes on.
#[tokio::test]
async fn t_l8_missing_room_is_fine() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new(404).await else { return };
    f.set_switch_directly(true).await;
    let (_, a) = f.series(true, "in_progress").await;
    let (_, b) = f.series(true, "in_progress").await;
    let ids = maqraa::join_link::switch::close_meet_livekit_rooms_at_start(&f.state).await;
    assert!(ids.contains(&a) && ids.contains(&b));
    assert_eq!(f.deletes(a).await, 1);
    assert_eq!(
        f.deletes(b).await,
        1,
        "an error on one room does not stop the next"
    );
}
