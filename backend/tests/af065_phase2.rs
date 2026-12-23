// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-065 phase 2: a مشرفة المنصة (`platform_staff`) is the مشرفة of the
//! أميرات assigned to her. One role, no second role stored: the row in
//! `teacher_supervision` decides.
//!
//! - Assignment: by the admin, by a colleague and by herself; on the board
//!   (with her role) and at the invitation of a new أميرة. Never the admin as
//!   the مشرفة, never a مشرفة المنصة as the one supervised.
//! - Her list of أميرات (`?supervisor_id=`) and the facts of her home
//!   (`assigned_teachers`, `teaching_course`).
//! - The notices about an assigned أميرة come to her, once, and to no other
//!   مشرفة المنصة; her staff powers over every halaqah stay. The morning
//!   e-mail about open sheets lists her أميرات and those with no مشرفة, and
//!   never her own حلقات.
//! - Role change: مشرفة الأميرات ↔ مشرفة المنصة keeps the أميرات; to أميرة or
//!   طالبة they are handed over or released first.
//! - Delete: every assignment that goes with the account leaves an audit row.
//! - `teaches` / `supervises` in the users list and on the user page.
//!
//! Needs `TEST_DATABASE_URL`; without it the database part is skipped. A
//! database of its own: the notices job reads every مقرر.

mod common;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

struct Fx {
    pool: PgPool,
    db: String,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    admin: Uuid,
    /// The مشرفة المنصة of the test, and her colleague.
    staff: Uuid,
    staff2: Uuid,
    sup: Uuid,
    teacher: Uuid,
}

async fn server() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok().filter(|u| !u.trim().is_empty())?;
    Some(PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect"))
}

impl Fx {
    async fn new() -> Option<Fx> {
        let server = server().await?;
        let db = format!("af065_{}", Uuid::new_v4().simple());
        sqlx::query(&format!("CREATE DATABASE {db}")).execute(&server).await.expect("create database");
        server.close().await;
        let url = std::env::var("TEST_DATABASE_URL").unwrap();
        let base = url.rsplit_once('/').expect("database in the URL").0;
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .connect(&format!("{base}/{db}"))
            .await
            .expect("connect to the new database");
        maqraa::run_migrations(&pool).await.expect("migrations");
        let cfg = default_config();
        let app = app(state_with_google(pool.clone(), cfg.clone()));
        let mut ids = Vec::new();
        for role in ["admin", "platform_staff", "platform_staff", "supervisor", "teacher"] {
            ids.push(insert_password_user(&pool, role, PW).await.0);
        }
        Some(Fx { pool, db, cfg, app, admin: ids[0], staff: ids[1], staff2: ids[2], sup: ids[3], teacher: ids[4] })
    }

    async fn finish(self) {
        self.pool.close().await;
        let server = server().await.unwrap();
        sqlx::query(&format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.db)).execute(&server).await.unwrap();
        server.close().await;
    }

    async fn user(&self, role: &str) -> Uuid {
        insert_password_user(&self.pool, role, PW).await.0
    }

    async fn req(&self, who: Uuid, method: Method, uri: &str, body: Option<Value>) -> Reply {
        // The role in the token decides nothing (it is read from the database).
        let token = maqraa::auth::jwt::create_token(who, "student", &self.cfg.jwt_secret).unwrap();
        let bearer = format!("Bearer {token}");
        call(&self.app, method, uri, body, &[("authorization", &bearer), ("x-real-ip", "10.65.0.2")]).await
    }

    async fn get(&self, who: Uuid, uri: &str) -> Reply {
        self.req(who, Method::GET, uri, None).await
    }

    async fn assign(&self, who: Uuid, teacher: Uuid, supervisor: Option<Uuid>) -> Reply {
        let uri = format!("/api/admin/supervision/{teacher}");
        self.req(who, Method::PUT, &uri, Some(json!({ "supervisor_id": supervisor }))).await
    }

    async fn assigned(&self, teacher: Uuid, supervisor: Uuid) {
        let r = self.assign(self.admin, teacher, Some(supervisor)).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }

    async fn role(&self, id: Uuid, body: Value) -> Reply {
        self.req(self.admin, Method::PUT, &format!("/api/admin/users/{id}/role"), Some(body)).await
    }

    async fn supervisor_of(&self, teacher: Uuid) -> Option<Uuid> {
        sqlx::query_scalar("SELECT supervisor_id FROM teacher_supervision WHERE teacher_id = $1")
            .bind(teacher)
            .fetch_optional(&self.pool)
            .await
            .unwrap()
    }

    /// `(action, actor, details)` of the audit rows about `target`.
    async fn audit(&self, target: Uuid) -> Vec<(String, Option<Uuid>, Value)> {
        sqlx::query_as("SELECT action, actor_id, details FROM audit_log WHERE target_id = $1 ORDER BY id")
            .bind(target)
            .fetch_all(&self.pool)
            .await
            .unwrap()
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

    /// A published مقرر, `order` in the list of open ones.
    async fn course(&self, order: i32) -> Uuid {
        let now = Utc::now();
        let today = now.date_naive();
        sqlx::query_scalar(
            "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
             teaching_starts_on, teaching_ends_on, published_at, sort_order, attendance_notice_hour) \
             VALUES ('مقرر ' || $5::text, '2026/2027', 'Asia/Muscat', $1, $2, $3, $4, NOW(), $5, 0) RETURNING id",
        )
        .bind(now - Duration::days(20))
        .bind(now - Duration::days(10))
        .bind(today - Duration::days(9))
        .bind(today + Duration::days(80))
        .bind(order)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn series(&self, course: Uuid, teacher: Uuid) -> Uuid {
        let id = self.room(teacher).await;
        sqlx::query(
            "UPDATE rooms SET course_id = $2, delivery_mode = 'online', series_state = 'confirmed', \
             series_weekday = 1, series_start_minute = 600, series_duration_minutes = 60, timezone = 'Asia/Muscat' \
             WHERE id = $1",
        )
        .bind(id)
        .bind(course)
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    /// Who has an in-app entry of `kind`, one id per entry.
    async fn told(&self, kind: &str) -> Vec<Uuid> {
        sqlx::query_scalar("SELECT user_id FROM in_app_notifications WHERE kind = $1")
            .bind(kind)
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }

    /// A series with one student whose حلقة was held two days ago and whose
    /// sheet is still open; `name` is the name of the group.
    async fn open_sheet(&self, course: Uuid, teacher: Uuid, name: &str) -> Uuid {
        let room = self.series(course, teacher).await;
        let student = self.user("student").await;
        sqlx::query("UPDATE rooms SET name = $2 WHERE id = $1").bind(room).bind(name).execute(&self.pool).await.unwrap();
        sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
            .bind(room)
            .bind(student)
            .execute(&self.pool)
            .await
            .unwrap();
        self.held(room, student, 2).await;
        room
    }

    /// One more حلقة of `room`, `days` days ago, with an open sheet.
    async fn held(&self, room: Uuid, student: Uuid, days: i32) {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
             VALUES ($1, NOW() + interval '1 hour', 60, 'scheduled') RETURNING id",
        )
        .bind(room)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended) VALUES ($1, $2, false) ON CONFLICT DO NOTHING")
            .bind(id)
            .bind(student)
            .execute(&self.pool)
            .await
            .unwrap();
        sqlx::query("UPDATE sessions SET scheduled_at = NOW() - make_interval(days => $2), status = 'completed' WHERE id = $1")
            .bind(id)
            .bind(days)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn verify_everyone(&self) {
        sqlx::query("UPDATE users SET email_verified_at = NOW()").execute(&self.pool).await.unwrap();
    }

    /// The job with e-mail on.
    async fn run_with_mail(&self, now: chrono::DateTime<Utc>) {
        let mut cfg = self.cfg.clone();
        cfg.notifications_enabled = true;
        maqraa::notifications::course_jobs::run(&self.pool, &cfg, now).await.unwrap();
    }

    /// `(id, subject, text)` of her notice e-mails, oldest first.
    async fn notice_mails(&self, who: Uuid) -> Vec<(Uuid, String, String)> {
        sqlx::query_as(
            "SELECT id, subject, body_text FROM notifications \
             WHERE template_key = 'attendance_notice' AND recipient_user_id = $1 ORDER BY created_at, id",
        )
        .bind(who)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// The names of the groups in her in-app notices, sorted.
    async fn told_about(&self, who: Uuid) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT payload->>'room_name' FROM in_app_notifications \
             WHERE kind = 'attendance_notice' AND user_id = $1 ORDER BY 1",
        )
        .bind(who)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// The e-mail that the claim of the (only) حلقة of `room` points at.
    async fn notice_claim(&self, room: Uuid) -> Option<Uuid> {
        sqlx::query_scalar(
            "SELECT rc.notification_id FROM reminder_claims rc JOIN sessions s ON rc.claim_key = 'attendance_notice:' || s.id::text \
             WHERE s.room_id = $1",
        )
        .bind(room)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }
}

/// Which of the groups `names` a text speaks of.
fn mentions<'a>(text: &str, names: &[&'a str]) -> Vec<&'a str> {
    names.iter().copied().filter(|n| text.contains(n)).collect()
}

fn code(r: &Reply) -> &str {
    r.json["code"].as_str().unwrap_or("")
}

fn find(list: &Value, id: Uuid) -> Option<&Value> {
    list.as_array().unwrap().iter().find(|x| x["id"] == json!(id.to_string()))
}

fn ids(list: &Value) -> Vec<Uuid> {
    list.as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().parse().unwrap()).collect()
}

/// The admin, a colleague and she herself assign أميرات to her; the board
/// shows her with her role, after the مشرفات الأميرات. The super admin is
/// never the مشرفة, and a مشرفة المنصة is never supervised.
#[tokio::test]
async fn t_assignment_and_board() {
    let Some(f) = Fx::new().await else { return };
    let (t2, t3) = (f.user("teacher").await, f.user("teacher").await);
    for (who, teacher) in [(f.admin, f.teacher), (f.staff2, t2), (f.staff, t3)] {
        let r = f.assign(who, teacher, Some(f.staff)).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["supervisor"]["id"], json!(f.staff.to_string()));
        assert_eq!(f.supervisor_of(teacher).await, Some(f.staff));
        assert_eq!(
            f.audit(teacher).await,
            vec![(
                "supervisor_assigned".to_string(),
                Some(who),
                json!({ "from": null, "to": f.staff.to_string() })
            )]
        );
    }
    let r = f.get(f.staff, "/api/admin/supervision").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let sups = &r.json["supervisors"];
    assert!(find(sups, f.admin).is_none(), "the super admin does not supervise");
    let roles: Vec<&str> = sups.as_array().unwrap().iter().map(|s| s["role"].as_str().unwrap()).collect();
    assert_eq!(roles, vec!["supervisor", "platform_staff", "platform_staff"]);
    let mut hers = ids(&find(sups, f.staff).unwrap()["teachers"]);
    hers.sort();
    let mut want = vec![f.teacher, t2, t3];
    want.sort();
    assert_eq!(hers, want);
    assert!(find(sups, f.staff2).unwrap()["teachers"].as_array().unwrap().is_empty());
    assert!(r.json["unassigned"].as_array().unwrap().is_empty());

    // Moved to a مشرفة الأميرات, and released.
    assert_eq!(f.assign(f.staff, t2, Some(f.sup)).await.status, StatusCode::OK);
    assert_eq!(f.supervisor_of(t2).await, Some(f.sup));
    assert_eq!(f.assign(f.staff, t3, None).await.status, StatusCode::OK);
    assert_eq!(f.supervisor_of(t3).await, None);

    for (teacher, sup, want) in [
        (f.teacher, f.admin, "not_a_supervisor"),
        (f.teacher, t2, "not_a_supervisor"),
        (f.staff2, f.staff, "not_a_teacher"),
        (f.sup, f.staff, "not_a_teacher"),
    ] {
        let r = f.assign(f.admin, teacher, Some(sup)).await;
        assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, want), "{}", r.text);
    }
    // Whoever does not manage users assigns nobody, herself neither.
    let r = f.assign(f.sup, t3, Some(f.sup)).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
    assert_eq!(f.supervisor_of(f.teacher).await, Some(f.staff));
    f.finish().await;
}

/// A new أميرة is invited with a مشرفة المنصة as her مشرفة, by the مشرفة
/// herself; not with the super admin.
#[tokio::test]
async fn t_invitation_names_her() {
    let Some(f) = Fx::new().await else { return };
    let body = |sup: Uuid| json!({ "email": unique_email("af065"), "name": "أميرة", "role": "teacher", "supervisor_id": sup });
    let r = f.req(f.staff, Method::POST, "/api/admin/staff", Some(body(f.staff))).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let teacher: Uuid = r.json["user"]["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(f.supervisor_of(teacher).await, Some(f.staff));
    let actions: Vec<String> = f.audit(teacher).await.into_iter().map(|r| r.0).collect();
    assert_eq!(actions, vec!["staff_invited", "supervisor_assigned"]);
    let r = f.req(f.staff, Method::POST, "/api/admin/staff", Some(body(f.admin))).await;
    assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_supervisor"), "{}", r.text);
    f.finish().await;
}

/// «أميراتي»: `?supervisor_id=<her id>` lists hers only, with their totals;
/// without it the whole platform's, as before. The facts of her home and
/// menu say how many are hers, and in which مقرر she teaches.
#[tokio::test]
async fn t_her_teachers_and_home_facts() {
    let Some(f) = Fx::new().await else { return };
    let other = f.user("teacher").await;
    f.room(f.teacher).await;
    f.room(other).await;
    let r = f.get(f.staff, "/api/me/guidance").await;
    assert_eq!(r.json["scope"]["assigned_teachers"], json!(0), "{}", r.text);
    assert_eq!(r.json["scope"]["teachers"], json!(2));

    f.assigned(f.teacher, f.staff).await;
    f.assigned(other, f.sup).await;
    let r = f.get(f.staff, &format!("/api/supervision/teachers?supervisor_id={}", f.staff)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids(&r.json["teachers"]), vec![f.teacher]);
    assert_eq!((&r.json["totals"]["teachers"], &r.json["totals"]["rooms"]), (&json!(1), &json!(1)));
    let r = f.get(f.staff, "/api/supervision/teachers").await;
    assert_eq!(r.json["totals"]["teachers"], json!(2), "every أميرة, as before");
    // Another مشرفة's أميرة still opens for her: her staff scope is unchanged.
    let r = f.get(f.staff, &format!("/api/supervision/teachers/{other}")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    let first = f.course(1).await;
    let second = f.course(2).await;
    f.series(second, f.staff).await;
    for (who, assigned, teaching) in
        [(f.staff, 1, Some(second)), (f.staff2, 0, None), (f.sup, 1, None), (f.admin, 0, None)]
    {
        let r = f.get(who, "/api/me/guidance").await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["scope"]["assigned_teachers"], json!(assigned), "{}", r.text);
        let got = r.json["teaching_course"]["id"].as_str().map(|s| s.parse::<Uuid>().unwrap());
        assert_eq!(got, teaching, "{}", r.text);
    }
    let r = f.get(f.staff, "/api/me/guidance").await;
    assert_eq!(r.json["course"]["id"], json!(first.to_string()), "her staff focus is unchanged");
    f.finish().await;
}

/// The three notices about an أميرة assigned to a مشرفة المنصة (a group that
/// waits for approval, a change request, an open sheet) reach that مشرفة
/// once, and nobody else; she decides them.
#[tokio::test]
async fn t_notices_reach_her_once() {
    let Some(f) = Fx::new().await else { return };
    f.assigned(f.teacher, f.staff).await;
    let course = f.course(1).await;
    let room = f.series(course, f.teacher).await;

    // A group that waits for approval.
    let mut conn = f.pool.acquire().await.unwrap();
    sqlx::query("UPDATE rooms SET series_approval = 'pending', series_submitted_at = NOW() WHERE id = $1")
        .bind(room)
        .execute(&mut *conn)
        .await
        .unwrap();
    maqraa::courses::approval::notify_supervisors(&mut conn, room, Utc::now()).await.unwrap();
    drop(conn);
    assert_eq!(f.told("series_pending_approval").await, vec![f.staff]);
    let r = f.req(f.staff, Method::POST, &format!("/api/series/{room}/approval"), Some(json!({ "decision": "approve" }))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    // A change request.
    let next: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, NOW() + interval '3 days', 60, 'scheduled') RETURNING id",
    )
    .bind(room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let r = f
        .req(
            f.teacher,
            Method::POST,
            &format!("/api/sessions/{next}/change-requests"),
            Some(json!({ "kind": "cancel", "reason": "سفر" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["decider"], json!("supervisor"), "{}", r.text);
    assert_eq!(f.told("change_request").await, vec![f.staff]);
    let q = r.json["id"].as_str().unwrap().to_string();
    let r = f.req(f.staff, Method::POST, &format!("/api/change-requests/{q}/approve"), Some(json!({}))).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    // An open sheet, the morning after (the job, run twice).
    let student = f.user("student").await;
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
        .bind(room)
        .bind(student)
        .execute(&f.pool)
        .await
        .unwrap();
    let held: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, NOW() + interval '1 hour', 60, 'scheduled') RETURNING id",
    )
    .bind(room)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO session_attendance (session_id, student_id, attended) VALUES ($1, $2, false) ON CONFLICT DO NOTHING")
        .bind(held)
        .bind(student)
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET scheduled_at = NOW() - interval '2 days', status = 'completed' WHERE id = $1")
        .bind(held)
        .execute(&f.pool)
        .await
        .unwrap();
    for _ in 0..2 {
        maqraa::notifications::course_jobs::run(&f.pool, &f.cfg, Utc::now()).await.unwrap();
    }
    assert_eq!(f.told("attendance_notice").await, vec![f.staff]);
    f.finish().await;
}

/// E-mail on: a مشرفة المنصة who supervises is told about her assigned أميرة
/// and, as staff, about one with no مشرفة, in one e-mail that morning. Her
/// own حلقة is reported to the other admins, never to her, and each حلقة
/// points at an e-mail that lists it.
#[tokio::test]
async fn t_one_notice_mail_with_both_her_groups() {
    let Some(f) = Fx::new().await else { return };
    let free = f.user("teacher").await;
    f.assigned(f.teacher, f.staff).await;
    f.verify_everyone().await;
    let course = f.course(1).await;
    let names = ["af065-assigned", "af065-free", "af065-own"];
    let assigned = f.open_sheet(course, f.teacher, names[0]).await;
    let unassigned = f.open_sheet(course, free, names[1]).await;
    let own = f.open_sheet(course, f.staff, names[2]).await;
    let now = Utc::now();
    for _ in 0..2 {
        f.run_with_mail(now).await;
    }
    let mut lists = Vec::new();
    for (who, want) in [
        (f.staff, vec![names[0], names[1]]),
        (f.staff2, vec![names[1], names[2]]),
        (f.admin, vec![names[1], names[2]]),
    ] {
        let mails = f.notice_mails(who).await;
        assert_eq!(mails.len(), 1, "one e-mail a morning: {mails:?}");
        assert!(mails[0].1.contains('٢'), "her own count: {}", mails[0].1);
        assert_eq!(mentions(&mails[0].2, &names), want, "{}", mails[0].2);
        assert_eq!(f.told_about(who).await, want);
        lists.push((mails[0].0, want));
    }
    assert!(f.notice_mails(f.sup).await.is_empty());
    for (room, name) in [(assigned, names[0]), (unassigned, names[1]), (own, names[2])] {
        let mail = f.notice_claim(room).await.expect("linked");
        assert!(lists.iter().any(|(id, l)| *id == mail && l.contains(&name)), "{name} points at an e-mail without it");
    }

    // The next day: new sheets, with yesterday's beneath; hers in no list of hers.
    for room in [assigned, unassigned, own] {
        let student: Uuid = sqlx::query_scalar("SELECT student_id FROM enrollments WHERE room_id = $1")
            .bind(room)
            .fetch_one(&f.pool)
            .await
            .unwrap();
        f.held(room, student, 3).await;
    }
    f.run_with_mail(now + Duration::days(1)).await;
    for (who, want) in [(f.staff, [2, 2, 0]), (f.staff2, [0, 2, 2]), (f.admin, [0, 2, 2])] {
        let mails = f.notice_mails(who).await;
        assert_eq!(mails.len(), 2);
        let body = &mails[1].2;
        assert_eq!(names.map(|n| body.matches(n).count()), want, "{body}");
        let older = &body[body.find("أيام سابقة").expect("older heading")..];
        assert_eq!(names.map(|n| older.matches(n).count()), want.map(|n| n / 2), "{body}");
    }
    f.finish().await;
}

/// The two groups fall due at different hours of one day (two مقررات): the
/// earlier e-mail about her أميرة does not use up the one she gets as staff.
#[tokio::test]
async fn t_her_staff_notice_comes_later_the_same_day() {
    let Some(f) = Fx::new().await else { return };
    let free = f.user("teacher").await;
    f.assigned(f.teacher, f.staff).await;
    f.verify_everyone().await;
    let names = ["af065-assigned", "af065-free"];
    let (early, late) = (f.course(1).await, f.course(2).await);
    f.open_sheet(early, f.teacher, names[0]).await;
    let now = Utc::now();
    f.run_with_mail(now).await;
    // The second مقرر's sheets fall due after that run, the same day.
    f.open_sheet(late, free, names[1]).await;
    f.run_with_mail(now).await;
    f.run_with_mail(now).await;
    let mails = f.notice_mails(f.staff).await;
    let got: Vec<_> = mails.iter().map(|m| mentions(&m.2, &names)).collect();
    assert_eq!(got, vec![vec![names[0]], vec![names[1]]]);
    for who in [f.staff2, f.admin] {
        let mails = f.notice_mails(who).await;
        let got: Vec<_> = mails.iter().map(|m| mentions(&m.2, &names)).collect();
        assert_eq!(got, vec![vec![names[1]]]);
    }
    f.finish().await;
}

/// Her e-mail and the admin's as staff went earlier today; her colleague's did
/// not. The newly reported حلقة points at the colleague's e-mail, not at the
/// one she gets in the same run about her own أميرة.
#[tokio::test]
async fn t_a_notice_points_at_a_mail_that_lists_it() {
    let Some(f) = Fx::new().await else { return };
    let free = f.user("teacher").await;
    f.assigned(f.teacher, f.staff).await;
    f.verify_everyone().await;
    let names = ["af065-assigned", "af065-free"];
    let course = f.course(1).await;
    let assigned = f.open_sheet(course, f.teacher, names[0]).await;
    let unassigned = f.open_sheet(course, free, names[1]).await;
    let now = Utc::now();
    let today = now.with_timezone(&chrono_tz::Asia::Muscat).date_naive();
    for who in [f.admin, f.staff] {
        sqlx::query("INSERT INTO reminder_claims (claim_key, kind, user_id, for_date) VALUES ($1, 'attendance_notice_digest', $2, $3)")
            .bind(format!("attendance_notice_digest:{who}:{today}:admins"))
            .bind(who)
            .bind(today)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    f.run_with_mail(now).await;
    assert!(f.notice_mails(f.admin).await.is_empty());
    for (who, room, name) in [(f.staff, assigned, names[0]), (f.staff2, unassigned, names[1])] {
        let mails = f.notice_mails(who).await;
        assert_eq!(mails.len(), 1);
        assert_eq!(mentions(&mails[0].2, &names), vec![name]);
        assert_eq!(f.notice_claim(room).await, Some(mails[0].0), "{name}");
    }
    f.finish().await;
}

/// Her own open sheet went to the other admins in the morning; a sheet of an
/// أميرة with no مشرفة that falls due later that day waits for tomorrow for
/// all of them, so nobody misses it.
#[tokio::test]
async fn t_her_own_sheet_does_not_split_the_admins() {
    let Some(f) = Fx::new().await else { return };
    let free = f.user("teacher").await;
    f.verify_everyone().await;
    let names = ["af065-own", "af065-free"];
    let course = f.course(1).await;
    f.open_sheet(course, f.staff, names[0]).await;
    let now = Utc::now();
    f.run_with_mail(now).await;
    assert!(f.notice_mails(f.staff).await.is_empty());
    assert!(f.told_about(f.staff).await.is_empty());
    f.open_sheet(course, free, names[1]).await;
    f.run_with_mail(now).await;
    f.run_with_mail(now + Duration::days(1)).await;
    let mails = f.notice_mails(f.staff).await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mentions(&mails[0].2, &names), vec![names[1]], "{}", mails[0].2);
    for who in [f.staff2, f.admin] {
        let mails = f.notice_mails(who).await;
        assert_eq!(mails.len(), 2, "{mails:?}");
        assert_eq!(mentions(&mails[0].2, &names), vec![names[0]]);
        assert_eq!(mentions(&mails[1].2, &names), names.to_vec(), "with yesterday's beneath");
    }
    f.finish().await;
}

/// مشرفة الأميرات → مشرفة المنصة and back: her أميرات stay hers, with no
/// audit row of their own; an option given with the change is still followed.
#[tokio::test]
async fn t_role_change_keeps_her_teachers() {
    let Some(f) = Fx::new().await else { return };
    f.assigned(f.teacher, f.sup).await;
    for role in ["platform_staff", "supervisor", "platform_staff"] {
        let r = f.role(f.sup, json!({ "role": role })).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["supervises"], json!(true));
        assert_eq!(f.supervisor_of(f.teacher).await, Some(f.sup));
    }
    assert_eq!(f.audit(f.teacher).await.len(), 1, "the first assignment only");

    let r = f.role(f.sup, json!({ "role": "supervisor", "reassign_to": f.staff })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(f.supervisor_of(f.teacher).await, Some(f.staff));
    f.finish().await;
}

/// A مشرفة المنصة who has أميرات and is lowered hands them over (to a مشرفة
/// of either role) or releases them.
#[tokio::test]
async fn t_lowering_her_asks_about_her_teachers() {
    let Some(f) = Fx::new().await else { return };
    let t2 = f.user("teacher").await;
    f.assigned(f.teacher, f.staff).await;
    f.assigned(t2, f.staff).await;
    for role in ["teacher", "student"] {
        let r = f.role(f.staff, json!({ "role": role })).await;
        assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "supervisor_has_teachers"), "{}", r.text);
        assert_eq!(r.json["count"], json!(2));
    }
    for bad in [f.staff, f.admin, t2, Uuid::new_v4()] {
        let r = f.role(f.staff, json!({ "role": "teacher", "reassign_to": bad })).await;
        assert_eq!((r.status, code(&r)), (StatusCode::BAD_REQUEST, "invalid_reassign"), "{}", r.text);
    }
    assert_eq!(f.supervisor_of(f.teacher).await, Some(f.staff));

    let r = f.role(f.staff, json!({ "role": "teacher", "reassign_to": f.staff2 })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!((f.supervisor_of(f.teacher).await, f.supervisor_of(t2).await), (Some(f.staff2), Some(f.staff2)));
    assert_eq!(f.audit(t2).await.last().unwrap().0, "supervisor_changed");

    let r = f.role(f.staff2, json!({ "role": "student", "unassign": true })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    for t in [f.teacher, t2] {
        assert_eq!(f.supervisor_of(t).await, None);
        assert_eq!(f.audit(t).await.last().unwrap().0, "supervisor_unassigned");
    }
    f.finish().await;
}

/// Deleting an account that supervises (of either role), or an أميرة who is
/// supervised: each assignment that ends leaves its `supervisor_unassigned`
/// row, and the delete row says how many أميرات were left.
#[tokio::test]
async fn t_delete_audits_every_assignment() {
    let Some(f) = Fx::new().await else { return };
    let t2 = f.user("teacher").await;
    for sup in [f.staff, f.sup] {
        f.assigned(f.teacher, sup).await;
        f.assigned(t2, sup).await;
        let r = f.req(f.admin, Method::DELETE, &format!("/api/users/{sup}"), None).await;
        assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
        for t in [f.teacher, t2] {
            assert_eq!(f.supervisor_of(t).await, None);
            let last = f.audit(t).await.pop().unwrap();
            assert_eq!(
                last,
                (
                    "supervisor_unassigned".to_string(),
                    Some(f.admin),
                    json!({ "from": sup.to_string(), "to": null })
                )
            );
        }
        let deleted = f.audit(sup).await.pop().unwrap();
        assert_eq!(deleted.0, "user_deleted");
        assert_eq!(deleted.2["teachers_unassigned"], json!(2), "{deleted:?}");
    }
    // A colleague cannot delete one who has أميرات, and nothing is written.
    let third = f.user("supervisor").await;
    f.assigned(t2, third).await;
    let rows = f.audit(t2).await.len();
    let r = f.req(f.staff2, Method::DELETE, &format!("/api/users/{third}"), None).await;
    assert_eq!((r.status, code(&r)), (StatusCode::CONFLICT, "user_has_history"), "{}", r.text);
    assert_eq!((f.supervisor_of(t2).await, f.audit(t2).await.len()), (Some(third), rows));

    let r = f.req(f.admin, Method::DELETE, &format!("/api/users/{t2}"), None).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.text);
    let actions: Vec<String> = f.audit(t2).await.into_iter().skip(rows).map(|r| r.0).collect();
    assert_eq!(actions, vec!["supervisor_unassigned", "user_deleted"]);
    let last = f.audit(t2).await.pop().unwrap();
    assert!(last.2.get("teachers_unassigned").is_none(), "{last:?}");
    f.finish().await;
}

/// The badges of the users page follow the work she does: an active group of
/// hers, an أميرة assigned to her.
#[tokio::test]
async fn t_users_page_facts() {
    let Some(f) = Fx::new().await else { return };
    let facts = |id: Uuid| {
        let f = &f;
        async move {
            let list = f.get(f.staff2, "/api/users?limit=100").await;
            assert_eq!(list.status, StatusCode::OK, "{}", list.text);
            let row = find(&list.json["items"], id).unwrap().clone();
            let page = f.get(f.staff2, &format!("/api/users/{id}")).await;
            assert_eq!(page.status, StatusCode::OK, "{}", page.text);
            let of = |v: &Value| (v["teaches"].as_bool().unwrap(), v["supervises"].as_bool().unwrap());
            assert_eq!(of(&row), of(&page.json), "the list and the page agree");
            of(&row)
        }
    };
    assert_eq!(facts(f.staff).await, (false, false));
    let room = f.room(f.staff).await;
    assert_eq!(facts(f.staff).await, (true, false));
    f.assigned(f.teacher, f.staff).await;
    assert_eq!(facts(f.staff).await, (true, true));
    assert_eq!(facts(f.teacher).await, (false, false), "supervised, not supervising");
    sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1").bind(room).execute(&f.pool).await.unwrap();
    assert_eq!(facts(f.staff).await, (false, true), "an archived group is not taught now");
    f.finish().await;
}
