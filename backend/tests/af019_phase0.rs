// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019 phase 0: the permission holes found in the study
//! (`plans/AF-019-rbac-supervisor.md`, section 3, S1-S12), one test per hole.
//! Each test was written first and failed on the code before the fix.
//! Needs `TEST_DATABASE_URL` (a throwaway database); without it the database
//! part of each test is skipped.

mod common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

fn bearer(cfg: &maqraa::config::AppConfig, id: Uuid, role: &str) -> String {
    format!("Bearer {}", maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap())
}

/// Admin A; teachers T1, T2; students St1 (T1's room), St2 (T2's room),
/// St3 (both rooms). R1 belongs to T1, R2 to T2; both private.
struct World {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    admin: Uuid,
    t1: Uuid,
    t2: Uuid,
    st1: Uuid,
    st2: Uuid,
    st3: Uuid,
    r1: Uuid,
    r2: Uuid,
}

impl World {
    async fn new() -> Option<World> {
        let pool = test_pool().await?;
        let cfg = default_config();
        let app = app(state_with_google(pool.clone(), cfg.clone()));
        let (admin, _) = insert_password_user(&pool, "admin", PW).await;
        let (t1, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t2, _) = insert_password_user(&pool, "teacher", PW).await;
        let (st1, _) = insert_password_user(&pool, "student", PW).await;
        let (st2, _) = insert_password_user(&pool, "student", PW).await;
        let (st3, _) = insert_password_user(&pool, "student", PW).await;
        let r1 = room(&pool, t1, "R1").await;
        let r2 = room(&pool, t2, "R2").await;
        enrol(&pool, r1, st1, "approved").await;
        enrol(&pool, r2, st2, "approved").await;
        enrol(&pool, r1, st3, "approved").await;
        enrol(&pool, r2, st3, "approved").await;
        Some(World { pool, cfg, app, admin, t1, t2, st1, st2, st3, r1, r2 })
    }

    fn auth(&self, id: Uuid, role: &str) -> String {
        bearer(&self.cfg, id, role)
    }

    async fn get(&self, uri: &str, auth: &str) -> Reply {
        call(&self.app, Method::GET, uri, None, &[("authorization", auth)]).await
    }

    async fn send(&self, method: Method, uri: &str, body: Value, auth: &str) -> Reply {
        call(&self.app, method, uri, Some(body), &[("authorization", auth)]).await
    }
}

async fn room(pool: &PgPool, teacher: Uuid, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO rooms (id, name, teacher_id, max_students) VALUES ($1, $2, $3, 20)")
        .bind(id)
        .bind(name)
        .bind(teacher)
        .execute(pool)
        .await
        .unwrap();
    id
}

async fn enrol(pool: &PgPool, room: Uuid, student: Uuid, status: &str) {
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, $3)")
        .bind(room)
        .bind(student)
        .bind(status)
        .execute(pool)
        .await
        .unwrap();
}

async fn share_link(pool: &PgPool, room: Uuid, by: Uuid) -> String {
    let token = format!("tok{}", Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO share_links (token, target_type, target_id, created_by) VALUES ($1, 'halaqah', $2, $3)",
    )
    .bind(&token)
    .bind(room)
    .bind(by)
    .execute(pool)
    .await
    .unwrap();
    token
}

async fn recitation(pool: &PgPool, student: Uuid, room: Option<Uuid>, grader: Uuid, surah: i32) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO recitations (student_id, room_id, teacher_id, surah, ayah_start, ayah_end, grade) \
         VALUES ($1, $2, $3, $4, 1, 3, 'good') RETURNING id",
    )
    .bind(student)
    .bind(room)
    .bind(grader)
    .bind(surah)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn session(pool: &PgPool, room: Uuid, status: &str) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, now(), 60, $2::session_status) RETURNING id",
    )
    .bind(room)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended, attendance_note) \
         SELECT $1, e.student_id, true, 'note about ' || e.student_id::text \
         FROM enrollments e WHERE e.room_id = $2 AND e.status = 'approved'",
    )
    .bind(id)
    .bind(room)
    .execute(pool)
    .await
    .unwrap();
    id
}

fn ids(v: &Value, key: &str) -> Vec<String> {
    let mut out: Vec<String> = v
        .as_array()
        .unwrap_or(&vec![])
        .iter()
        .filter_map(|x| x.get(key).and_then(Value::as_str).map(str::to_string))
        .collect();
    out.sort();
    out
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

// ---------------------------------------------------------------- S1

/// S1: a teacher lists her own students only, not every student.
#[tokio::test]
async fn s1_teacher_lists_only_her_own_students() {
    let Some(w) = World::new().await else { return };
    let r = w.get("/api/students", &w.auth(w.t1, "teacher")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids(&r.json, "id"), sorted(vec![w.st1.to_string(), w.st3.to_string()]));

    // A pending request is not yet her student.
    let (st4, _) = insert_password_user(&w.pool, "student", PW).await;
    enrol(&w.pool, w.r1, st4, "pending").await;
    let r = w.get("/api/students", &w.auth(w.t1, "teacher")).await;
    assert!(!ids(&r.json, "id").contains(&st4.to_string()));

    // The admin still sees everyone.
    let r = w.get("/api/students", &w.auth(w.admin, "admin")).await;
    let all = ids(&r.json, "id");
    for s in [w.st1, w.st2, w.st3, st4] {
        assert!(all.contains(&s.to_string()));
    }
    // A student may not list students.
    let r = w.get("/api/students", &w.auth(w.st1, "student")).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

// ---------------------------------------------------------------- S2

/// S2: a teacher cannot read another teacher's halaqah (nor its invitation token).
#[tokio::test]
async fn s2_teacher_cannot_read_another_teachers_room() {
    let Some(w) = World::new().await else { return };
    let token = share_link(&w.pool, w.r2, w.t2).await;

    let r = w.get(&format!("/api/rooms/{}", w.r2), &w.auth(w.t1, "teacher")).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    assert!(!r.text.contains(&token));

    // Public does not change that for a teacher: her view is her own rooms.
    sqlx::query("UPDATE rooms SET is_public = true WHERE id = $1").bind(w.r2).execute(&w.pool).await.unwrap();
    let r = w.get(&format!("/api/rooms/{}", w.r2), &w.auth(w.t1, "teacher")).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // The owner and the admin still read it with the token.
    let r = w.get(&format!("/api/rooms/{}", w.r2), &w.auth(w.t2, "teacher")).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["share_token"], json!(token));
    let r = w.get(&format!("/api/rooms/{}", w.r2), &w.auth(w.admin, "admin")).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["share_token"], json!(token));
}

// ---------------------------------------------------------------- S3

/// S3: a teacher records recitations only in her own halaqah, for a student
/// approved in it.
#[tokio::test]
async fn s3_teacher_cannot_record_outside_her_rooms() {
    let Some(w) = World::new().await else { return };
    let t1 = w.auth(w.t1, "teacher");
    let body = |student: Uuid, room: Option<Uuid>, sess: Option<Uuid>| {
        json!({"student_id": student, "room_id": room, "session_id": sess,
               "surah": 1, "ayah_start": 1, "ayah_end": 7, "grade": "good"})
    };
    let count = |w: &World| {
        let pool = w.pool.clone();
        let st2 = w.st2;
        async move {
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM recitations WHERE student_id = $1")
                .bind(st2)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };

    // Another teacher's room.
    let r = w.send(Method::POST, "/api/recitations", body(w.st2, Some(w.r2), None), &t1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    // Another teacher's room through a session.
    let s2 = session(&w.pool, w.r2, "scheduled").await;
    let r = w.send(Method::POST, "/api/recitations", body(w.st2, None, Some(s2)), &t1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    // Her own room, but the student is not in it.
    let r = w.send(Method::POST, "/api/recitations", body(w.st2, Some(w.r1), None), &t1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    // No room, and the student is not hers.
    let r = w.send(Method::POST, "/api/recitations", body(w.st2, None, None), &t1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(count(&w).await, 0);

    // A pending student is not yet hers.
    let (st4, _) = insert_password_user(&w.pool, "student", PW).await;
    enrol(&w.pool, w.r1, st4, "pending").await;
    let r = w.send(Method::POST, "/api/recitations", body(st4, Some(w.r1), None), &t1).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);

    // Allowed: her room and her student; no room and her student.
    let r = w.send(Method::POST, "/api/recitations", body(w.st1, Some(w.r1), None), &t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let r = w.send(Method::POST, "/api/recitations", body(w.st3, None, None), &t1).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    // The admin may record anywhere.
    let r = w
        .send(Method::POST, "/api/recitations", body(w.st2, Some(w.r2), None), &w.auth(w.admin, "admin"))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
}

// ---------------------------------------------------------------- S4

/// S4: a shared student does not open her records from other teachers' halaqat.
#[tokio::test]
async fn s4_shared_student_records_stay_with_their_teacher() {
    let Some(w) = World::new().await else { return };
    let mine = recitation(&w.pool, w.st3, Some(w.r1), w.t1, 1).await;
    let mine_no_room = recitation(&w.pool, w.st3, None, w.t1, 2).await;
    let theirs = recitation(&w.pool, w.st3, Some(w.r2), w.t2, 3).await;
    let theirs_no_room = recitation(&w.pool, w.st3, None, w.t2, 4).await;
    // A leftover of S3: T1 graded a row in T2's room. It is T2's room's record.
    let leftover = recitation(&w.pool, w.st3, Some(w.r2), w.t1, 5).await;

    let r = w.get(&format!("/api/students/{}/recitations", w.st3), &w.auth(w.t1, "teacher")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids(&r.json, "id"), sorted(vec![mine.to_string(), mine_no_room.to_string()]));

    let r = w.get(&format!("/api/students/{}/progress", w.st3), &w.auth(w.t1, "teacher")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["total_recitations"], json!(2), "{}", r.text);
    let surahs: Vec<i64> = r.json["surahs_covered"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_i64)
        .collect();
    assert_eq!(surahs, vec![1, 2], "{}", r.text);

    // T2 sees her own room's rows, including the leftover graded by T1.
    let r = w.get(&format!("/api/students/{}/recitations", w.st3), &w.auth(w.t2, "teacher")).await;
    assert_eq!(
        ids(&r.json, "id"),
        sorted(vec![theirs.to_string(), theirs_no_room.to_string(), leftover.to_string()])
    );

    // The student herself and the admin see all five.
    let r = w.get(&format!("/api/students/{}/recitations", w.st3), &w.auth(w.st3, "student")).await;
    assert_eq!(ids(&r.json, "id").len(), 5);
    let r = w.get(&format!("/api/students/{}/progress", w.st3), &w.auth(w.admin, "admin")).await;
    assert_eq!(r.json["total_recitations"], json!(5));

    // T1 has no student St2: refused as before.
    let r = w.get(&format!("/api/students/{}/recitations", w.st2), &w.auth(w.t1, "teacher")).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    // Another student: refused.
    let r = w.get(&format!("/api/students/{}/recitations", w.st3), &w.auth(w.st1, "student")).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

// ---------------------------------------------------------------- S5

/// S5: deleting a halaqah for good is for the admin only.
#[tokio::test]
async fn s5_only_admin_deletes_a_room_for_good() {
    let Some(w) = World::new().await else { return };
    sqlx::query("UPDATE rooms SET is_active = false WHERE id = ANY($1)")
        .bind(vec![w.r1, w.r2])
        .execute(&w.pool)
        .await
        .unwrap();
    let r = w.send(Method::DELETE, &format!("/api/rooms/{}/permanent", w.r1), json!({}), &w.auth(w.t1, "teacher")).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    let still: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM rooms WHERE id = $1)")
        .bind(w.r1)
        .fetch_one(&w.pool)
        .await
        .unwrap();
    assert!(still);

    let r = w.send(Method::DELETE, &format!("/api/rooms/{}/permanent", w.r1), json!({}), &w.auth(w.admin, "admin")).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
}

// ---------------------------------------------------------------- S6

async fn invite_links_by(pool: &PgPool, by: Uuid) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM share_links WHERE created_by = $1 AND target_type = 'invite'")
        .bind(by)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// S6: at most 30 addresses per request and 40 invitation e-mails per sender a day.
#[tokio::test]
async fn s6_invitation_emails_are_capped() {
    let Some(mut w) = World::new().await else { return };
    // E-mail addendum: only e-mails actually sent count, so mail is configured here.
    w.cfg.notifications_enabled = true;
    w.app = app(state_with_google(w.pool.clone(), w.cfg.clone()));
    let t1 = w.auth(w.t1, "teacher");
    let uri = format!("/api/rooms/{}/invites", w.r1);

    let many: Vec<String> = (0..31).map(|i| format!("cap{i}-{}@example.com", Uuid::new_v4().simple())).collect();
    let r = w.send(Method::POST, &uri, json!({"emails": many}), &t1).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    assert_eq!(r.json["code"], json!("too_many_invites"));
    assert_eq!(invite_links_by(&w.pool, w.t1).await, 0, "nothing is sent when the request is refused");

    // 30 is fine.
    let thirty: Vec<String> = (0..30).map(|i| format!("ok{i}-{}@example.com", Uuid::new_v4().simple())).collect();
    let r = w.send(Method::POST, &uri, json!({"emails": thirty}), &t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    // 35 sent in the last day: 10 more would pass 40.
    sqlx::query(
        "INSERT INTO share_links (token, target_type, target_id, created_by, email_bound, max_uses) \
         SELECT 'q' || md5(random()::text || g::text), 'invite', $1, $2, 'old' || g || '@example.com', 1 \
         FROM generate_series(1, 5) g",
    )
    .bind(w.r1)
    .bind(w.t1)
    .execute(&w.pool)
    .await
    .unwrap();
    assert_eq!(invite_links_by(&w.pool, w.t1).await, 35);
    let ten: Vec<String> = (0..10).map(|i| format!("over{i}-{}@example.com", Uuid::new_v4().simple())).collect();
    let r = w.send(Method::POST, &uri, json!({"emails": ten}), &t1).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{}", r.text);
    assert_eq!(r.json["code"], json!("invite_quota"));
    assert_eq!(invite_links_by(&w.pool, w.t1).await, 35);

    // Five more still fit; then a resend is over the quota too.
    let five: Vec<String> = (0..5).map(|i| format!("last{i}-{}@example.com", Uuid::new_v4().simple())).collect();
    let r = w.send(Method::POST, &uri, json!({"emails": five}), &t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let link_id = r.json[0]["id"].as_str().unwrap().to_string();
    let r = w.send(Method::POST, &format!("/api/share-links/{link_id}/resend"), json!({}), &t1).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "{}", r.text);
    assert_eq!(r.json["code"], json!("invite_quota"));

    // Links older than a day do not count.
    sqlx::query("UPDATE share_links SET created_at = now() - interval '25 hours' WHERE created_by = $1")
        .bind(w.t1)
        .execute(&w.pool)
        .await
        .unwrap();
    let one = vec![format!("fresh-{}@example.com", Uuid::new_v4().simple())];
    let r = w.send(Method::POST, &uri, json!({"emails": one}), &t1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

// ---------------------------------------------------------------- S7

/// S7 (and AF-022): teacher self-sign-up is closed, through Google and
/// through the password form.
#[tokio::test]
async fn s7_teacher_self_signup_is_closed() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let app = app(state_with_google(pool.clone(), cfg.clone()));


    let email = unique_email("would-be-teacher");
    let cred = format!("sub-{}|{email}|Would Be", Uuid::new_v4().simple());
    let r = post(&app, "/api/auth/google", json!({"credential": cred, "role": "teacher"}), "10.9.0.1").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(r.error(), "teacher_signup_closed");
    let made: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email = $1)")
        .bind(&email)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!made);

    // The same person may still sign up as a student.
    let r = post(&app, "/api/auth/google", json!({"credential": cred, "role": "student"}), "10.9.0.1").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["role"], json!("student"));

    // Password sign-up switched on: still no teacher.
    let mut open = default_config();
    open.password_registration_enabled = true;
    open.password_login_roles = vec!["admin".into(), "teacher".into(), "student".into()];
    let app2 = common::app(state(pool.clone(), open));
    let r = post(
        &app2,
        "/api/auth/register",
        json!({"name": "Would Be", "email": unique_email("pw-teacher"), "password": PW, "role": "teacher"}),
        "10.9.0.2",
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(r.error(), "teacher_signup_closed");
}

/// With teacher sign-up closed, the owner adds a teacher in one of two ways,
/// both checked here: (a) the admin creates the account by e-mail (no password
/// needed) and the teacher's first Google sign-in with that address links it;
/// (b) she signs up as a student and the admin changes her role.
#[tokio::test]
async fn owner_adds_a_teacher_by_account_or_by_role_change() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let app = app(state_with_google(pool.clone(), cfg.clone()));
    let (admin, _) = insert_password_user(&pool, "admin", PW).await;
    let a = bearer(&cfg, admin, "admin");

    // (a) Account created by the admin, without a password.
    let email = unique_email("new-teacher");
    let r = call(
        &app,
        Method::POST,
        "/api/users",
        Some(json!({"name": "New Teacher", "email": email, "role": "teacher"})),
        &[("authorization", &a)],
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let cred = format!("sub-{}|{email}|New Teacher", Uuid::new_v4().simple());
    let r = post(&app, "/api/auth/google", json!({"credential": cred}), "10.9.0.3").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["user"]["role"], json!("teacher"));

    // (b) Student account promoted by the admin.
    let email = unique_email("promoted");
    let cred = format!("sub-{}|{email}|Promoted", Uuid::new_v4().simple());
    let r = post(&app, "/api/auth/google", json!({"credential": cred, "role": "student"}), "10.9.0.4").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let id = r.json["user"]["id"].as_str().unwrap().to_string();
    let r = call(
        &app,
        Method::PUT,
        &format!("/api/admin/users/{id}/role"),
        Some(json!({"role": "teacher"})),
        &[("authorization", &a)],
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = post(&app, "/api/auth/google", json!({"credential": cred}), "10.9.0.4").await;
    assert_eq!(r.json["user"]["role"], json!("teacher"), "{}", r.text);
}

// ---------------------------------------------------------------- S8, S9

/// Opens the live-session WebSocket on a real server. Returns the HTTP status
/// of the upgrade and, on 101, the first text frame (the room state).
fn ws_join(addr: std::net::SocketAddr, session: Uuid, token: &str) -> (u16, Option<Value>, TcpStream) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let req = format!(
        "GET /api/ws/session/{session}?token={token} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\n\
         Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    s.write_all(req.as_bytes()).unwrap();
    // Read the HTTP head byte by byte so no frame bytes are lost.
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if s.read(&mut b).unwrap() == 0 {
            break;
        }
        head.push(b[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let code: u16 = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    if code != 101 {
        return (code, None, s);
    }
    (code, Some(read_text_frame(&mut s)), s)
}

fn read_text_frame(s: &mut TcpStream) -> Value {
    let mut h = [0u8; 2];
    s.read_exact(&mut h).unwrap();
    let mut len = (h[1] & 0x7f) as usize;
    if len == 126 {
        let mut l = [0u8; 2];
        s.read_exact(&mut l).unwrap();
        len = u16::from_be_bytes(l) as usize;
    } else if len == 127 {
        let mut l = [0u8; 8];
        s.read_exact(&mut l).unwrap();
        len = u64::from_be_bytes(l) as usize;
    }
    let mut payload = vec![0u8; len];
    s.read_exact(&mut payload).unwrap();
    serde_json::from_slice(&payload).unwrap_or(Value::Null)
}

fn own_role(state: &Value, me: Uuid) -> Option<String> {
    let text = state.to_string();
    let parts = find_participants(state)?;
    let _ = text;
    parts
        .iter()
        .find(|p| p["user_id"] == json!(me.to_string()))
        .and_then(|p| p["role"].as_str().map(str::to_string))
}

fn find_participants(v: &Value) -> Option<Vec<Value>> {
    if let Some(arr) = v.get("participants").and_then(Value::as_array) {
        return Some(arr.clone());
    }
    match v {
        Value::Object(map) => map.values().find_map(find_participants),
        _ => None,
    }
}

async fn serve(state: maqraa::api::AppState) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = maqraa::api::router::build_router(state);
    tokio::spawn(async move {
        axum::serve(listener, router.into_make_service_with_connect_info::<std::net::SocketAddr>())
            .await
            .unwrap();
    });
    addr
}

/// S8: the WebSocket follows the role in the database, not the one in the
/// 24-hour token. S9: an admin joins as an observer, not as the teacher, and
/// does not take a seat.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s8_s9_websocket_uses_database_role_and_admin_is_observer() {
    let Some(pool) = test_pool().await else { return };
    let cfg = default_config();
    let st = state(pool.clone(), cfg.clone());
    let addr = serve(st).await;
    let tok = |id: Uuid, role: &str| maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap();

    let (teacher, _) = insert_password_user(&pool, "teacher", PW).await;
    let (student, _) = insert_password_user(&pool, "student", PW).await;
    let (admin, _) = insert_password_user(&pool, "admin", PW).await;
    let (demoted, _) = insert_password_user(&pool, "student", PW).await;
    let r = room(&pool, teacher, "Live").await;
    sqlx::query("UPDATE rooms SET max_students = 1 WHERE id = $1").bind(r).execute(&pool).await.unwrap();
    enrol(&pool, r, student, "approved").await;
    let sess = session(&pool, r, "in_progress").await;

    // S8: a token that still says "admin" for an account that is now a student.
    let (code, _, _s0) = tokio::task::spawn_blocking({
        let t = tok(demoted, "admin");
        move || ws_join(addr, sess, &t)
    })
    .await
    .unwrap();
    assert_eq!(code, 403, "a stale admin token must not open the session");

    // S9: student first, then the admin, then the teacher (room of one seat).
    let (code, _, _s1) = tokio::task::spawn_blocking({
        let t = tok(student, "student");
        move || ws_join(addr, sess, &t)
    })
    .await
    .unwrap();
    assert_eq!(code, 101);
    let (code, st_admin, _s2) = tokio::task::spawn_blocking({
        let t = tok(admin, "admin");
        move || ws_join(addr, sess, &t)
    })
    .await
    .unwrap();
    assert_eq!(code, 101);
    assert_eq!(own_role(st_admin.as_ref().unwrap(), admin).as_deref(), Some("observer"), "{:?}", st_admin);
    let (code, st_teacher, _s3) = tokio::task::spawn_blocking({
        let t = tok(teacher, "teacher");
        move || ws_join(addr, sess, &t)
    })
    .await
    .unwrap();
    assert_eq!(code, 101);
    assert_eq!(
        own_role(st_teacher.as_ref().unwrap(), teacher).as_deref(),
        Some("teacher"),
        "the observer must not take the teacher's seat: {:?}",
        st_teacher
    );
}

// ---------------------------------------------------------------- S10

/// S10 (guards): role changes that break data or lock out an admin are refused.
#[tokio::test]
async fn s10_role_changes_are_guarded() {
    let Some(w) = World::new().await else { return };
    let a = w.auth(w.admin, "admin");
    let put_role = |id: Uuid, body: Value| {
        let a = a.clone();
        let app = w.app.clone();
        async move { call(&app, Method::PUT, &format!("/api/admin/users/{id}/role"), Some(body), &[("authorization", &a)]).await }
    };
    let put_user = |id: Uuid, body: Value| {
        let a = a.clone();
        let app = w.app.clone();
        async move { call(&app, Method::PUT, &format!("/api/users/{id}"), Some(body), &[("authorization", &a)]).await }
    };

    // A teacher with halaqat cannot become a student.
    let r = put_role(w.t1, json!({"role": "student"})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "teacher_has_rooms");

    // An admin cannot be demoted through the API (nor the last one).
    let (a2, _) = insert_password_user(&w.pool, "admin", PW).await;
    let r = put_role(a2, json!({"role": "teacher"})).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    // Nor can the admin change her own role.
    let r = put_role(w.admin, json!({"role": "teacher"})).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);

    // A student with enrolments: refused unless the enrolments are dropped.
    let r = put_role(w.st1, json!({"role": "teacher"})).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(r.error(), "has_enrollments");
    let role: String = sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
        .bind(w.st1)
        .fetch_one(&w.pool)
        .await
        .unwrap();
    assert_eq!(role, "student");
    let r = put_role(w.st1, json!({"role": "teacher", "drop_enrollments": true})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let left: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM enrollments WHERE student_id = $1 AND status IN ('pending', 'approved')",
    )
    .bind(w.st1)
    .fetch_one(&w.pool)
    .await
    .unwrap();
    assert_eq!(left, 0);

    // A teacher with no halaqat may become a student; other edits still work.
    let (t3, _) = insert_password_user(&w.pool, "teacher", PW).await;
    let r = put_role(t3, json!({"role": "student"})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = put_user(w.t2, json!({"name": "Renamed Teacher"})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Sending the unchanged role is not a change.
    let r = put_user(w.t2, json!({"role": "teacher", "name": "Renamed Again"})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}

// ---------------------------------------------------------------- S12

/// S12: a student sees her own attendance row only, not the class sheet with notes.
#[tokio::test]
async fn s12_student_sees_only_her_own_attendance_row() {
    let Some(w) = World::new().await else { return };
    let sess = session(&w.pool, w.r1, "completed").await;

    let r = w.get(&format!("/api/sessions/{sess}"), &w.auth(w.st1, "student")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids(&r.json["attendance"], "student_id"), vec![w.st1.to_string()], "{}", r.text);
    assert!(!r.text.contains(&w.st3.to_string()));

    let r = w.get(&format!("/api/sessions/{sess}"), &w.auth(w.t1, "teacher")).await;
    assert_eq!(ids(&r.json["attendance"], "student_id"), sorted(vec![w.st1.to_string(), w.st3.to_string()]));
    let r = w.get(&format!("/api/sessions/{sess}"), &w.auth(w.t2, "teacher")).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let _ = w.st2;
    let _ = w.r2;
}

/// S2 (student side, found while checking phase 0): a student whose request was
/// rejected no longer reads a private halaqah, and only an approved student gets
/// its invitation token (a rejected one could re-enter through it).
#[tokio::test]
async fn s2_student_needs_an_open_request_and_approval_for_the_token() {
    let Some(w) = World::new().await else { return };
    let token = share_link(&w.pool, w.r1, w.t1).await;
    let (pending, _) = insert_password_user(&w.pool, "student", PW).await;
    let (rejected, _) = insert_password_user(&w.pool, "student", PW).await;
    enrol(&w.pool, w.r1, pending, "pending").await;
    enrol(&w.pool, w.r1, rejected, "rejected").await;
    let uri = format!("/api/rooms/{}", w.r1);

    let r = w.get(&uri, &w.auth(rejected, "student")).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert!(!r.text.contains(&token));

    let r = w.get(&uri, &w.auth(pending, "student")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["my_status"], json!("pending"));
    assert_eq!(r.json["share_token"], Value::Null, "{}", r.text);

    let r = w.get(&uri, &w.auth(w.st1, "student")).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["share_token"], json!(token));

    // A public halaqah stays readable to any student, without its token unless approved.
    sqlx::query("UPDATE rooms SET is_public = true WHERE id = $1").bind(w.r1).execute(&w.pool).await.unwrap();
    let r = w.get(&uri, &w.auth(w.st2, "student")).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["share_token"], Value::Null, "{}", r.text);
}
