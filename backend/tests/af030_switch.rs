// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-030 phase B2, item 6: switching a حلقة in progress between the Afifa
//! room and Google Meet (plan 4.3; build notes contract 2.4, D8).
//!
//! A real server on a local port (the WebSocket needs one), a stand-in LiveKit
//! (wiremock; records RemoveParticipant and DeleteRoom) and a fake recorder.
//! The grace before the Afifa room closes is shortened per test
//! (`AppState::venue_switch_grace`).
//!
//! Fixture: admin A, teacher T1, students St1-St3 (approved seats), St4 (no
//! seat). One free halaqah of T1 in the Afifa room with a حلقة in progress.
//! Every test holds one lock (the admin switch is global and the stuck-حلقة
//! job sees every session). Needs `TEST_DATABASE_URL`; without it the tests
//! pass without checking.

mod common;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;
use maqraa::join_link::Mode;
use maqraa::recording::{EgressSnapshot, Recorder, RecorderError, RecordingStatus, StartRequest};

const PW: &str = "long-enough-password";
const LINK: &str = "https://meet.google.com/abc-defg-hij";

fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    A,
    T1,
    St1,
    St2,
    St3,
    St4,
}
use Who::*;

const ALL: [Who; 6] = [A, T1, St1, St2, St3, St4];

fn role(w: Who) -> &'static str {
    match w {
        A => "admin",
        T1 => "teacher",
        St1 | St2 | St3 | St4 => "student",
    }
}

// ───────────────────────── fakes ─────────────────────────

#[derive(Default)]
struct FakeRecorder {
    stopped: StdMutex<Vec<String>>,
}

#[async_trait]
impl Recorder for FakeRecorder {
    async fn start(&self, _req: &StartRequest) -> Result<EgressSnapshot, RecorderError> {
        Err(RecorderError::Unavailable("not in this test".into()))
    }

    async fn stop(&self, egress_id: &str) -> Result<EgressSnapshot, RecorderError> {
        self.stopped.lock().unwrap().push(egress_id.to_string());
        Ok(EgressSnapshot {
            egress_id: egress_id.into(),
            status: Some(RecordingStatus::Ending),
            error: String::new(),
            size_bytes: 0,
            duration_ms: None,
            ended_at: None,
        })
    }

    async fn get(&self, _egress_id: &str) -> Result<Option<EgressSnapshot>, RecorderError> {
        Ok(None)
    }
}

// ───────────────────────── fixture ─────────────────────────

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    state: maqraa::api::AppState,
    app: axum::Router,
    addr: std::net::SocketAddr,
    livekit: wiremock::MockServer,
    recorder: Arc<FakeRecorder>,
    ids: HashMap<Who, Uuid>,
    room: Uuid,
    session: Uuid,
}

impl Fx {
    async fn new(grace: Duration) -> Option<Fx> {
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
        let recorder = Arc::new(FakeRecorder::default());
        let mut state = state(pool.clone(), cfg.clone());
        state.venue_switch_grace = grace;
        state.recording.recorder = recorder.clone();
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
        sqlx::query("DELETE FROM app_settings WHERE key = 'meet_delivery_enabled'")
            .execute(&pool)
            .await
            .unwrap();
        let room = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rooms (id, name, teacher_id, delivery_mode, venue, timezone, is_public) \
             VALUES ($1, $2, $3, 'online', 'livekit', 'Asia/Muscat', true)",
        )
        .bind(room)
        .bind(format!("سلسلة التحويل {}", &room.simple().to_string()[..4]))
        .bind(ids[&T1])
        .execute(&pool)
        .await
        .unwrap();
        for w in [St1, St2, St3] {
            sqlx::query(
                "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')",
            )
            .bind(room)
            .bind(ids[&w])
            .execute(&pool)
            .await
            .unwrap();
        }
        let session: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
             VALUES ($1, now() - interval '5 minutes', 60, 'in_progress') RETURNING id",
        )
        .bind(room)
        .fetch_one(&pool)
        .await
        .unwrap();
        Some(Fx {
            pool,
            cfg,
            state,
            app,
            addr,
            livekit,
            recorder,
            ids,
            room,
            session,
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
            &[("authorization", &bearer), ("x-real-ip", "10.30.2.1")],
        )
        .await
    }

    async fn put(&self, uri: &str, body: Value, w: Who) -> Reply {
        self.req(Method::PUT, uri, Some(body), w).await
    }

    async fn post(&self, uri: &str, body: Value, w: Who) -> Reply {
        self.req(Method::POST, uri, Some(body), w).await
    }

    /// `PUT /api/sessions/{id}/venue` as the أميرة.
    async fn set_venue(&self, session: Uuid, body: Value) -> Reply {
        let r = self
            .put(&format!("/api/sessions/{session}/venue"), body, T1)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        r
    }

    async fn token_reply(&self, session: Uuid, w: Who) -> Reply {
        self.post("/api/livekit/token", json!({ "session_id": session }), w)
            .await
    }

    async fn ws(&self, session: Uuid, w: Who) -> (u16, Option<Value>, TcpStream) {
        let token = self.token(w);
        let addr = self.addr;
        tokio::task::spawn_blocking(move || ws_join(addr, session, &token))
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

    async fn changed_at(&self, session: Uuid) -> Option<DateTime<Utc>> {
        sqlx::query_scalar("SELECT venue_changed_at FROM sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn join_display(&self) -> String {
        let c: String = sqlx::query_scalar("SELECT join_code FROM rooms WHERE id = $1")
            .bind(self.room)
            .fetch_one(&self.pool)
            .await
            .unwrap();
        format!("{}-{}", &c[..4], &c[4..])
    }

    async fn in_memory(&self, session: Uuid) -> bool {
        self.state.rooms.session_ids().await.contains(&session)
    }

    /// Twirp calls to the stand-in LiveKit whose body names `needle`.
    async fn livekit_calls(&self, method: &str, needle: &str) -> usize {
        self.livekit
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| {
                r.url.path() == format!("/twirp/livekit.RoomService/{method}")
                    && contains(&r.body, needle.as_bytes())
            })
            .count()
    }

    async fn wait_livekit(&self, method: &str, needle: &str) -> bool {
        for _ in 0..60 {
            if self.livekit_calls(method, needle).await > 0 {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }

    async fn audit_rows(&self, session: Uuid) -> Vec<(Value, String)> {
        sqlx::query_as(
            "SELECT a.details, row_to_json(a)::text FROM audit_log a \
             WHERE a.action = 'session_venue_switched' AND a.target_id = $1 ORDER BY a.id",
        )
        .bind(session)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

// ───────────────────────── WebSocket (raw, as in af019_phase5) ─────────────────────────

fn ws_join(
    addr: std::net::SocketAddr,
    session: Uuid,
    token: &str,
) -> (u16, Option<Value>, TcpStream) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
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

fn send_text(s: &mut TcpStream, text: &str) {
    let payload = text.as_bytes();
    let mask = [0x11u8, 0x22, 0x33, 0x44];
    let mut frame = vec![0x81u8];
    frame.push(0x80 | payload.len() as u8);
    frame.extend_from_slice(&mask);
    frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    s.write_all(&frame).unwrap();
}

fn close(mut s: TcpStream) {
    let mask = [1u8, 2, 3, 4];
    let _ = s.write_all(&[0x88, 0x80, mask[0], mask[1], mask[2], mask[3]]);
    let _ = s.shutdown(std::net::Shutdown::Both);
}

/// Text frames until one matches: (parsed, raw text), or None (timeout,
/// close, end).
fn wait_for(s: &mut TcpStream, pred: impl Fn(&Value) -> bool) -> Option<(Value, String)> {
    for _ in 0..50 {
        match read_frame(s)? {
            (8, _) => return None,
            (1, p) => {
                let raw = String::from_utf8_lossy(&p).into_owned();
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    if pred(&v) {
                        return Some((v, raw));
                    }
                }
            }
            _ => continue,
        }
    }
    None
}

/// A close frame arrives (or the server drops the connection).
fn closed_by_server(s: &mut TcpStream) -> bool {
    for _ in 0..50 {
        match read_frame(s) {
            None => return true,
            Some((8, _)) => return true,
            Some(_) => continue,
        }
    }
    false
}

/// The connection is still served: a ping gets its pong.
fn still_served(s: &mut TcpStream) -> bool {
    send_text(s, r#"{"type":"ping"}"#);
    wait_for(s, |v| v["type"] == "pong").is_some()
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

fn is_venue_changed(venue: &'static str) -> impl Fn(&Value) -> bool {
    move |v: &Value| v["type"] == "venue-changed" && v["venue"] == venue
}

fn is_venue_is_meet(v: &Value) -> bool {
    v["type"] == "error" && v["code"] == "venue_is_meet"
}

// ───────────────────────── tests ─────────────────────────

/// Afifa room → Meet → Afifa room. `venue-changed` reaches every connection
/// (no Meet address in it); the حلقة stays in progress; the recording stops;
/// tokens and new WebSocket joins are refused with `venue_is_meet`; after the
/// (shortened) grace the room leaves memory, the stragglers get the coded
/// error and a close frame, and LiveKit is emptied; the audit rows carry no
/// link. Back to the Afifa room: joins and tokens work again, still the same
/// حلقة in progress.
#[tokio::test]
async fn t_switch_to_meet_and_back() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new(Duration::from_millis(600)).await else {
        return;
    };
    let sid = f.session;
    let display = f.join_display().await;

    // Three connections in the Afifa room.
    let mut conns = Vec::new();
    for w in [T1, St1, St2] {
        let (code, first, s) = f.ws(sid, w).await;
        assert_eq!(code, 101, "{w:?}");
        assert_eq!(first.unwrap()["type"], "room-state", "{w:?}");
        conns.push((w, s));
    }
    // A recording runs.
    let egress = format!("EG_switch_{}", Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO session_recordings (session_id, room_id, started_by, egress_id, status, object_key) \
         VALUES ($1, $2, $3, $4, 'active', 'k')",
    )
    .bind(sid)
    .bind(f.room)
    .bind(f.id(T1))
    .bind(&egress)
    .execute(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        f.token_reply(sid, St1).await.status,
        StatusCode::OK,
        "token before the switch"
    );

    // The switch, with a pasted joining-info text.
    let r = f
        .set_venue(sid, json!({ "venue": "google_meet", "meet_link": "  Meet.Google.com/abc-defg-hij?authuser=0 " }))
        .await;
    assert_eq!(r.json["switched"], true, "{}", r.text);
    assert_eq!(r.json["venue"], "google_meet");
    assert_eq!(r.json["status"], "in_progress");
    let stamp = f.changed_at(sid).await.expect("venue_changed_at");
    let by: Option<Uuid> =
        sqlx::query_scalar("SELECT venue_changed_by FROM sessions WHERE id = $1")
            .bind(sid)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(by, Some(f.id(T1)));

    // Every connection gets `venue-changed` with the join code, no Meet address.
    let mut kept = Vec::new();
    for (w, mut s) in conns {
        let (got, s) = blocking(move || {
            let got = wait_for(&mut s, is_venue_changed("google_meet"));
            (got, s)
        })
        .await;
        kept.push((w, s));
        let (v, raw) = got.unwrap_or_else(|| panic!("{w:?}: no venue-changed"));
        assert_eq!(
            v,
            json!({ "type": "venue-changed", "venue": "google_meet", "join_code": display }),
            "{w:?}"
        );
        assert!(!raw.contains("meet.google.com"), "{raw}");
    }

    // Still the same حلقة in progress.
    assert_eq!(f.status(sid).await, "in_progress");
    // Audit: one row, mode values only.
    let audit = f.audit_rows(sid).await;
    assert_eq!(audit.len(), 1);
    assert_eq!(
        audit[0].0,
        json!({ "from": "livekit", "to": "google_meet", "apply_to_series": false })
    );
    assert!(!audit[0].1.contains("meet.google.com"), "{}", audit[0].1);

    // Tokens refused, for students and the أميرة.
    for w in [St1, T1] {
        let r = f.token_reply(sid, w).await;
        assert_eq!(r.status, StatusCode::CONFLICT, "{w:?} {}", r.text);
        assert_eq!(
            r.json,
            json!({ "error": "venue_is_meet", "code": "venue_is_meet" })
        );
    }
    // A stranger still gets her own refusal (nothing about Meet).
    let r = f.token_reply(sid, St4).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    // A new WebSocket join: upgraded, coded error, closed.
    let (code, first, mut s3) = f.ws(sid, St3).await;
    assert_eq!(code, 101);
    let first = first.expect("an error message");
    assert_eq!(first["type"], "error");
    assert_eq!(first["code"], "venue_is_meet");
    assert!(
        blocking(move || closed_by_server(&mut s3)).await,
        "closed after the refusal"
    );
    // A stranger's WebSocket is still refused before the upgrade.
    let (code, _, _) = f.ws(sid, St4).await;
    assert_eq!(code, 403);

    // The recording is stopped.
    let mut stopped = false;
    for _ in 0..60 {
        if f.recorder.stopped.lock().unwrap().contains(&egress) {
            stopped = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(stopped, "recording stopped");

    // After the grace: the room leaves memory, the stragglers are told and closed.
    let mut gone = false;
    for _ in 0..80 {
        if !f.in_memory(sid).await {
            gone = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(gone, "room dropped from memory");
    for (w, mut s) in kept {
        let (told, closed) = blocking(move || {
            let told = wait_for(&mut s, is_venue_is_meet).is_some();
            let closed = closed_by_server(&mut s);
            close(s);
            (told, closed)
        })
        .await;
        assert!(told, "{w:?} told venue_is_meet");
        assert!(closed, "{w:?} closed");
        assert!(
            f.wait_livekit("RemoveParticipant", &f.id(w).to_string())
                .await,
            "{w:?} removed from LiveKit"
        );
    }
    assert!(
        f.wait_livekit("DeleteRoom", &format!("session-{sid}"))
            .await,
        "LiveKit room closed"
    );
    // Not ended: still in progress, no `session-ended`.
    assert_eq!(f.status(sid).await, "in_progress");
    // The stuck-حلقة job leaves it (its end + 30 minutes has not passed).
    maqraa::google::handlers::complete_stale_sessions(&f.state, Utc::now()).await;
    assert_eq!(f.status(sid).await, "in_progress");
    // The leaving student's row gets its `left_at`.
    let mut left = false;
    for _ in 0..60 {
        let at: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT left_at FROM session_attendance WHERE session_id = $1 AND student_id = $2",
        )
        .bind(sid)
        .bind(f.id(St1))
        .fetch_optional(&f.pool)
        .await
        .unwrap()
        .flatten();
        if at.is_some() {
            left = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(left, "left_at written when her socket closed");
    let _ = stamp;

    // Back to the Afifa room (follow the series).
    let r = f.set_venue(sid, json!({ "venue": null })).await;
    assert_eq!(r.json["switched"], true, "{}", r.text);
    assert_eq!(r.json["venue"], "livekit");
    assert_eq!(f.status(sid).await, "in_progress");
    let (code, first, s) = f.ws(sid, St1).await;
    assert_eq!(code, 101);
    assert_eq!(first.unwrap()["type"], "room-state", "joins work again");
    assert_eq!(
        f.token_reply(sid, St1).await.status,
        StatusCode::OK,
        "tokens work again"
    );
    blocking(move || close(s)).await;
    let audit = f.audit_rows(sid).await;
    assert_eq!(audit.len(), 2);
    assert_eq!(
        audit[1].0,
        json!({ "from": "google_meet", "to": "livekit", "apply_to_series": false })
    );
    for (_, raw) in &audit {
        assert!(!raw.contains("meet.google.com"), "{raw}");
    }
    // The pasted link was stored canonical on the حلقة.
    let link: Option<String> = sqlx::query_scalar("SELECT meet_link FROM sessions WHERE id = $1")
        .bind(sid)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(link.as_deref(), Some(LINK));
}

/// A switch back inside the grace leaves the room and its connections alone
/// (D8): nobody is closed, nobody removed from LiveKit, and joins work.
#[tokio::test]
async fn t_switch_back_inside_the_grace_leaves_the_room_alone() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new(Duration::from_millis(700)).await else {
        return;
    };
    let sid = f.session;
    let mut conns = Vec::new();
    for w in [T1, St1] {
        let (code, _, s) = f.ws(sid, w).await;
        assert_eq!(code, 101);
        conns.push(s);
    }
    f.set_venue(sid, json!({ "venue": "google_meet", "meet_link": LINK }))
        .await;
    let r = f.set_venue(sid, json!({ "venue": "livekit" })).await;
    assert_eq!(r.json["switched"], true);
    // Both messages arrive, in order.
    let mut after = Vec::new();
    for mut s in conns {
        let (meet, back, s) = blocking(move || {
            let meet = wait_for(&mut s, is_venue_changed("google_meet")).is_some();
            let back = wait_for(&mut s, is_venue_changed("livekit")).is_some();
            (meet, back, s)
        })
        .await;
        assert!(meet && back);
        after.push(s);
    }
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(f.in_memory(sid).await, "room kept");
    for w in [T1, St1] {
        assert!(
            f.state.rooms.has_participant(sid, f.id(w)).await,
            "{w:?} kept"
        );
    }
    for mut s in after {
        assert!(
            blocking(move || still_served(&mut s)).await,
            "connection still served"
        );
    }
    assert_eq!(
        f.livekit_calls("RemoveParticipant", &format!("session-{sid}"))
            .await,
        0
    );
    assert_eq!(
        f.livekit_calls("DeleteRoom", &format!("session-{sid}"))
            .await,
        0
    );
    let (code, first, _) = f.ws(sid, St2).await;
    assert_eq!(code, 101);
    assert_eq!(first.unwrap()["type"], "room-state");
    assert_eq!(f.status(sid).await, "in_progress");
}

/// D8 at the function: the close reads the حلقة again and acts only for the
/// latest switch, on a حلقة still in progress with Meet still in effect.
#[tokio::test]
async fn t_delayed_close_reads_the_session_again() {
    let _g = lock().lock().await;
    // A grace that never ends inside the test: the close is called by hand.
    let Some(f) = Fx::new(Duration::from_secs(3600)).await else {
        return;
    };
    let sid = f.session;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    f.state
        .rooms
        .join_session(
            sid,
            f.room,
            f.id(T1),
            f.id(St1),
            "St1".into(),
            maqraa::rooms::STUDENT_ROLE.into(),
            "student".into(),
            tx,
            20,
            "mushaf".into(),
        )
        .await
        .unwrap();
    f.set_venue(sid, json!({ "venue": "google_meet", "meet_link": LINK }))
        .await;
    let first = f.changed_at(sid).await.unwrap();
    f.set_venue(sid, json!({ "venue": "livekit" })).await;
    f.set_venue(sid, json!({ "venue": "google_meet" })).await;
    let latest = f.changed_at(sid).await.unwrap();
    assert_ne!(first, latest);
    // The first switch's timer must not close the room of the third.
    assert!(!maqraa::join_link::switch::close_after_switch(&f.state, sid, first).await);
    assert!(f.in_memory(sid).await);
    // Meet no longer in effect (the admin switch off): nothing.
    let r = f
        .put(
            "/api/admin/settings",
            json!({ "meet_delivery_enabled": false }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(!maqraa::join_link::switch::close_after_switch(&f.state, sid, latest).await);
    assert!(f.in_memory(sid).await);
    let r = f
        .put(
            "/api/admin/settings",
            json!({ "meet_delivery_enabled": true }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    // AF-039 (review L2): turning the admin switch back on is itself a switch
    // of this running حلقة (a new stamp, its own close after the grace), so
    // the earlier stamp no longer closes anything; the admin's is the latest.
    assert!(!maqraa::join_link::switch::close_after_switch(&f.state, sid, latest).await);
    let latest = f.changed_at(sid).await.unwrap();
    // Ended in the meantime: nothing.
    sqlx::query("UPDATE sessions SET status = 'completed' WHERE id = $1")
        .bind(sid)
        .execute(&f.pool)
        .await
        .unwrap();
    assert!(!maqraa::join_link::switch::close_after_switch(&f.state, sid, latest).await);
    assert!(f.in_memory(sid).await);
    sqlx::query("UPDATE sessions SET status = 'in_progress' WHERE id = $1")
        .bind(sid)
        .execute(&f.pool)
        .await
        .unwrap();
    // The latest switch, still in force: closed, the حلقة not ended.
    assert!(maqraa::join_link::switch::close_after_switch(&f.state, sid, latest).await);
    assert!(!f.in_memory(sid).await);
    assert_eq!(f.status(sid).await, "in_progress");
    let mut told = false;
    let mut closed = false;
    while let Ok(m) = rx.try_recv() {
        match m {
            axum::extract::ws::Message::Text(t) => {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                assert_ne!(v["type"], "session-ended");
                told |= is_venue_is_meet(&v);
            }
            axum::extract::ws::Message::Close(_) => closed = true,
            _ => {}
        }
    }
    assert!(told && closed);
    assert!(
        f.wait_livekit("RemoveParticipant", &f.id(St1).to_string())
            .await
    );
}

/// A change of the series' mode is for the coming حلقات: the حلقة in
/// progress keeps the mode it is held in (pinned), so the room is neither
/// refused nor left without notice; the next حلقة follows the series.
#[tokio::test]
async fn t_a_series_change_keeps_the_running_session_mode() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new(Duration::from_secs(3600)).await else {
        return;
    };
    let sid = f.session;
    let next: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, now() + interval '7 days', 60, 'scheduled') RETURNING id",
    )
    .bind(f.room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let r = f
        .put(
            &format!("/api/rooms/{}/venue", f.room),
            json!({ "venue": "google_meet", "meet_link": LINK }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let pinned: Option<String> = sqlx::query_scalar("SELECT venue FROM sessions WHERE id = $1")
        .bind(sid)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(pinned.as_deref(), Some("livekit"));
    assert_eq!(
        maqraa::join_link::session_mode(&f.pool, sid).await.unwrap(),
        Some(Mode::Livekit)
    );
    assert_eq!(
        maqraa::join_link::session_mode(&f.pool, next)
            .await
            .unwrap(),
        Some(Mode::GoogleMeet)
    );
    let (code, first, _) = f.ws(sid, St1).await;
    assert_eq!(code, 101);
    assert_eq!(first.unwrap()["type"], "room-state");

    // The other way: a Meet حلقة running on the series' link; the series
    // goes back to the Afifa room and drops its link.
    sqlx::query("UPDATE sessions SET status = 'completed' WHERE id = $1")
        .bind(sid)
        .execute(&f.pool)
        .await
        .unwrap();
    let meet_run: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, now() - interval '2 minutes', 60, 'in_progress') RETURNING id",
    )
    .bind(f.room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        maqraa::join_link::session_mode(&f.pool, meet_run)
            .await
            .unwrap(),
        Some(Mode::GoogleMeet)
    );
    let r = f
        .put(
            &format!("/api/rooms/{}/venue", f.room),
            json!({ "venue": "livekit", "meet_link": null }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let (venue, link): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT venue, meet_link FROM sessions WHERE id = $1")
            .bind(meet_run)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(venue.as_deref(), Some("google_meet"));
    assert_eq!(
        link.as_deref(),
        Some(LINK),
        "the series' old link kept for the running حلقة"
    );
    assert_eq!(
        maqraa::join_link::session_mode(&f.pool, meet_run)
            .await
            .unwrap(),
        Some(Mode::GoogleMeet)
    );
    assert_eq!(
        maqraa::join_link::session_mode(&f.pool, next)
            .await
            .unwrap(),
        Some(Mode::Livekit)
    );
    // A change that keeps the running حلقة's mode (only the link is stored)
    // pins nothing.
    sqlx::query("UPDATE sessions SET status = 'completed' WHERE id = $1")
        .bind(meet_run)
        .execute(&f.pool)
        .await
        .unwrap();
    let run3: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status)          VALUES ($1, now() - interval '1 minute', 60, 'in_progress') RETURNING id",
    )
    .bind(f.room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let r = f
        .put(
            &format!("/api/rooms/{}/venue", f.room),
            json!({ "venue": "livekit", "meet_link": LINK }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let v: Option<String> = sqlx::query_scalar("SELECT venue FROM sessions WHERE id = $1")
        .bind(run3)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(v, None);
}

/// B1's known risk: a حلقة stuck (in progress, end + 30 minutes passed, no
/// room in memory) is completed by the job only on its second run, so a
/// late start gets time for the أميرة's WebSocket; one whose room came into
/// memory between the runs is left alone.
#[tokio::test]
async fn t_stuck_job_completes_on_its_second_run() {
    let _g = lock().lock().await;
    let Some(f) = Fx::new(Duration::from_secs(3600)).await else {
        return;
    };
    let stuck: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, now() - interval '3 hours', 60, 'in_progress') RETURNING id",
    )
    .bind(f.room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let late: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, now() - interval '4 hours', 60, 'in_progress') RETURNING id",
    )
    .bind(f.room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let mut job = maqraa::google::handlers::StuckJob::default();
    let now = Utc::now();
    let done = job.run(&f.state, now).await;
    assert!(!done.contains(&stuck) && !done.contains(&late), "{done:?}");
    assert_eq!(f.status(stuck).await, "in_progress");
    // The أميرة of the late one arrives before the next run.
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    f.state
        .rooms
        .join_session(
            late,
            f.room,
            f.id(T1),
            f.id(T1),
            "T1".into(),
            maqraa::rooms::TEACHER_ROLE.into(),
            "teacher".into(),
            tx,
            20,
            "mushaf".into(),
        )
        .await
        .unwrap();
    let done = job.run(&f.state, now + chrono::Duration::minutes(1)).await;
    assert!(done.contains(&stuck), "{done:?}");
    assert!(!done.contains(&late));
    assert_eq!(f.status(stuck).await, "completed");
    assert_eq!(f.status(late).await, "in_progress");
    // The running حلقة of the fixture is not stuck at all.
    assert_eq!(f.status(f.session).await, "in_progress");
}
