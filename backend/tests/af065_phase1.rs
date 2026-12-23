// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-065 phase 1: a مشرفة المنصة (`platform_staff`) is the teacher of her
//! own حلقات. One role, no second role stored: the halaqah's `teacher_id`
//! decides. (Certificates in her own halaqah: `af047_certificates.rs`; the
//! live relation itself: `authz::scope` unit tests.)
//!
//! - She names herself as the teacher: in the picker, of a free halaqah, of
//!   a group in a مقرر.
//! - Live sound: the teacher's token in her own halaqah, a listener in every
//!   other.
//! - Attendance and grades in her own halaqah; her staff powers elsewhere
//!   stay.
//! - `mine=true` on the rooms and upcoming lists: hers only; the plain lists
//!   are still the whole platform's.
//! - «ابدئي حلقة الآن»: in her own halaqah, never another teacher's (named or
//!   not, the admin too), never inside a مقرر group; no group is made for the
//!   super admin. A scheduled حلقة of another teacher may still be started.
//! - Her own change request or pending group, filed before she was raised to
//!   مشرفة المنصة, is decided by another.
//! - The qiraat on her profile: optional until she teaches a group.
//! - Role change and delete: her halaqat are handed over first.
//!
//! Needs `TEST_DATABASE_URL`; without it the database part is skipped.

mod common;

use axum::http::{Method, StatusCode};
use base64::Engine;
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    admin: Uuid,
    /// The مشرفة المنصة of the test.
    staff: Uuid,
    teacher: Uuid,
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let cfg = default_config();
        let app = app(state_with_google(pool.clone(), cfg.clone()));
        let mut ids = Vec::new();
        for role in ["admin", "platform_staff", "teacher"] {
            ids.push(insert_password_user(&pool, role, PW).await.0);
        }
        Some(Fx { pool, cfg, app, admin: ids[0], staff: ids[1], teacher: ids[2] })
    }

    async fn user(&self, role: &str) -> Uuid {
        insert_password_user(&self.pool, role, PW).await.0
    }

    async fn req(&self, who: Uuid, method: Method, uri: &str, body: Option<Value>) -> Reply {
        // The role in the token decides nothing (it is read from the database).
        let token = maqraa::auth::jwt::create_token(who, "student", &self.cfg.jwt_secret).unwrap();
        let bearer = format!("Bearer {token}");
        call(&self.app, method, uri, body, &[("authorization", &bearer), ("x-real-ip", "10.65.0.1")]).await
    }

    async fn get(&self, who: Uuid, uri: &str) -> Reply {
        self.req(who, Method::GET, uri, None).await
    }

    async fn post(&self, who: Uuid, uri: &str, body: Value) -> Reply {
        self.req(who, Method::POST, uri, Some(body)).await
    }

    async fn put(&self, who: Uuid, uri: &str, body: Value) -> Reply {
        self.req(who, Method::PUT, uri, Some(body)).await
    }

    async fn room(&self, teacher: Uuid) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO rooms (id, name, teacher_id, max_students, is_active) \
             VALUES (gen_random_uuid(), 'af065', $1, 20, true) RETURNING id",
        )
        .bind(teacher)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// A حلقة `minutes` from now (negative: past).
    async fn session(&self, room: Uuid, minutes: i64, status: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status, started_at) \
             VALUES ($1, $2, 60, $3::session_status, CASE WHEN $3 = 'scheduled' THEN NULL ELSE $2 END) RETURNING id",
        )
        .bind(room)
        .bind(Utc::now() + Duration::minutes(minutes))
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn enrolled(&self, room: Uuid) -> Uuid {
        let student = self.user("student").await;
        sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
            .bind(room)
            .bind(student)
            .execute(&self.pool)
            .await
            .unwrap();
        student
    }

    /// A published مقرر whose registration opens in 10 days.
    async fn course(&self) -> Uuid {
        let now = Utc::now();
        let today = now.date_naive();
        sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at) \
             VALUES ('مقرر التجربة', '2026/2027', 'Asia/Muscat', $1, $2, $3, $4, NOW()) RETURNING id",
        )
        .bind(now + Duration::days(10))
        .bind(now + Duration::days(20))
        .bind(today + Duration::days(25))
        .bind(today + Duration::days(80))
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn teacher_of(&self, room: Uuid) -> Option<Uuid> {
        sqlx::query_scalar("SELECT teacher_id FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_optional(&self.pool)
            .await
            .unwrap()
    }

    async fn sessions_in(&self, room: Uuid) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE room_id = $1")
            .bind(room)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

fn code(r: &Reply) -> &str {
    r.json["code"].as_str().unwrap_or("")
}

fn uuid_at(v: &Value) -> Uuid {
    v.as_str().unwrap().parse().unwrap()
}

/// The `room_id` / `id` values of a list answer.
fn ids(list: &Value, key: &str) -> Vec<Uuid> {
    list.as_array().unwrap().iter().map(|x| uuid_at(&x[key])).collect()
}

fn jwt_claims(token: &str) -> Value {
    let payload = token.split('.').nth(1).unwrap();
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

/// She is offered in the teacher picker with her role; the admin is not. A
/// free halaqah and a مقرر group are made in her own name; an account that
/// does not teach is still refused.
#[tokio::test]
async fn t_she_names_herself_as_the_teacher() {
    let Some(f) = Fx::new().await else { return };
    let r = f.get(f.staff, "/api/teachers").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let me = r.json.as_array().unwrap().iter().find(|x| uuid_at(&x["id"]) == f.staff).expect("in the picker");
    assert_eq!(me["role"], json!("platform_staff"));
    assert!(!ids(&r.json, "id").contains(&f.admin), "the super admin does not teach");

    let r = f.post(f.staff, "/api/rooms", json!({ "name": "حلقات المشرفة", "teacher_id": f.staff })).await;
    assert!(r.status.is_success(), "{} {}", r.status, r.text);
    assert_eq!(uuid_at(&r.json["teacher_id"]), f.staff);
    // As before: for an أميرة; not for a طالبة or the super admin.
    let r = f.post(f.staff, "/api/rooms", json!({ "name": "حلقات أميرة", "teacher_id": f.teacher })).await;
    assert!(r.status.is_success(), "{} {}", r.status, r.text);
    for who in [f.user("student").await, f.admin] {
        let r = f.post(f.staff, "/api/rooms", json!({ "name": "x", "teacher_id": who })).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.text);
    }

    // A group in a مقرر for herself, confirmed at once.
    let course = f.course().await;
    let r = f
        .post(
            f.staff,
            &format!("/api/courses/{course}/series"),
            json!({ "teacher_id": f.staff, "weekday": 1, "start_minute": 600, "delivery_mode": "online", "draft": false }),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let (teacher, state): (Uuid, String) =
        sqlx::query_as("SELECT teacher_id, series_state FROM rooms WHERE course_id = $1")
            .bind(course)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!((teacher, state.as_str()), (f.staff, "confirmed"));

    // Her open sheet there is in her own teaching reminders.
    let series: Uuid =
        sqlx::query_scalar("SELECT id FROM rooms WHERE course_id = $1").bind(course).fetch_one(&f.pool).await.unwrap();
    let student = f.enrolled(series).await;
    let ended = f.session(series, 120, "scheduled").await;
    sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended) VALUES ($1, $2, false)")
        .bind(ended)
        .bind(student)
        .execute(&f.pool)
        .await
        .unwrap();
    // Ended two hours later (a sheet row added after the end is dropped).
    sqlx::query("UPDATE sessions SET status = 'completed', scheduled_at = NOW() - interval '2 hours' WHERE id = $1")
        .bind(ended)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.get(f.staff, "/api/me/teaching-reminders").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids(&r.json["open_attendance"], "session_id"), vec![ended], "{}", r.text);

    // «ابدئي حلقة الآن» never puts a hand-made حلقة in a مقرر group, named or
    // not (she has a free halaqah too, so archive it first).
    sqlx::query("UPDATE rooms SET is_active = false WHERE teacher_id = $1 AND course_id IS NULL")
        .bind(f.staff)
        .execute(&f.pool)
        .await
        .unwrap();
    let before = f.sessions_in(series).await;
    assert!(before > 0, "the مقرر made its حلقات");
    for body in [json!({ "room_id": series }), json!({})] {
        let r = f.post(f.staff, "/api/sessions/instant", body).await;
        assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "course_series_generated"), "{}", r.text);
    }
    assert_eq!(f.sessions_in(series).await, before);
    sqlx::query("DELETE FROM rooms WHERE course_id = $1").bind(course).execute(&f.pool).await.unwrap();
    sqlx::query("DELETE FROM courses WHERE id = $1").bind(course).execute(&f.pool).await.unwrap();
}

/// The sound token: microphone and screen in her own halaqah, with no need to
/// sit in the session channel first; in another teacher's she is a listener,
/// as before (`409 join_session_first` until she is in the list).
#[tokio::test]
async fn t_live_token_teacher_in_her_own_listener_elsewhere() {
    let Some(f) = Fx::new().await else { return };
    let own = f.session(f.room(f.staff).await, -5, "in_progress").await;
    let other = f.session(f.room(f.teacher).await, -5, "in_progress").await;

    let r = f.post(f.staff, "/api/livekit/token", json!({ "session_id": own })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let mine = jwt_claims(r.json["token"].as_str().unwrap());
    let r = f.post(f.teacher, "/api/livekit/token", json!({ "session_id": other })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let hers = jwt_claims(r.json["token"].as_str().unwrap());
    assert_eq!(mine["video"]["canPublish"], json!(true), "{mine}");
    assert!(
        mine["video"]["canPublishSources"].as_array().unwrap().contains(&json!("microphone")),
        "{mine}"
    );
    for key in ["canPublish", "canPublishSources", "canPublishData", "canSubscribe"] {
        assert_eq!(mine["video"][key], hers["video"][key], "{key}: exactly the أميرة's grant");
    }

    let r = f.post(f.staff, "/api/livekit/token", json!({ "session_id": other })).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "join_session_first"), "{}", r.text);
    // Another مشرفة المنصة listens in this one's halaqah.
    let colleague = f.user("platform_staff").await;
    let r = f.post(colleague, "/api/livekit/token", json!({ "session_id": own })).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "join_session_first"), "{}", r.text);
}

/// She starts, takes attendance and grades in her own halaqah, and keeps the
/// same staff powers in another teacher's.
#[tokio::test]
async fn t_attendance_and_grades_own_and_elsewhere() {
    let Some(f) = Fx::new().await else { return };
    for teacher in [f.staff, f.teacher] {
        let room = f.room(teacher).await;
        let student = f.enrolled(room).await;
        let session = f.session(room, 5, "scheduled").await;
        // Her row on the sheet, as every way of making a حلقة adds it.
        sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended) VALUES ($1, $2, false)")
            .bind(session)
            .bind(student)
            .execute(&f.pool)
            .await
            .unwrap();
        let r = f.put(f.staff, &format!("/api/sessions/{session}"), json!({ "status": "in_progress" })).await;
        assert_eq!(r.status, StatusCode::OK, "start: {}", r.text);
        let r = f
            .put(
                f.staff,
                &format!("/api/sessions/{session}/attendance"),
                json!({ "attendance": [{ "student_id": student, "attended": true }] }),
            )
            .await;
        assert!(r.status.is_success(), "attendance: {} {}", r.status, r.text);
        let r = f
            .post(
                f.staff,
                "/api/recitations",
                json!({ "student_id": student, "room_id": room, "session_id": session, "surah": 1,
                        "ayah_start": 1, "ayah_end": 7, "grade": "good" }),
            )
            .await;
        assert!(r.status.is_success(), "grade: {} {}", r.status, r.text);
        let graded_by: Option<Uuid> =
            sqlx::query_scalar("SELECT teacher_id FROM recitations WHERE student_id = $1")
                .bind(student)
                .fetch_one(&f.pool)
                .await
                .unwrap();
        assert_eq!(graded_by, Some(f.staff));
        // One running حلقة per teacher: end it before the next.
        let r = f.put(f.staff, &format!("/api/sessions/{session}"), json!({ "status": "completed" })).await;
        assert_eq!(r.status, StatusCode::OK, "end: {}", r.text);
    }
}

/// `mine=true`: only what she teaches herself; without it, every halaqah as
/// before. Her due حلقة stays in her list until its end.
#[tokio::test]
async fn t_mine_lists() {
    let Some(f) = Fx::new().await else { return };
    let own = f.room(f.staff).await;
    let theirs = f.room(f.teacher).await;
    let due = f.session(own, -10, "scheduled").await;
    let soon = f.session(own, 1, "scheduled").await;
    f.session(own, -120, "scheduled").await;
    f.session(theirs, 1, "scheduled").await;

    let r = f.get(f.staff, "/api/rooms?mine=true&limit=100").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids(&r.json["items"], "id"), vec![own]);
    let r = f.get(f.staff, "/api/rooms?limit=100").await;
    let all = ids(&r.json["items"], "id");
    assert!(all.contains(&own) && all.contains(&theirs), "the plain list is the whole platform's");

    let r = f.get(f.staff, "/api/sessions/upcoming?mine=true").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids(&r.json, "id"), vec![due, soon], "{}", r.text);
    let r = f.get(f.staff, "/api/sessions/upcoming").await;
    assert!(!ids(&r.json, "id").contains(&due), "the plain list is unchanged");

    // For an أميرة `mine` is what she sees anyway.
    let r = f.get(f.teacher, "/api/rooms?mine=true").await;
    assert_eq!(ids(&r.json["items"], "id"), vec![theirs]);
}

/// «ابدئي حلقة الآن» with no group named: another teacher's group is never
/// used; with none of her own she gets one, as its teacher; with one, it
/// starts there. Her sound token is the teacher's.
#[tokio::test]
async fn t_instant_start_is_in_her_own_halaqah() {
    let Some(f) = Fx::new().await else { return };
    let theirs = f.room(f.teacher).await;
    let r = f.post(f.staff, "/api/sessions/instant", json!({ "room_id": null, "create_new": false })).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let (made, first) = (uuid_at(&r.json["room_id"]), uuid_at(&r.json["session_id"]));
    assert_ne!(made, theirs);
    assert_eq!(f.teacher_of(made).await, Some(f.staff));
    assert_eq!(f.sessions_in(theirs).await, 0, "the أميرة's group is not touched");
    let r = f.post(f.staff, "/api/livekit/token", json!({ "session_id": first })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(jwt_claims(r.json["token"].as_str().unwrap())["video"]["canPublish"], json!(true));

    let r = f.put(f.staff, &format!("/api/sessions/{first}"), json!({ "status": "completed" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let r = f.post(f.staff, "/api/sessions/instant", json!({})).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(uuid_at(&r.json["room_id"]), made, "her one halaqah, not a second one");
}

/// A مشرفة المنصة with halaqat is not lowered to طالبة; she may become an
/// أميرة and keep them. Deleting her: her halaqat move first, to an أميرة or
/// to another مشرفة المنصة, who is in the delete dialog's list.
#[tokio::test]
async fn t_role_change_and_delete_with_halaqat() {
    let Some(f) = Fx::new().await else { return };
    let room = f.room(f.staff).await;
    let student = f.enrolled(room).await;
    let past = f.session(room, -600, "completed").await;

    let uri = format!("/api/admin/users/{}/role", f.staff);
    let r = f.put(f.admin, &uri, json!({ "role": "student" })).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "teacher_has_rooms"), "{}", r.text);
    let lowered = f.user("platform_staff").await;
    let kept = f.room(lowered).await;
    let r = f.put(f.admin, &format!("/api/admin/users/{lowered}/role"), json!({ "role": "teacher" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.teacher_of(kept).await, Some(lowered));

    let to = f.user("platform_staff").await;
    let uri = format!("/api/users/{}", f.staff);
    let r = f.get(f.admin, &format!("{uri}/delete-preview")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids(&r.json["rooms"], "id"), vec![room], "{}", r.text);
    assert!(r.text.contains(&to.to_string()), "a مشرفة المنصة may take them: {}", r.text);
    // Never without a choice, and never by a colleague of the same rank.
    let r = f.req(f.admin, Method::DELETE, &uri, None).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "teacher_has_rooms"), "{}", r.text);
    let r = f.req(to, Method::DELETE, &format!("{uri}?move_rooms_to={to}"), None).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);

    // An account that does not teach is refused, naming who may take them.
    let r = f.req(f.admin, Method::DELETE, &format!("{uri}?move_rooms_to={student}"), None).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_move_target"), "{}", r.text);
    assert!(r.text.contains("مشرفة المنصة"), "{}", r.text);

    let r = f.req(f.admin, Method::DELETE, &format!("{uri}?move_rooms_to={to}"), None).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert_eq!(f.teacher_of(room).await, Some(to));
    let kept: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM sessions WHERE id = $1), \
                (SELECT COUNT(*) FROM enrollments WHERE room_id = $2 AND student_id = $3)",
    )
    .bind(past)
    .bind(room)
    .bind(student)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(kept, (1, 1), "the حلقة and the طالبة stay");
}

// ─── Review fixes ─────────────────────────────────────────────────────────

impl Fx {
    /// A confirmed group of `teacher` in a new مقرر, with its حلقات.
    async fn series(&self, teacher: Uuid) -> (Uuid, Uuid) {
        let course = self.course().await;
        let r = self
            .post(
                self.admin,
                &format!("/api/courses/{course}/series"),
                json!({ "teacher_id": teacher, "weekday": 1, "start_minute": 600, "delivery_mode": "online", "draft": false }),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        (course, uuid_at(&r.json["id"]))
    }

    async fn drop_course(&self, course: Uuid) {
        sqlx::query("DELETE FROM rooms WHERE course_id = $1").bind(course).execute(&self.pool).await.unwrap();
        sqlx::query("DELETE FROM courses WHERE id = $1").bind(course).execute(&self.pool).await.unwrap();
    }

    async fn promote(&self, who: Uuid) {
        let r = self
            .put(self.admin, &format!("/api/admin/users/{who}/role"), json!({ "role": "platform_staff" }))
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }

    async fn status_of(&self, session: Uuid) -> String {
        sqlx::query_scalar("SELECT status::text FROM sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

/// The entry of `id` in a list answer.
fn entry(list: &Value, id: Uuid) -> Option<Value> {
    list.as_array().unwrap().iter().find(|x| uuid_at(&x["id"]) == id).cloned()
}

/// An أميرة asks to cancel a حلقة and is then raised to مشرفة المنصة: the
/// request stays pending, she still cannot decide it, and another مشرفة
/// المنصة does.
#[tokio::test]
async fn t_own_change_request_after_promotion() {
    let Some(f) = Fx::new().await else { return };
    let (course, room) = f.series(f.teacher).await;
    let session: Uuid =
        sqlx::query_scalar("SELECT id FROM sessions WHERE room_id = $1 ORDER BY scheduled_at LIMIT 1")
            .bind(room)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    let r = f
        .post(
            f.teacher,
            &format!("/api/sessions/{session}/change-requests"),
            json!({ "kind": "cancel", "reason": "سفر" }),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let q = uuid_at(&r.json["id"]);
    let uri = format!("/api/change-requests/{q}");
    let r = f.post(f.teacher, &format!("{uri}/approve"), json!({})).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "own_request"), "{}", r.text);

    f.promote(f.teacher).await;
    for (what, body) in [("approve", json!({})), ("reject", json!({ "note": "لا" }))] {
        let r = f.post(f.teacher, &format!("{uri}/{what}"), body).await;
        assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "own_request"), "{what}: {}", r.text);
    }
    let r = f.get(f.teacher, &format!("{uri}/preview")).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "own_request"), "{}", r.text);
    assert_eq!(f.status_of(session).await, "scheduled");

    // She reads it, with nothing to press; her colleague and the admin decide.
    let list = format!("/api/change-requests?course_id={course}");
    let hers = entry(&f.get(f.teacher, &list).await.json, q).expect("visible to her, read-only");
    assert_eq!(hers["status"], json!("pending"));
    for key in ["can_decide", "can_approve", "can_withdraw"] {
        assert_eq!(hers[key], json!(false), "{key}");
    }
    let mine = entry(&f.get(f.teacher, "/api/me/change-requests").await.json, q).unwrap();
    assert_eq!((&mine["can_decide"], &mine["can_withdraw"]), (&json!(false), &json!(false)), "{mine}");
    for who in [f.staff, f.admin] {
        let row = entry(&f.get(who, &list).await.json, q).expect("waits for another decider");
        assert_eq!((&row["can_decide"], &row["can_approve"]), (&json!(true), &json!(true)), "{row}");
    }
    // Handed over to another أميرة, it is still the one she asked for.
    let other = f.user("teacher").await;
    sqlx::query("UPDATE rooms SET teacher_id = $2 WHERE id = $1").bind(room).bind(other).execute(&f.pool).await.unwrap();
    let r = f.post(f.teacher, &format!("{uri}/approve"), json!({})).await;
    assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "own_request"), "{}", r.text);

    let r = f.post(f.staff, &format!("{uri}/approve"), json!({})).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.status_of(session).await, "cancelled");
    f.drop_course(course).await;
}

/// The same for a group of hers that waits for approval in a مقرر.
#[tokio::test]
async fn t_own_pending_series_after_promotion() {
    let Some(f) = Fx::new().await else { return };
    let (course, room) = f.series(f.teacher).await;
    sqlx::query("UPDATE rooms SET series_approval = 'pending', series_submitted_at = NOW() WHERE id = $1")
        .bind(room)
        .execute(&f.pool)
        .await
        .unwrap();
    f.promote(f.teacher).await;
    let state = || async {
        sqlx::query_scalar::<_, Option<String>>("SELECT series_approval FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&f.pool)
            .await
            .unwrap()
    };
    assert_eq!(state().await.as_deref(), Some("pending"), "a promotion decides nothing");

    let uri = format!("/api/series/{room}/approval");
    for body in [json!({ "decision": "approve" }), json!({ "decision": "return", "note": "x" })] {
        let r = f.post(f.teacher, &uri, body).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    }
    assert_eq!(state().await.as_deref(), Some("pending"));
    let list = format!("/api/series/approvals?course_id={course}");
    for (who, may) in [(f.teacher, false), (f.staff, true), (f.admin, true)] {
        let row = entry(&f.get(who, &list).await.json, room).expect("still listed");
        assert_eq!(row["can_approve"], json!(may), "{row}");
    }
    let r = f.post(f.staff, &uri, json!({ "decision": "approve" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(state().await.as_deref(), Some("approved"));
    f.drop_course(course).await;
}

/// «ابدئي حلقة الآن» naming another أميرة's group: refused to a مشرفة المنصة
/// and to the admin, whether that أميرة is live or not (she is never left with
/// two running حلقات). Starting her scheduled حلقة stays a staff right.
#[tokio::test]
async fn t_instant_refused_in_another_teachers_group() {
    let Some(f) = Fx::new().await else { return };
    for who in [f.staff, f.admin] {
        let teacher = f.user("teacher").await;
        let room = f.room(teacher).await;
        for live in [false, true] {
            if live {
                f.session(room, -5, "in_progress").await;
            }
            let before = f.sessions_in(room).await;
            let r = f.post(who, "/api/sessions/instant", json!({ "room_id": room })).await;
            assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "forbidden"), "{}", r.text);
            assert_eq!(f.sessions_in(room).await, before);
        }

        let teacher = f.user("teacher").await;
        let due = f.session(f.room(teacher).await, 5, "scheduled").await;
        let r = f.put(who, &format!("/api/sessions/{due}"), json!({ "status": "in_progress" })).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(f.status_of(due).await, "in_progress");
    }
}

/// The super admin does not teach: no group is made in her name.
#[tokio::test]
async fn t_instant_makes_no_group_for_the_admin() {
    let Some(f) = Fx::new().await else { return };
    for body in [json!({}), json!({ "room_id": null, "create_new": false }), json!({ "create_new": true })] {
        let r = f.post(f.admin, "/api/sessions/instant", body).await;
        assert_eq!((r.status, code(&r)), (StatusCode::FORBIDDEN, "forbidden"), "{}", r.text);
    }
    let rooms: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rooms WHERE teacher_id = $1")
        .bind(f.admin)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(rooms, 0);
}

/// The qiraat she teaches: optional for a مشرفة المنصة until she teaches a
/// group (an archived one does not count), always required of an أميرة and a
/// مشرفة الأميرات. `qiraat_required` on the user tells the website.
#[tokio::test]
async fn t_qiraat_on_the_profile() {
    let Some(f) = Fx::new().await else { return };
    let body = |qiraat: Value| {
        json!({ "gender": "female", "birth_year": 1990, "country": "OM", "phone": "+96891234567",
                "university_code": "a_sharqiyah", "qiraat_taught": qiraat })
    };
    let supervisor = f.user("supervisor").await;
    for who in [f.teacher, supervisor] {
        assert_eq!(f.get(who, "/api/auth/me").await.json["qiraat_required"], json!(true));
        let r = f.put(who, "/api/profile", body(json!([]))).await;
        assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "qiraat_required"), "{}", r.text);
    }

    let saved = |r: &Reply| (r.status, r.json["qiraat_taught"].clone(), r.json["qiraat_required"].clone());
    let r = f.put(f.staff, "/api/profile", body(json!([]))).await;
    assert_eq!(saved(&r), (StatusCode::OK, json!([]), json!(false)), "{}", r.text);
    // What she chooses is kept, and still checked.
    let r = f.put(f.staff, "/api/profile", body(json!(["hafs_asim"]))).await;
    assert_eq!(saved(&r), (StatusCode::OK, json!(["hafs_asim"]), json!(false)), "{}", r.text);
    let r = f.put(f.staff, "/api/profile", body(json!(["nope"]))).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_qiraat"), "{}", r.text);

    let room = f.room(f.staff).await;
    assert_eq!(f.get(f.staff, "/api/auth/me").await.json["qiraat_required"], json!(true));
    let r = f.put(f.staff, "/api/profile", body(json!([]))).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "qiraat_required"), "{}", r.text);
    sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1").bind(room).execute(&f.pool).await.unwrap();
    let r = f.put(f.staff, "/api/profile", body(json!([]))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
}
