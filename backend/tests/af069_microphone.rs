// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-069: only the طالبة who has the turn may publish audio. When her turn
//! ends by grading, pausing or skipping, and when «ابدئي» passes it on, LiveKit
//! is told, as `set-reciter` and `clear-reciter` do over the WebSocket; so a
//! microphone her own page did not turn off is closed all the same.
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::mpsc;
use uuid::Uuid;

use common::*;

struct Fx {
    pool: PgPool,
    st: maqraa::api::AppState,
    app: axum::Router,
    livekit: wiremock::MockServer,
    bearer: String,
    teacher: Uuid,
    amal: Uuid,
    hajar: Uuid,
    room: Uuid,
    session: Uuid,
    /// Their WebSockets; closed, nobody would be in the room.
    _sockets: Vec<mpsc::UnboundedReceiver<axum::extract::ws::Message>>,
}

fn livekit_ok() -> wiremock::ResponseTemplate {
    wiremock::ResponseTemplate::new(200)
        .insert_header("content-type", "application/protobuf")
        .set_body_bytes(Vec::<u8>::new())
}

impl Fx {
    /// A running حلقة with its أميرة and two طالبات in the live room.
    async fn new(livekit_answer: wiremock::ResponseTemplate) -> Option<Fx> {
        let pool = test_pool().await?;
        let livekit = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .respond_with(livekit_answer)
            .mount(&livekit)
            .await;
        let mut cfg = default_config();
        cfg.livekit.http_url = livekit.uri();
        let st = state(pool.clone(), cfg.clone());
        let app = app(st.clone());
        let teacher = insert_password_user(&pool, "teacher", "long-enough-password").await.0;
        let amal = insert_password_user(&pool, "student", "long-enough-password").await.0;
        let hajar = insert_password_user(&pool, "student", "long-enough-password").await.0;
        let room: Uuid = sqlx::query_scalar(
            "INSERT INTO rooms (id, name, teacher_id, max_students, is_active) \
             VALUES (gen_random_uuid(), 'af069 mic', $1, 20, true) RETURNING id",
        )
        .bind(teacher)
        .fetch_one(&pool)
        .await
        .unwrap();
        let session: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
             VALUES ($1, NOW(), 60, 'in_progress') RETURNING id",
        )
        .bind(room)
        .fetch_one(&pool)
        .await
        .unwrap();
        let mut sockets = Vec::new();
        for (user, role) in [(teacher, "teacher"), (amal, "student"), (hajar, "student")] {
            let (tx, rx) = mpsc::unbounded_channel();
            st.rooms
                .join_session(session, room, teacher, user, "name".into(), role.into(), role.into(), tx, 21, "mushaf".into())
                .await
                .unwrap();
            sockets.push(rx);
        }
        let token = maqraa::auth::jwt::create_token(teacher, "teacher", &cfg.jwt_secret).unwrap();
        Some(Fx {
            pool,
            st,
            app,
            livekit,
            bearer: format!("Bearer {token}"),
            teacher,
            amal,
            hajar,
            room,
            session,
            _sockets: sockets,
        })
    }

    async fn recitation(&self, student: Uuid, plan_status: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO recitations (student_id, room_id, session_id, teacher_id, surah, ayah_start, ayah_end, plan_status) \
             VALUES ($1, $2, $3, $4, 67, 1, 5, $5) RETURNING id",
        )
        .bind(student)
        .bind(self.room)
        .bind(self.session)
        .bind(self.teacher)
        .bind(plan_status)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn give_turn(&self, student: Uuid) {
        self.st.rooms.set_active_reciter(self.session, student, self.teacher).await.unwrap();
    }

    async fn post(&self, recitation: Uuid, step: &str, body: Value) -> Reply {
        call(
            &self.app,
            Method::POST,
            &format!("/api/recitations/{recitation}/{step}"),
            Some(body),
            &[("authorization", self.bearer.as_str()), ("x-real-ip", "10.69.0.2")],
        )
        .await
    }

    /// What LiveKit was told about her right to publish, in order.
    async fn told(&self, user: Uuid) -> Vec<bool> {
        let has = |body: &[u8], needle: &[u8]| body.windows(needle.len()).any(|w| w == needle);
        self.livekit
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| {
                r.url.path() == "/twirp/livekit.RoomService/UpdateParticipant"
                    && has(&r.body, format!("session-{}", self.session).as_bytes())
                    && has(&r.body, user.to_string().as_bytes())
            })
            // ParticipantPermission: can_subscribe = 1, can_publish = 2,
            // can_publish_data = 3; false is left out on the wire.
            .map(|r| {
                let granted = has(&r.body, &[0x08, 1, 0x10, 1, 0x18, 1]);
                assert!(granted || has(&r.body, &[0x08, 1, 0x18, 1]), "she always hears the class");
                granted
            })
            .collect()
    }

    /// Waits up to three seconds until the last word to LiveKit about her is `want`.
    async fn ends_with(&self, user: Uuid, want: bool) -> bool {
        for _ in 0..60 {
            if self.told(user).await.last() == Some(&want) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }
}

#[tokio::test]
async fn t_a_turn_that_ends_takes_the_microphone_back() {
    for (step, body) in [("complete", json!({ "grade": "good" })), ("pause", json!({})), ("skip", json!({}))] {
        let Some(fx) = Fx::new(livekit_ok()).await else { return };
        let rec = fx.recitation(fx.amal, "in_progress").await;
        fx.give_turn(fx.amal).await;
        let r = fx.post(rec, step, body).await;
        assert_eq!(r.status, StatusCode::OK, "{step}: {}", r.text);
        assert!(fx.ends_with(fx.amal, false).await, "{step}: she could still publish");
        assert_eq!(fx.told(fx.teacher).await, Vec::<bool>::new(), "{step}: the أميرة keeps hers");
        assert_eq!(fx.told(fx.hajar).await, Vec::<bool>::new(), "{step}: nobody else is touched");
    }
}

/// Her phone dropped out (the server forgot her turn), but her audio is still up.
#[tokio::test]
async fn t_also_when_the_server_no_longer_sees_her() {
    let Some(fx) = Fx::new(livekit_ok()).await else { return };
    let rec = fx.recitation(fx.amal, "in_progress").await;
    fx.give_turn(fx.amal).await;
    fx.st.rooms.leave_session(fx.session, fx.amal).await;
    let r = fx.post(rec, "complete", json!({ "grade": "good" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(fx.ends_with(fx.amal, false).await);
}

#[tokio::test]
async fn t_another_turn_at_once_keeps_her_microphone() {
    // LiveKit is slow: the right is given back while the taking is on its way.
    let Some(fx) = Fx::new(livekit_ok().set_delay(Duration::from_millis(300))).await else { return };
    let rec = fx.recitation(fx.amal, "in_progress").await;
    fx.give_turn(fx.amal).await;
    let r = fx.post(rec, "complete", json!({ "grade": "good" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    tokio::time::sleep(Duration::from_millis(100)).await;
    fx.give_turn(fx.amal).await;
    assert!(fx.ends_with(fx.amal, true).await, "{:?}", fx.told(fx.amal).await);
}

#[tokio::test]
async fn t_livekit_down_or_slow_does_not_touch_the_grade() {
    let down = wiremock::ResponseTemplate::new(500);
    let slow = livekit_ok().set_delay(Duration::from_secs(8));
    for livekit in [down, slow] {
        let Some(fx) = Fx::new(livekit).await else { return };
        let rec = fx.recitation(fx.amal, "in_progress").await;
        fx.give_turn(fx.amal).await;
        let started = Instant::now();
        let r = fx.post(rec, "complete", json!({ "grade": "excellent" })).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!((&r.json["grade"], &r.json["plan_status"]), (&json!("excellent"), &json!("completed")));
        assert!(started.elapsed() < Duration::from_secs(4), "the grade waited for LiveKit");
    }
}

#[tokio::test]
async fn t_start_passes_the_microphone_on() {
    let Some(fx) = Fx::new(livekit_ok()).await else { return };
    fx.recitation(fx.amal, "in_progress").await;
    let next = fx.recitation(fx.hajar, "planned").await;
    fx.give_turn(fx.amal).await;
    let r = fx.post(next, "start", json!({})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(fx.ends_with(fx.amal, false).await, "the one before could still publish");
    assert!(fx.ends_with(fx.hajar, true).await, "the one who starts could not publish");
}
