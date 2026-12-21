// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-062: the admin deletes a أميرة who still has حلقات, from the delete
//! dialog of /users: her rooms move to another teaching account, or (only
//! rooms with no record, super admin only) are deleted with her. One
//! transaction; `409 teacher_has_rooms` when neither choice is given.
//!
//! - `GET /api/users/{id}/delete-preview`: her rooms with what they hold,
//!   whether deleting them is allowed, the accounts they can move to.
//! - Move: rooms, sessions (past and future), enrolments, attendance,
//!   recitations, certificates stay and follow the room; her share links and
//!   board drawings inside them move to the new أميرة; issued certificates
//!   still verify; one `user_deleted` audit row names what moved.
//! - Delete: refused for rooms with a held حلقة, recitation, attendance or
//!   certificate (`409 rooms_have_history`) and for platform staff (`403
//!   delete_rooms_forbidden`); otherwise rooms, sessions, enrolments and links
//!   go, the students stay.
//! - Permissions: platform staff move the rooms of an account with no record
//!   of her own; an account with one stays the super admin's (`409
//!   user_has_history`, rolled back). Teachers, supervisors and students are
//!   refused.
//! - Google: her grant is revoked; the moved rooms' sync is queued for the
//!   new أميرة when she is connected; calendar-made Meet rooms go back to the
//!   audio room when she is not; Google-made Meet links are cleared.
//!
//! Needs `TEST_DATABASE_URL`; without it the database part is skipped.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    admin: Uuid,
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let cfg = default_config();
        let app = app(state_with_google(pool.clone(), cfg.clone()));
        let admin = insert_password_user(&pool, "admin", PW).await.0;
        Some(Fx {
            pool,
            cfg,
            app,
            admin,
        })
    }

    fn token(&self, id: Uuid) -> String {
        format!(
            "Bearer {}",
            maqraa::auth::jwt::create_token(id, "student", &self.cfg.jwt_secret).unwrap()
        )
    }

    async fn call(&self, who: Uuid, method: Method, uri: &str) -> Reply {
        let auth = self.token(who);
        call(
            &self.app,
            method,
            uri,
            None,
            &[("authorization", &auth), ("x-real-ip", "10.62.0.1")],
        )
        .await
    }

    async fn delete(&self, who: Uuid, uri: &str) -> Reply {
        self.call(who, Method::DELETE, uri).await
    }

    async fn preview(&self, who: Uuid, id: Uuid) -> Reply {
        self.call(who, Method::GET, &format!("/api/users/{id}/delete-preview"))
            .await
    }

    async fn user(&self, role: &str) -> Uuid {
        insert_password_user(&self.pool, role, PW).await.0
    }

    async fn exists(&self, id: Uuid) -> bool {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn room(&self, teacher: Uuid, name: &str, active: bool) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO rooms (id, name, teacher_id, max_students, is_active) VALUES ($1, $2, $3, 20, $4)")
            .bind(id)
            .bind(format!("{name} {}", &id.simple().to_string()[..6]))
            .bind(teacher)
            .bind(active)
            .execute(&self.pool)
            .await
            .unwrap();
        id
    }

    async fn teacher_of(&self, room: Uuid) -> Option<Uuid> {
        sqlx::query_scalar("SELECT teacher_id FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_optional(&self.pool)
            .await
            .unwrap()
    }

    async fn enrol(&self, room: Uuid, student: Uuid, status: &str) {
        sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, $3)")
            .bind(room)
            .bind(student)
            .bind(status)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    /// A session `hours` from now (negative: past) with `status`.
    async fn session(&self, room: Uuid, hours: i64, status: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
             VALUES ($1, $2, 60, $3::session_status) RETURNING id",
        )
        .bind(room)
        .bind(Utc::now() + Duration::hours(hours))
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn attendance(&self, session: Uuid, student: Uuid, marked_by: Option<Uuid>) {
        sqlx::query(
            "INSERT INTO session_attendance (session_id, student_id, attended, marked_by) VALUES ($1, $2, true, $3)",
        )
        .bind(session)
        .bind(student)
        .bind(marked_by)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn recitation(&self, room: Uuid, student: Uuid, grader: Uuid) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO recitations (student_id, room_id, teacher_id, surah, ayah_start, ayah_end, grade) \
             VALUES ($1, $2, $3, 1, 1, 7, 'good') RETURNING id",
        )
        .bind(student)
        .bind(room)
        .bind(grader)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// An issued, released certificate of `student` in `room`; its serial.
    async fn certificate(&self, student: Uuid, room: Uuid, issued_by: Uuid) -> String {
        let serial = maqraa::certificates::serial::generate();
        sqlx::query(
            "INSERT INTO certificates (serial, student_id, room_id, kind, printed_name, issued_on, hijri_year, \
             hijri_month, hijri_day, snapshot, status, released_at, issued_by) \
             VALUES ($1, $2, $3, 'completion', 'طالبة', CURRENT_DATE, 1448, 1, 1, '{}'::jsonb, 'issued', now(), $4)",
        )
        .bind(&serial)
        .bind(student)
        .bind(room)
        .bind(issued_by)
        .execute(&self.pool)
        .await
        .unwrap();
        serial
    }

    async fn share_link(&self, room: Uuid, by: Uuid) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO share_links (token, target_type, target_id, created_by) \
             VALUES ($1, 'halaqah', $2, $3) RETURNING id",
        )
        .bind(format!("t{}", Uuid::new_v4().simple()))
        .bind(room)
        .bind(by)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn stroke(&self, session: Uuid, by: Uuid) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO session_strokes (session_id, page, points, color, width, created_by) \
             VALUES ($1, 1, '[[0.1,0.1],[0.2,0.2]]'::jsonb, '#EF5350', 0.01, $2) RETURNING id",
        )
        .bind(session)
        .bind(by)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn count(&self, sql: &str, id: Uuid) -> i64 {
        sqlx::query_scalar(sql)
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn audit_details(&self, target: Uuid) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT details FROM audit_log WHERE action = 'user_deleted' AND target_id = $1 ORDER BY id",
        )
        .bind(target)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn verify(&self, serial: &str) -> Reply {
        call(
            &self.app,
            Method::GET,
            &format!("/api/public/certificates/{serial}"),
            None,
            &[("x-real-ip", "10.62.9.9")],
        )
        .await
    }

    /// An active Google connection for `user` (the token is never used).
    async fn google_connect(&self, user: Uuid) {
        sqlx::query(
            "INSERT INTO google_credentials (user_id, refresh_token_enc, scopes, status) \
             VALUES ($1, '\\x00'::bytea, 'calendar', 'active')",
        )
        .bind(user)
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

fn code(r: &Reply) -> &str {
    r.json["code"]
        .as_str()
        .or_else(|| r.json["error"].as_str())
        .unwrap_or("")
}

// ------------------------------------------------------------ preview, 409

#[tokio::test]
async fn t_preview_and_neither_choice() {
    let Some(f) = Fx::new().await else { return };
    let t = f.user("teacher").await;
    let other = f.user("teacher").await;
    let sup = f.user("supervisor").await;
    let st = f.user("student").await;
    let r1 = f.room(t, "الفجر", true).await;
    let r2 = f.room(t, "المؤرشفة", false).await;
    f.enrol(r1, st, "approved").await;
    f.session(r1, 48, "scheduled").await;
    f.session(r1, 72, "scheduled").await;
    f.session(r1, -48, "completed").await;

    let r = f.preview(f.admin, t).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let rooms = r.json["rooms"].as_array().unwrap();
    assert_eq!(rooms.len(), 2, "{}", r.text);
    assert_eq!(rooms[0]["id"], Value::from(r1.to_string()), "active first");
    assert_eq!(rooms[0]["students"], 1);
    assert_eq!(rooms[0]["sessions_upcoming"], 2);
    assert_eq!(rooms[0]["sessions_held"], 1);
    assert_eq!(rooms[1]["id"], Value::from(r2.to_string()));
    assert_eq!(rooms[1]["is_active"], false);
    assert_eq!(r.json["totals"]["students"], 1);
    assert_eq!(
        r.json["delete_rooms_blockers"],
        serde_json::json!(["held_sessions"])
    );
    assert_eq!(r.json["may_delete_rooms"], true);
    assert_eq!(r.json["needs_super_admin"], false);
    let candidates: Vec<String> = r.json["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect();
    assert!(candidates.contains(&other.to_string()), "another teacher");
    assert!(
        candidates.contains(&sup.to_string()),
        "a supervisor teaches too"
    );
    assert!(!candidates.contains(&t.to_string()), "not herself");
    assert!(!candidates.contains(&st.to_string()), "not a student");
    assert!(!candidates.contains(&f.admin.to_string()), "not an admin");

    // A student's preview: no rooms, no candidates.
    let r = f.preview(f.admin, st).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["rooms"], serde_json::json!([]));
    assert_eq!(r.json["candidates"], serde_json::json!([]));

    // Neither choice: 409 with the count, nothing changed.
    let r = f.delete(f.admin, &format!("/api/users/{t}")).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "teacher_has_rooms"),
        "{}",
        r.text
    );
    assert_eq!(r.json["rooms"], 2);
    assert!(
        r.json["message"].as_str().unwrap().contains("لهذه الأميرة"),
        "speaks of her: {}",
        r.text
    );
    // Both choices: 400.
    let r = f
        .delete(
            f.admin,
            &format!("/api/users/{t}?move_rooms_to={other}&delete_rooms=true"),
        )
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "room_options_conflict"),
        "{}",
        r.text
    );
    assert!(f.exists(t).await);
    assert_eq!(f.teacher_of(r1).await, Some(t));
    assert!(f.audit_details(t).await.is_empty());
}

// --------------------------------------------------------------------- move

#[tokio::test]
async fn t_move_keeps_every_record() {
    let Some(f) = Fx::new().await else { return };
    let t = f.user("teacher").await;
    let to = f.user("teacher").await;
    let st = f.user("student").await;
    let room = f.room(t, "العصر", true).await;
    let archived = f.room(t, "قديمة", false).await;
    f.enrol(room, st, "approved").await;
    let past = f.session(room, -24, "completed").await;
    let future = f.session(room, 24, "scheduled").await;
    f.attendance(past, st, Some(t)).await;
    let rec = f.recitation(room, st, t).await;
    let serial = f.certificate(st, room, t).await;
    let link = f.share_link(room, t).await;
    let stroke = f.stroke(past, t).await;
    assert_eq!(f.verify(&serial).await.status, StatusCode::OK);

    // Bad targets: herself, a student, nobody.
    for bad in [t, st, Uuid::new_v4()] {
        let r = f
            .delete(f.admin, &format!("/api/users/{t}?move_rooms_to={bad}"))
            .await;
        assert_eq!(
            (r.status, code(&r)),
            (StatusCode::BAD_REQUEST, "invalid_move_target"),
            "{}",
            r.text
        );
    }
    assert!(f.exists(t).await);

    let r = f
        .delete(f.admin, &format!("/api/users/{t}?move_rooms_to={to}"))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert!(!f.exists(t).await);
    assert!(f.exists(st).await, "the student stays");
    assert_eq!(f.teacher_of(room).await, Some(to));
    assert_eq!(
        f.teacher_of(archived).await,
        Some(to),
        "archived rooms move too"
    );
    assert_eq!(
        f.count("SELECT COUNT(*) FROM sessions WHERE room_id = $1", room)
            .await,
        2
    );
    assert_eq!(
        f.count(
            "SELECT COUNT(*) FROM enrollments WHERE room_id = $1 AND status = 'approved'",
            room
        )
        .await,
        1
    );
    assert_eq!(
        f.count(
            "SELECT COUNT(*) FROM session_attendance WHERE session_id = $1",
            past
        )
        .await,
        1
    );
    let (rec_room, rec_teacher): (Option<Uuid>, Option<Uuid>) =
        sqlx::query_as("SELECT room_id, teacher_id FROM recitations WHERE id = $1")
            .bind(rec)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(rec_room, Some(room), "the recitation stays in its room");
    assert_eq!(
        rec_teacher, None,
        "who graded it is gone (SET NULL), the grade stays"
    );
    let (cert_room, cert_status): (Option<Uuid>, String) =
        sqlx::query_as("SELECT room_id, status FROM certificates WHERE serial = $1")
            .bind(&serial)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!((cert_room, cert_status.as_str()), (Some(room), "issued"));
    let v = f.verify(&serial).await;
    assert_eq!(
        v.status,
        StatusCode::OK,
        "the certificate still verifies: {}",
        v.text
    );
    assert_eq!(
        f.count("SELECT COUNT(*) FROM share_links WHERE id = $1", link)
            .await,
        1
    );
    let link_by: Uuid = sqlx::query_scalar("SELECT created_by FROM share_links WHERE id = $1")
        .bind(link)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(link_by, to, "the room's link moved with it");
    let stroke_by: Uuid =
        sqlx::query_scalar("SELECT created_by FROM session_strokes WHERE id = $1")
            .bind(stroke)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(stroke_by, to, "the board stays, now the new أميرة's");
    let _ = future;

    // Read back through the API, as the new أميرة and as the student.
    // The student's records, scoped by room (her «graded by me» feed,
    // `/api/recitations`, lists only what she grades herself, by design).
    let r = f
        .call(to, Method::GET, &format!("/api/students/{st}/recitations"))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        r.text.contains(&rec.to_string()),
        "the new أميرة sees the student's graded recitation: {}",
        r.text
    );
    let r = f
        .call(to, Method::GET, &format!("/api/students/{st}/progress"))
        .await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "the student's progress: {}",
        r.text
    );
    let r = f.call(st, Method::GET, "/api/recitations").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        r.text.contains(&rec.to_string()),
        "the student still sees it: {}",
        r.text
    );
    let r = f
        .call(
            to,
            Method::GET,
            &format!("/api/sessions/{past}/attendance-sheet"),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        r.text.contains(&st.to_string()),
        "the held حلقة's sheet: {}",
        r.text
    );
    // A أميرة's certificate list is behind the AF-047 switch (off by
    // default): the admin reads the room's certificates.
    let r = f
        .call(
            f.admin,
            Method::GET,
            &format!("/api/certificates?room_id={room}"),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        r.json["items"].as_array().map(Vec::len),
        Some(1),
        "the room's certificate: {}",
        r.text
    );

    let rows = f.audit_details(t).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    let d = &rows[0];
    assert_eq!(d["role"], "teacher");
    assert_eq!(d["rooms_moved_to"], Value::from(to.to_string()));
    assert_eq!(d["rooms_moved"].as_array().unwrap().len(), 2, "{d}");
    assert_eq!(d["share_links_moved"], 1);
    assert_eq!(d["strokes_moved"], 1);
}

// ------------------------------------------------------------------- delete

#[tokio::test]
async fn t_delete_rooms_without_record() {
    let Some(f) = Fx::new().await else { return };
    let t = f.user("teacher").await;
    let st = f.user("student").await;
    let room = f.room(t, "تجربة", true).await;
    f.enrol(room, st, "approved").await;
    f.enrol(room, f.user("student").await, "pending").await;
    let s1 = f.session(room, 24, "scheduled").await;
    f.session(room, -24, "cancelled").await;
    let link = f.share_link(room, t).await;
    f.stroke(s1, t).await;

    let r = f.preview(f.admin, t).await;
    assert_eq!(
        r.json["delete_rooms_blockers"],
        serde_json::json!([]),
        "{}",
        r.text
    );
    assert_eq!(r.json["totals"]["pending"], 1);

    let r = f
        .delete(f.admin, &format!("/api/users/{t}?delete_rooms=true"))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert!(!f.exists(t).await);
    assert!(f.exists(st).await, "students stay");
    assert_eq!(f.teacher_of(room).await, None, "the room is gone");
    assert_eq!(
        f.count("SELECT COUNT(*) FROM sessions WHERE room_id = $1", room)
            .await,
        0
    );
    assert_eq!(
        f.count("SELECT COUNT(*) FROM enrollments WHERE room_id = $1", room)
            .await,
        0
    );
    assert_eq!(
        f.count("SELECT COUNT(*) FROM share_links WHERE id = $1", link)
            .await,
        0
    );
    let rows = f.audit_details(t).await;
    assert_eq!(rows.len(), 1);
    let deleted = rows[0]["rooms_deleted"].as_array().unwrap();
    assert_eq!(deleted.len(), 1, "{rows:?}");
    assert_eq!(deleted[0]["sessions"], 2);
    assert_eq!(deleted[0]["enrollments"], 2);
}

#[tokio::test]
async fn t_delete_rooms_refused_when_history() {
    let Some(f) = Fx::new().await else { return };
    let st = f.user("student").await;
    let to = f.user("teacher").await;

    // One teacher per kind of record.
    let mut cases = Vec::new();
    let t = f.user("teacher").await;
    let room = f.room(t, "شهادة", true).await;
    let serial = f.certificate(st, room, f.admin).await;
    cases.push((t, room, "certificates"));
    let t2 = f.user("teacher").await;
    let room2 = f.room(t2, "تلاوة", true).await;
    f.recitation(room2, st, t2).await;
    cases.push((t2, room2, "recitations"));
    let t3 = f.user("teacher").await;
    let room3 = f.room(t3, "حضور", true).await;
    let s3 = f.session(room3, 24, "scheduled").await;
    f.attendance(s3, st, None).await;
    cases.push((t3, room3, "attendance"));
    let t4 = f.user("teacher").await;
    let room4 = f.room(t4, "عُقدت", true).await;
    f.session(room4, -2, "completed").await;
    cases.push((t4, room4, "held_sessions"));

    for (teacher, room, reason) in &cases {
        let r = f
            .delete(f.admin, &format!("/api/users/{teacher}?delete_rooms=true"))
            .await;
        assert_eq!(
            (r.status, code(&r)),
            (StatusCode::CONFLICT, "rooms_have_history"),
            "{reason}: {}",
            r.text
        );
        let reasons: Vec<&str> = r.json["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(reasons.contains(reason), "{reason}: {}", r.text);
        assert!(f.exists(*teacher).await, "{reason}: rolled back");
        assert_eq!(
            f.teacher_of(*room).await,
            Some(*teacher),
            "{reason}: room untouched"
        );
        let p = f.preview(f.admin, *teacher).await;
        assert!(
            p.json["delete_rooms_blockers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b == reason),
            "{reason}: the preview says so too: {}",
            p.text
        );
    }
    // Moving is the way.
    let r = f
        .delete(f.admin, &format!("/api/users/{t}?move_rooms_to={to}"))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert_eq!(
        f.verify(&serial).await.status,
        StatusCode::OK,
        "still verifiable after the move"
    );
}

#[tokio::test]
async fn t_live_session_refused() {
    let Some(f) = Fx::new().await else { return };
    let t = f.user("teacher").await;
    let to = f.user("teacher").await;
    let room = f.room(t, "جارية", true).await;
    f.session(room, 0, "in_progress").await;
    let r = f
        .delete(f.admin, &format!("/api/users/{t}?move_rooms_to={to}"))
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "teacher_session_live"),
        "{}",
        r.text
    );
    assert!(f.exists(t).await);
    assert_eq!(f.preview(f.admin, t).await.json["rooms"][0]["live"], true);
}

// -------------------------------------------------------------- permissions

#[tokio::test]
async fn t_permissions() {
    let Some(f) = Fx::new().await else { return };
    let staff = f.user("platform_staff").await;
    let to = f.user("teacher").await;

    // Others than the admin and the staff: refused.
    let victim = f.user("teacher").await;
    f.room(victim, "محمية", true).await;
    for role in ["teacher", "supervisor", "student"] {
        let who = f.user(role).await;
        assert_eq!(
            f.preview(who, victim).await.status,
            StatusCode::FORBIDDEN,
            "{role}"
        );
        let r = f
            .delete(who, &format!("/api/users/{victim}?move_rooms_to={to}"))
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{role}: {}", r.text);
    }
    assert!(f.exists(victim).await);
    // An admin account: locked for everyone.
    let other_admin = f.user("admin").await;
    let r = f.preview(f.admin, other_admin).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::FORBIDDEN, "account_locked"),
        "{}",
        r.text
    );

    // Staff: never delete rooms.
    let fresh = f.user("teacher").await;
    let fresh_room = f.room(fresh, "فارغة", true).await;
    let p = f.preview(staff, fresh).await;
    assert_eq!(p.status, StatusCode::OK, "{}", p.text);
    assert_eq!(p.json["may_delete_rooms"], false);
    assert_eq!(p.json["needs_super_admin"], false);
    let r = f
        .delete(staff, &format!("/api/users/{fresh}?delete_rooms=true"))
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::FORBIDDEN, "delete_rooms_forbidden"),
        "{}",
        r.text
    );
    assert_eq!(f.teacher_of(fresh_room).await, Some(fresh));
    // ...but move the rooms of an account with no record of her own.
    let r = f
        .delete(staff, &format!("/api/users/{fresh}?move_rooms_to={to}"))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert_eq!(f.teacher_of(fresh_room).await, Some(to));

    // A أميرة who graded: her record stays the super admin's, rolled back.
    let graded = f.user("teacher").await;
    let graded_room = f.room(graded, "مقيّمة", true).await;
    f.recitation(graded_room, f.user("student").await, graded)
        .await;
    let p = f.preview(staff, graded).await;
    assert_eq!(p.json["needs_super_admin"], true, "{}", p.text);
    let r = f
        .delete(staff, &format!("/api/users/{graded}?move_rooms_to={to}"))
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "user_has_history"),
        "{}",
        r.text
    );
    assert!(f.exists(graded).await);
    assert_eq!(
        f.teacher_of(graded_room).await,
        Some(graded),
        "the move was rolled back"
    );
    assert_eq!(
        f.preview(f.admin, graded).await.json["needs_super_admin"],
        false
    );
    let r = f
        .delete(f.admin, &format!("/api/users/{graded}?move_rooms_to={to}"))
        .await;
    assert_eq!(
        r.status,
        StatusCode::NO_CONTENT,
        "the super admin: {}",
        r.text
    );
}

/// Other roles keep their delete path; a student who drew on a board no
/// longer makes the delete fail.
#[tokio::test]
async fn t_other_roles_still_delete() {
    let Some(f) = Fx::new().await else { return };
    let t = f.user("teacher").await;
    let room = f.room(t, "طالبات", true).await;
    let st = f.user("student").await;
    f.enrol(room, st, "approved").await;
    let s = f.session(room, 24, "scheduled").await;
    f.stroke(s, st).await;
    let r = f.delete(f.admin, &format!("/api/users/{st}")).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert!(!f.exists(st).await);
    let sup = f.user("supervisor").await;
    let r = f.delete(f.admin, &format!("/api/users/{sup}")).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    // A teacher without rooms, options ignored.
    let bare = f.user("teacher").await;
    let r = f
        .delete(f.admin, &format!("/api/users/{bare}?delete_rooms=true"))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    // Herself: refused.
    let r = f.delete(f.admin, &format!("/api/users/{}", f.admin)).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::BAD_REQUEST, "delete_self_account"),
        "{}",
        r.text
    );
}

// ------------------------------------------------------------------- Google

#[tokio::test]
async fn t_google_on_move() {
    let Some(f) = Fx::new().await else { return };
    let t = f.user("teacher").await;
    f.google_connect(t).await;
    let plain = f.user("teacher").await;
    let connected = f.user("teacher").await;
    f.google_connect(connected).await;

    // A calendar-made Meet room and a Google-made Meet link, moved to a
    // أميرة with no Google: the first goes back to the audio room, the link
    // is cleared.
    let cal = f.room(t, "تقويم", true).await;
    sqlx::query("UPDATE rooms SET venue = 'google_meet' WHERE id = $1")
        .bind(cal)
        .execute(&f.pool)
        .await
        .unwrap();
    let made = f.room(t, "ميت", true).await;
    sqlx::query(
        "UPDATE rooms SET venue = 'google_meet', meet_link = 'https://meet.google.com/abc-defg-hij', \
         meet_link_source = 'google' WHERE id = $1",
    )
    .bind(made)
    .execute(&f.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO google_event_links (organizer_id, room_id, unit_key, google_event_id) VALUES ($1, $2, 'x', 'ev1')",
    )
    .bind(t)
    .bind(cal)
    .execute(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        f.preview(f.admin, t).await.json["totals"]["google_events"],
        1
    );
    assert_eq!(f.preview(f.admin, t).await.json["google_connected"], true);

    let r = f
        .delete(f.admin, &format!("/api/users/{t}?move_rooms_to={plain}"))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    let venue: String = sqlx::query_scalar("SELECT venue FROM rooms WHERE id = $1")
        .bind(cal)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(venue, "livekit", "calendar-made Meet needs a connection");
    let (link, source): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT meet_link, meet_link_source FROM rooms WHERE id = $1")
            .bind(made)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(
        (link, source.as_deref()),
        (None, Some("pasted")),
        "the Google-made link went with her"
    );
    assert_eq!(
        f.count(
            "SELECT COUNT(*) FROM google_token_revocations WHERE user_id = $1",
            t
        )
        .await,
        1
    );
    assert_eq!(
        f.count(
            "SELECT COUNT(*) FROM google_event_links WHERE room_id = $1",
            cal
        )
        .await,
        0
    );
    assert_eq!(
        f.count(
            "SELECT COUNT(*) FROM calendar_sync_jobs WHERE organizer_id = $1",
            plain
        )
        .await,
        0,
        "no sync without a connection"
    );

    // To a connected أميرة: the calendar-made Meet stays, a sync is queued.
    let t2 = f.user("teacher").await;
    let cal2 = f.room(t2, "تقويم ٢", true).await;
    sqlx::query("UPDATE rooms SET venue = 'google_meet' WHERE id = $1")
        .bind(cal2)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f
        .delete(
            f.admin,
            &format!("/api/users/{t2}?move_rooms_to={connected}"),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    let venue: String = sqlx::query_scalar("SELECT venue FROM rooms WHERE id = $1")
        .bind(cal2)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(venue, "google_meet");
    let jobs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM calendar_sync_jobs WHERE organizer_id = $1 AND kind = 'room_sync' \
         AND payload->>'room_id' = $2",
    )
    .bind(connected)
    .bind(cal2.to_string())
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(jobs, 1, "the moved room is synced into her calendar");
}

// ---------------------------------------------------------------- the hour

/// A confirmed course series may not move to a أميرة who teaches another
/// confirmed series at the same hour (AF-046 `teacher_time_clash`).
#[tokio::test]
async fn t_move_refused_on_time_clash() {
    let Some(f) = Fx::new().await else { return };
    let course: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on, published_at) \
         VALUES ('مقرر AF-062', '1448', 'Asia/Muscat', NOW() - interval '5 days', NOW() + interval '5 days', \
         CURRENT_DATE + 10, CURRENT_DATE + 60, NOW()) RETURNING id",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let series = |teacher: Uuid, name: &'static str, start: i32| {
        let pool = f.pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO rooms (id, name, teacher_id, max_students, course_id, series_state, series_weekday, \
                 series_start_minute, series_duration_minutes) \
                 VALUES (gen_random_uuid(), $3, $1, 15, $2, 'confirmed', 6, $4::smallint, 60) RETURNING id",
            )
            .bind(teacher)
            .bind(course)
            .bind(name)
            .bind(start)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let t = f.user("teacher").await;
    let mine = series(t, "حلقات المغرب", 1200).await;
    let busy = f.user("teacher").await;
    series(busy, "حلقات العشاء", 1230).await;
    let free = f.user("teacher").await;
    series(free, "حلقات الصبح", 300).await;

    let r = f
        .delete(f.admin, &format!("/api/users/{t}?move_rooms_to={busy}"))
        .await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "teacher_time_clash"),
        "{}",
        r.text
    );
    assert_eq!(r.json["moving_series_name"], "حلقات المغرب", "{}", r.text);
    assert_eq!(r.json["series_name"], "حلقات العشاء", "{}", r.text);
    assert!(f.exists(t).await);
    assert_eq!(f.teacher_of(mine).await, Some(t));

    let r = f
        .delete(f.admin, &format!("/api/users/{t}?move_rooms_to={free}"))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    assert_eq!(f.teacher_of(mine).await, Some(free));
}

/// A confirmed حضوري series keeps its institution and place when it moves
/// to a أميرة of another institution: after the confirm, the series code
/// checks a place against the series' own institution, and registration
/// offers it to that institution's students (only a draft's confirm reads
/// the أميرة's institution again).
#[tokio::test]
async fn t_move_keeps_institution_and_place() {
    let Some(f) = Fx::new().await else { return };
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_string();
    let (a, b) = (format!("af062a{suffix}"), format!("af062b{suffix}"));
    for code in [&a, &b] {
        sqlx::query("INSERT INTO institutions (code, name_ar, kind) VALUES ($1, $1, 'college')")
            .bind(code)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    let place: Uuid = sqlx::query_scalar(
        "INSERT INTO places (institution_code, name_ar) VALUES ($1, 'قاعة ١') RETURNING id",
    )
    .bind(&a)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let course: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on, published_at) \
         VALUES ('مقرر حضوري', '1448', 'Asia/Muscat', NOW() - interval '5 days', NOW() + interval '5 days', \
         CURRENT_DATE + 10, CURRENT_DATE + 60, NOW()) RETURNING id",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let t = f.user("teacher").await;
    let to = f.user("teacher").await;
    for (who, code) in [(t, &a), (to, &b)] {
        sqlx::query("UPDATE users SET university_code = $2 WHERE id = $1")
            .bind(who)
            .bind(code)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    let room: Uuid = sqlx::query_scalar(
        "INSERT INTO rooms (id, name, teacher_id, max_students, course_id, series_state, series_weekday, \
         series_start_minute, series_duration_minutes, delivery_mode, place_id, institution_code) \
         VALUES (gen_random_uuid(), 'حلقات القاعة', $1, 15, $2, 'confirmed', 2, 600, 60, 'in_person', $3, $4) \
         RETURNING id",
    )
    .bind(t)
    .bind(course)
    .bind(place)
    .bind(&a)
    .fetch_one(&f.pool)
    .await
    .unwrap();

    let r = f
        .delete(f.admin, &format!("/api/users/{t}?move_rooms_to={to}"))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    let (teacher, inst, kept_place): (Uuid, Option<String>, Option<Uuid>) =
        sqlx::query_as("SELECT teacher_id, institution_code, place_id FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(teacher, to);
    assert_eq!(
        inst.as_deref(),
        Some(a.as_str()),
        "the series stays its institution's"
    );
    assert_eq!(kept_place, Some(place), "and keeps its place");
}

/// Her drawings on her own rooms' boards move with the rooms, so the preview
/// and the delete agree that platform staff may delete her.
#[tokio::test]
async fn t_preview_agrees_with_delete_on_drawings() {
    let Some(f) = Fx::new().await else { return };
    let staff = f.user("platform_staff").await;
    let to = f.user("teacher").await;
    let t = f.user("teacher").await;
    let room = f.room(t, "لوح", true).await;
    let s = f.session(room, 24, "scheduled").await;
    let stroke = f.stroke(s, t).await;
    let p = f.preview(staff, t).await;
    assert_eq!(p.json["needs_super_admin"], false, "{}", p.text);
    let r = f
        .delete(staff, &format!("/api/users/{t}?move_rooms_to={to}"))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    let by: Uuid = sqlx::query_scalar("SELECT created_by FROM session_strokes WHERE id = $1")
        .bind(stroke)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(by, to);
}
