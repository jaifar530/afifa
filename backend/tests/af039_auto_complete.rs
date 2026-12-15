// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-039: a start completes the أميرة's forgotten حلقة (still `in_progress`
//! past its scheduled end) through the ordinary end, and refuses the start
//! when one is still inside its time (build notes 1.4 "AF-039", D5).
//!
//! A real server on a local port (the WebSocket needs one) and a stand-in
//! LiveKit (wiremock; records DeleteRoom). Every user is new per test, so the
//! tests never see each other's حلقات; one lock keeps them sequential anyway.
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration as StdDuration;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, Utc};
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
    T1,
    T2,
    St1,
    St2,
}
use Who::*;

fn role(w: Who) -> &'static str {
    match w {
        T1 | T2 => "teacher",
        St1 | St2 => "student",
    }
}

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    addr: std::net::SocketAddr,
    livekit: wiremock::MockServer,
    ids: HashMap<Who, Uuid>,
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let livekit = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .respond_with(
                wiremock::ResponseTemplate::new(200)
                    .insert_header("content-type", "application/protobuf")
                    .set_body_bytes(Vec::<u8>::new()),
            )
            .mount(&livekit)
            .await;
        let mut cfg = default_config();
        cfg.livekit.http_url = livekit.uri();
        let state = state(pool.clone(), cfg.clone());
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
        for w in [T1, T2, St1, St2] {
            let (id, _) = insert_password_user(&pool, role(w), PW).await;
            sqlx::query("UPDATE users SET email_verified_at = NOW(), name = $2 WHERE id = $1")
                .bind(id)
                .bind(format!("{w:?}"))
                .execute(&pool)
                .await
                .unwrap();
            ids.insert(w, id);
        }
        // The admin's Meet switch at its default (on).
        sqlx::query("DELETE FROM app_settings WHERE key = 'meet_delivery_enabled'")
            .execute(&pool)
            .await
            .unwrap();
        Some(Fx {
            pool,
            cfg,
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

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, w: Who) -> Reply {
        let bearer = format!("Bearer {}", self.token(w));
        call(
            &self.app,
            method,
            uri,
            body,
            &[("authorization", &bearer), ("x-real-ip", "10.39.0.1")],
        )
        .await
    }

    /// A series of `teacher` (Afifa room, or Meet with a pasted link), with
    /// St1 and St2 on approved seats.
    async fn room(&self, teacher: Who, meet: bool) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, delivery_mode, venue, meet_link, timezone, is_public) \
             VALUES ($1, $2, $3, 'online', $4, $5, 'Asia/Muscat', true)",
        )
        .bind(id)
        .bind(format!("سلسلة {}", &id.simple().to_string()[..6]))
        .bind(self.id(teacher))
        .bind(if meet { "google_meet" } else { "livekit" })
        .bind(meet.then_some(LINK))
        .execute(&self.pool)
        .await
        .unwrap();
        for w in [St1, St2] {
            sqlx::query(
                "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
            )
            .bind(id)
            .bind(self.id(w))
            .execute(&self.pool)
            .await
            .unwrap();
        }
        id
    }

    /// A حلقة of 60 minutes at `at` in `status`.
    async fn session(&self, room: Uuid, at: DateTime<Utc>, status: &str, title: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO sessions (room_id, title, scheduled_at, duration_minutes, status) \
             VALUES ($1, $2, $3, 60, $4::session_status) RETURNING id",
        )
        .bind(room)
        .bind(title)
        .bind(at)
        .bind(status)
        .fetch_one(&self.pool)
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

    async fn start(&self, session: Uuid, w: Who) -> Reply {
        self.req(
            Method::PUT,
            &format!("/api/sessions/{session}"),
            Some(json!({ "status": "in_progress" })),
            w,
        )
        .await
    }

    async fn join_start(&self, room: Uuid, w: Who) -> Reply {
        let c: String = sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap();
        self.req(
            Method::POST,
            &format!("/api/join/{}-{}", &c[..4], &c[4..]),
            Some(json!({ "start": true })),
            w,
        )
        .await
    }

    /// The `session_auto_completed` rows of `session`: (details, actor_id).
    async fn audit(&self, session: Uuid) -> Vec<(Value, Option<Uuid>)> {
        sqlx::query_as(
            "SELECT details, actor_id FROM audit_log \
             WHERE action = 'session_auto_completed' AND target_id = $1 ORDER BY id",
        )
        .bind(session)
        .fetch_all(&self.pool)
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

// ───────────────────────── tests ─────────────────────────

/// The session PUT: a forgotten حلقة (ended an hour ago, two people still
/// connected) is completed through the ordinary end: status, `session-ended`
/// on its WebSocket, the LiveKit room deleted, the audit row with the reason,
/// the new حلقة's id and the count; the answer names it in `ended_previous`.
/// Another أميرة's forgotten حلقة, and her own cancelled and completed ones,
/// are untouched.
#[tokio::test]
async fn t_put_start_completes_the_forgotten_one() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let now = Utc::now();
    let old_room = f.room(T1, false).await;
    let old = f
        .session(
            old_room,
            now - Duration::hours(2),
            "in_progress",
            "الحلقة المنسية",
        )
        .await;
    let cancelled = f
        .session(old_room, now - Duration::hours(5), "cancelled", "ملغاة")
        .await;
    let done = f
        .session(old_room, now - Duration::hours(8), "completed", "منتهية")
        .await;
    let other_room = f.room(T2, false).await;
    let other = f
        .session(
            other_room,
            now - Duration::hours(2),
            "in_progress",
            "حلقة أخرى",
        )
        .await;
    let new_room = f.room(T1, false).await;
    let new = f
        .session(new_room, now - Duration::minutes(1), "scheduled", "الجديدة")
        .await;

    // Two people still in the forgotten room.
    let (c1, first, mut t1) = f.ws(old, T1).await;
    assert_eq!(c1, 101);
    assert_eq!(first.unwrap()["type"], "room-state");
    let (c2, _, mut st1) = f.ws(old, St1).await;
    assert_eq!(c2, 101);

    let r = f.start(new, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["id"], json!(new));
    assert_eq!(r.json["status"], "in_progress");
    assert_eq!(r.json["ended_previous"]["id"], json!(old), "{}", r.text);
    assert_eq!(r.json["ended_previous"]["title"], "الحلقة المنسية");
    let at: DateTime<Utc> =
        serde_json::from_value(r.json["ended_previous"]["scheduled_at"].clone()).unwrap();
    assert!((at - (now - Duration::hours(2))).num_seconds().abs() <= 1);

    assert_eq!(f.status(old).await, "completed");
    assert_eq!(f.status(new).await, "in_progress");
    // Untouched: another أميرة's, and her own cancelled and completed ones.
    assert_eq!(f.status(other).await, "in_progress");
    assert_eq!(f.status(cancelled).await, "cancelled");
    assert_eq!(f.status(done).await, "completed");
    assert!(f.audit(other).await.is_empty());
    assert!(f.audit(cancelled).await.is_empty());

    let audit = f.audit(old).await;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].0["reason"], "next_started");
    assert_eq!(audit[0].0["new_session_id"], json!(new));
    assert_eq!(audit[0].0["connected"], 2);
    assert_eq!(audit[0].1, Some(f.id(T1)), "written as the أميرة");

    // Both connections hear the end; the LiveKit room is deleted.
    for (w, mut s) in [
        (T1, t1.try_clone().unwrap()),
        (St1, st1.try_clone().unwrap()),
    ] {
        let got =
            tokio::task::spawn_blocking(move || wait_for(&mut s, |v| v["type"] == "session-ended"))
                .await
                .unwrap();
        assert!(got.is_some(), "{w:?} got no session-ended");
    }
    assert!(
        f.wait_delete(old).await,
        "LiveKit DeleteRoom for the forgotten حلقة"
    );
    assert_eq!(f.deletes(new).await, 0);
    let _ = t1.flush();
    let _ = st1.flush();
}

/// One still inside its time (it ends in a minute) blocks the start: 409
/// `session_already_in_progress` with its id; nothing changes, no audit row.
#[tokio::test]
async fn t_inside_its_time_refuses_the_start() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let now = Utc::now();
    let a = f.room(T1, false).await;
    let running = f
        .session(a, now - Duration::minutes(59), "in_progress", "جارية")
        .await;
    let b = f.room(T1, false).await;
    let new = f.session(b, now, "scheduled", "التالية").await;
    let r = f.start(new, T1).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.json["code"], "session_already_in_progress");
    assert_eq!(r.json["active_session_id"], json!(running));
    assert_eq!(f.status(running).await, "in_progress");
    assert_eq!(f.status(new).await, "scheduled");
    assert!(f.audit(running).await.is_empty());
    assert_eq!(f.deletes(running).await, 0);

    // A forgotten one and a running one together: still refused, and the
    // forgotten one is left as it is (nothing changes on a refusal).
    let c = f.room(T1, false).await;
    let forgotten = f
        .session(c, now - Duration::hours(3), "in_progress", "منسية")
        .await;
    let r = f.start(new, T1).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(f.status(forgotten).await, "in_progress");
    assert!(f.audit(forgotten).await.is_empty());

    // Starting the running one again is not a new start (no check at all).
    let r = f.start(running, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(r.json["ended_previous"].is_null());
}

/// Two forgotten حلقات: both completed, two audit rows, `ended_previous`
/// names the later one. A start with nothing forgotten answers null.
#[tokio::test]
async fn t_two_forgotten_ones() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let now = Utc::now();
    let a = f.room(T1, false).await;
    let first = f
        .session(a, now - Duration::hours(26), "in_progress", "الأولى")
        .await;
    let b = f.room(T1, false).await;
    let second = f
        .session(b, now - Duration::hours(3), "in_progress", "الثانية")
        .await;
    let c = f.room(T1, false).await;
    let new = f.session(c, now, "scheduled", "الجديدة").await;
    let r = f.start(new, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["ended_previous"]["id"], json!(second));
    assert_eq!(f.status(first).await, "completed");
    assert_eq!(f.status(second).await, "completed");
    for s in [first, second] {
        let rows = f.audit(s).await;
        assert_eq!(rows.len(), 1, "{s}");
        assert_eq!(rows[0].0["connected"], 0);
        assert_eq!(rows[0].0["new_session_id"], json!(new));
        assert!(f.wait_delete(s).await, "{s}");
    }

    // Nothing forgotten: null.
    let d = f.room(T2, false).await;
    let plain = f.session(d, now, "scheduled", "عادية").await;
    let r = f.start(plain, T2).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        r.json.get("ended_previous").is_some(),
        "the field is always there"
    );
    assert!(r.json["ended_previous"].is_null());
}

/// The join link's `{"start": true}` on a Meet حلقة: the forgotten one is
/// completed and the answer carries `ended_previous`; inside its time the
/// start is refused (`start_refused`) as before.
#[tokio::test]
async fn t_join_start_completes_the_forgotten_one() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let now = Utc::now();
    let a = f.room(T1, false).await;
    let old = f
        .session(a, now - Duration::minutes(90), "in_progress", "المنسية")
        .await;
    let meet = f.room(T1, true).await;
    let m = f
        .session(meet, now + Duration::minutes(5), "scheduled", "على Meet")
        .await;
    let r = f.join_start(meet, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["session"]["status"], "in_progress", "{}", r.text);
    assert!(r.json.get("start_refused").is_none(), "{}", r.text);
    assert_eq!(r.json["url"], LINK);
    assert_eq!(r.json["ended_previous"]["id"], json!(old));
    assert_eq!(r.json["ended_previous"]["title"], "المنسية");
    assert_eq!(f.status(old).await, "completed");
    assert_eq!(f.status(m).await, "in_progress");
    let audit = f.audit(old).await;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].0["new_session_id"], json!(m));
    assert_eq!(audit[0].1, Some(f.id(T1)));
    assert!(f.wait_delete(old).await);

    // Inside its time: refused, nothing ended, `ended_previous` null.
    let meet2 = f.room(T1, true).await;
    let m2 = f
        .session(meet2, now + Duration::minutes(5), "scheduled", "ثانية")
        .await;
    let r = f.join_start(meet2, T1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["start_refused"], "session_already_in_progress");
    assert!(r.json["ended_previous"].is_null());
    assert_eq!(f.status(m).await, "in_progress");
    assert_eq!(f.status(m2).await, "scheduled");

    // A plain opening (no start) never ends anything.
    let b = f.room(T2, false).await;
    let forgotten = f
        .session(b, now - Duration::hours(4), "in_progress", "منسية")
        .await;
    let meet3 = f.room(T2, true).await;
    f.session(meet3, now + Duration::minutes(5), "scheduled", "ثالثة")
        .await;
    let c: String = sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
        .bind(meet3)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f
        .req(Method::POST, &format!("/api/join/{c}"), Some(json!({})), T2)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(r.json["ended_previous"].is_null());
    assert_eq!(f.status(forgotten).await, "in_progress");
}

/// Two starts at once (two different حلقات of hers, a forgotten one
/// behind): exactly one runs afterwards, the other is refused, and the
/// forgotten one is completed once.
#[tokio::test]
async fn t_two_starts_at_once_leave_one_running() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let now = Utc::now();
    for round in 0..3 {
        let z = f.room(T1, false).await;
        let forgotten = f
            .session(z, now - Duration::hours(2), "in_progress", "منسية")
            .await;
        let a = f.room(T1, false).await;
        let sa = f.session(a, now, "scheduled", "أ").await;
        let b = f.room(T1, false).await;
        let sb = f.session(b, now, "scheduled", "ب").await;
        let (ra, rb) = tokio::join!(f.start(sa, T1), f.start(sb, T1));
        let mut codes = [ra.status.as_u16(), rb.status.as_u16()];
        codes.sort();
        assert_eq!(
            codes,
            [200, 409],
            "round {round}: {} / {}",
            ra.text,
            rb.text
        );
        let running: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sessions s JOIN rooms r ON r.id = s.room_id \
             WHERE r.teacher_id = $1 AND s.status::text = 'in_progress'",
        )
        .bind(f.id(T1))
        .fetch_one(&f.pool)
        .await
        .unwrap();
        assert_eq!(running, 1, "round {round}");
        assert_eq!(f.status(forgotten).await, "completed");
        assert_eq!(f.audit(forgotten).await.len(), 1);
        // The winner's answer names the forgotten one.
        let winner = if ra.status == StatusCode::OK {
            &ra
        } else {
            &rb
        };
        assert_eq!(winner.json["ended_previous"]["id"], json!(forgotten));
        // End the winner so the next round starts clean.
        let won = if ra.status == StatusCode::OK { sa } else { sb };
        let r = f
            .req(
                Method::PUT,
                &format!("/api/sessions/{won}"),
                Some(json!({ "status": "completed" })),
                T1,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert!(r.json["ended_previous"].is_null());
        assert!(
            f.wait_delete(won).await,
            "an ordinary end deletes the LiveKit room too"
        );
    }
}

/// Fix pass 1 (review 10): the instant start (`POST /api/sessions/instant`)
/// completes a forgotten حلقة of hers past its scheduled end (audit
/// `session_auto_completed` naming the new حلقة, the ordinary end, and
/// `ended_previous` in the answer) and makes a new one, instead of reusing
/// it; one still inside its time is reused as before.
#[tokio::test]
async fn t_instant_start_completes_a_forgotten_one_and_reuses_a_running_one() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new().await else { return };
    let now = Utc::now();
    let old_room = f.room(T1, false).await;
    let forgotten = f
        .session(old_room, now - Duration::hours(3), "in_progress", "منسية")
        .await;
    let room = f.room(T1, false).await;
    let r = f
        .req(
            Method::POST,
            "/api/sessions/instant",
            Some(json!({ "room_id": room })),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let new: Uuid = serde_json::from_value(r.json["session_id"].clone()).unwrap();
    assert_ne!(new, forgotten, "not the forgotten one");
    assert_eq!(r.json["room_id"], json!(room));
    assert_eq!(
        r.json["ended_previous"]["id"],
        json!(forgotten),
        "{}",
        r.text
    );
    assert_eq!(f.status(forgotten).await, "completed");
    assert_eq!(f.status(new).await, "in_progress");
    let audit = f.audit(forgotten).await;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].0["reason"], "next_started");
    assert_eq!(audit[0].0["new_session_id"], json!(new));
    assert_eq!(audit[0].1, Some(f.id(T1)));
    assert!(f.wait_delete(forgotten).await, "its ordinary end");

    // Inside its time: the running one is reused, nothing completed.
    let r = f
        .req(
            Method::POST,
            "/api/sessions/instant",
            Some(json!({ "room_id": old_room })),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["session_id"], json!(new), "reused");
    assert!(r.json["ended_previous"].is_null(), "{}", r.text);
    assert_eq!(f.status(new).await, "in_progress");
    assert!(f.audit(new).await.is_empty());
}
