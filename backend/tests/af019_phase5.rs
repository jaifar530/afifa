// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019 phase 5: the supervisor (المشرفة) organises and listens. Study
//! sections 5.1 (`supervisor_manage`), 5.2 (Supervisor column), 6.2, 9.2
//! (the move endpoint, "Live sessions") and 11 (T-SW, T-MOVE-2, observer).
//!
//! Fixture: admin A; supervisors S1, S2; teachers T1 and T2 under S1, T3 under
//! S2, T4 with no supervisor. Halaqat R1 (T1), R1B (T1), R2 (T2), R3 (T3), R4
//! (T4) and RS (S1 teaches it herself). Approved: St1 in R1, St2 in R2, St3 in
//! R3, St4 in R4, St5 in RS, St6 in R1. Pending in R1: StP1, StP2. StX has no
//! enrolment. R1 has an upcoming (U1, U1B) and a completed (C1) session and a
//! schedule (SC1); R3 an upcoming session (U3) and a schedule (SC3); R2 and RS
//! a live session (L2, LS). T1 made the link LINK1 of R1, T3 LINK3 of R3.
//!
//! Must hold: with `supervisor_manage` on (the default) S1 organises T1's and
//! T2's halaqat (2xx); with it off every such action is `403
//! permission_disabled` while viewing and listening stay; the same actions on
//! T3's halaqah answer 404. She never grades, corrects attendance, starts or
//! ends a session there. She listens to her teachers' live sessions as a
//! visible observer, and only while they are hers.
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use base64::Engine;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    A,
    S1,
    S2,
    T1,
    T2,
    St1,
    St2,
}
use Who::*;

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    st: maqraa::api::AppState,
    app: axum::Router,
    /// The stand-in LiveKit room service (records RemoveParticipant calls).
    livekit: wiremock::MockServer,
    a: Uuid,
    s1: Uuid,
    s2: Uuid,
    t1: Uuid,
    t2: Uuid,
    t3: Uuid,
    t4: Uuid,
    st1: Uuid,
    st2: Uuid,
    st3: Uuid,
    st4: Uuid,
    st5: Uuid,
    st6: Uuid,
    stx: Uuid,
    r1: Uuid,
    r1b: Uuid,
    r2: Uuid,
    r3: Uuid,
    r4: Uuid,
    rs: Uuid,
    u1: Uuid,
    u1b: Uuid,
    c1: Uuid,
    u3: Uuid,
    l2: Uuid,
    ls: Uuid,
    sc1: Uuid,
    sc3: Uuid,
    link1: Uuid,
    link3: Uuid,
    /// Enrolments: St1 and St6 approved in R1, StP1 / StP2 pending in R1,
    /// St2 in R2, St3 in R3, St4 in R4, St5 in RS.
    e_st1: Uuid,
    e_st6: Uuid,
    e_p1: Uuid,
    e_p2: Uuid,
    e_st3: Uuid,
    e_st4: Uuid,
    e_st5: Uuid,
    rec11: Uuid,
    ann11: Uuid,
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
        let st = state(pool.clone(), cfg.clone());
        let app = app(st.clone());
        let (a, _) = insert_password_user(&pool, "admin", PW).await;
        let (s1, _) = insert_password_user(&pool, "supervisor", PW).await;
        let (s2, _) = insert_password_user(&pool, "supervisor", PW).await;
        let (t1, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t2, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t3, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t4, _) = insert_password_user(&pool, "teacher", PW).await;
        let mut students = Vec::new();
        for _ in 0..9 {
            students.push(insert_password_user(&pool, "student", PW).await.0);
        }
        let [st1, st2, st3, st4, st5, st6, stp1, stp2, stx] = students[..] else {
            unreachable!()
        };
        supervise(&pool, t1, s1).await;
        supervise(&pool, t2, s1).await;
        supervise(&pool, t3, s2).await;
        let r1 = room(&pool, t1, "P5 R1").await;
        let r1b = room(&pool, t1, "P5 R1B").await;
        let r2 = room(&pool, t2, "P5 R2").await;
        let r3 = room(&pool, t3, "P5 R3").await;
        let r4 = room(&pool, t4, "P5 R4").await;
        let rs = room(&pool, s1, "P5 RS").await;
        let e_st1 = enrol(&pool, r1, st1, "approved").await;
        let e_st6 = enrol(&pool, r1, st6, "approved").await;
        let e_p1 = enrol(&pool, r1, stp1, "pending").await;
        let e_p2 = enrol(&pool, r1, stp2, "pending").await;
        enrol(&pool, r2, st2, "approved").await;
        let e_st3 = enrol(&pool, r3, st3, "approved").await;
        let e_st4 = enrol(&pool, r4, st4, "approved").await;
        let e_st5 = enrol(&pool, rs, st5, "approved").await;
        let u1 = session(&pool, r1, "scheduled", 48).await;
        let u1b = session(&pool, r1, "scheduled", 72).await;
        let c1 = session(&pool, r1, "completed", -48).await;
        let u3 = session(&pool, r3, "scheduled", 48).await;
        let l2 = session(&pool, r2, "in_progress", 0).await;
        let ls = session(&pool, rs, "in_progress", 0).await;
        let sc1 = schedule(&pool, r1).await;
        let sc3 = schedule(&pool, r3).await;
        let link1 = share_link(&pool, r1, t1).await;
        let link3 = share_link(&pool, r3, t3).await;
        let rec11: Uuid = sqlx::query_scalar(
            "INSERT INTO recitations (student_id, room_id, teacher_id, surah, ayah_start, ayah_end, grade) \
             VALUES ($1, $2, $3, 2, 1, 5, 'good') RETURNING id",
        )
        .bind(st1)
        .bind(r1)
        .bind(t1)
        .fetch_one(&pool)
        .await
        .unwrap();
        let ann11: Uuid = sqlx::query_scalar(
            "INSERT INTO error_annotations (recitation_id, surah, ayah, error_severity, error_category) \
             VALUES ($1, 2, 3, 'jali', 'harf') RETURNING id",
        )
        .bind(rec11)
        .fetch_one(&pool)
        .await
        .unwrap();
        Some(Fx {
            pool,
            cfg,
            st,
            app,
            livekit,
            a,
            s1,
            s2,
            t1,
            t2,
            t3,
            t4,
            st1,
            st2,
            st3,
            st4,
            st5,
            st6,
            stx,
            r1,
            r1b,
            r2,
            r3,
            r4,
            rs,
            u1,
            u1b,
            c1,
            u3,
            l2,
            ls,
            sc1,
            sc3,
            link1,
            link3,
            e_st1,
            e_st6,
            e_p1,
            e_p2,
            e_st3,
            e_st4,
            e_st5,
            rec11,
            ann11,
        })
    }

    fn id(&self, who: Who) -> Uuid {
        match who {
            A => self.a,
            S1 => self.s1,
            S2 => self.s2,
            T1 => self.t1,
            T2 => self.t2,
            St1 => self.st1,
            St2 => self.st2,
        }
    }

    fn token(&self, who: Who) -> String {
        let role = match who {
            A => "admin",
            S1 | S2 => "supervisor",
            T1 | T2 => "teacher",
            St1 | St2 => "student",
        };
        maqraa::auth::jwt::create_token(self.id(who), role, &self.cfg.jwt_secret).unwrap()
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, who: Who) -> Reply {
        let bearer = format!("Bearer {}", self.token(who));
        call(
            &self.app,
            method,
            uri,
            body,
            &[("authorization", &bearer), ("x-real-ip", "10.50.50.50")],
        )
        .await
    }

    async fn get(&self, uri: &str, who: Who) -> Reply {
        self.req(Method::GET, uri, None, who).await
    }

    async fn put(&self, uri: &str, body: Value, who: Who) -> Reply {
        self.req(Method::PUT, uri, Some(body), who).await
    }

    async fn post(&self, uri: &str, body: Value, who: Who) -> Reply {
        self.req(Method::POST, uri, Some(body), who).await
    }

    /// Turns a role switch on or off through the admin's API.
    async fn switch(&self, key: &str, on: bool) {
        let r = self
            .put(
                "/api/admin/role-settings",
                json!({ "key": key, "enabled": on }),
                A,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    }

    /// RemoveParticipant calls received by the stand-in LiveKit for this
    /// session and user.
    async fn livekit_removals(&self, session: Uuid, user: Uuid) -> usize {
        let room = format!("session-{session}");
        let identity = user.to_string();
        self.livekit
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| {
                // The exact Twirp path. livekit-api 0.4's RoomClient sent
                // `/%2Ftwirp%2Flivekit.RoomService%2F…`, which LiveKit v1.13.11
                // answers with a plain-text 404; matching only the suffix hid it.
                r.url.path() == "/twirp/livekit.RoomService/RemoveParticipant"
                    && contains(&r.body, room.as_bytes())
                    && contains(&r.body, identity.as_bytes())
            })
            .count()
    }

    /// Waits up to two seconds for a RemoveParticipant call (it is sent in
    /// the background, after the answer).
    async fn removed_from_livekit(&self, session: Uuid, user: Uuid) -> bool {
        for _ in 0..40 {
            if self.livekit_removals(session, user).await > 0 {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Every test in this binary reads or changes the global role switches; they
/// run one at a time and start from the defaults.
fn lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn reset_switches(pool: &PgPool) {
    sqlx::query("DELETE FROM app_settings WHERE starts_with(key, 'role.')")
        .execute(pool)
        .await
        .unwrap();
}

async fn supervise(pool: &PgPool, teacher: Uuid, supervisor: Uuid) {
    sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
        .bind(teacher)
        .bind(supervisor)
        .execute(pool)
        .await
        .unwrap();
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

async fn enrol(pool: &PgPool, room: Uuid, student: Uuid, status: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(room)
    .bind(student)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A session `hours` from now, with one attendance row per approved student.
async fn session(pool: &PgPool, room: Uuid, status: &str, hours: i64) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO sessions (room_id, scheduled_at, duration_minutes, status) \
         VALUES ($1, now() + make_interval(hours => $2::int), 60, $3::session_status) RETURNING id",
    )
    .bind(room)
    .bind(hours as i32)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO session_attendance (session_id, student_id, attended) \
         SELECT $1, e.student_id, false FROM enrollments e WHERE e.room_id = $2 AND e.status = 'approved'",
    )
    .bind(id)
    .bind(room)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn schedule(pool: &PgPool, room: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO schedules (room_id, day_of_week, start_time_minutes) VALUES ($1, 2, 1200) RETURNING id",
    )
    .bind(room)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn share_link(pool: &PgPool, room: Uuid, by: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO share_links (token, target_type, target_id, created_by) VALUES ($1, 'halaqah', $2, $3) \
         RETURNING id",
    )
    .bind(format!("p5{}", Uuid::new_v4().simple()))
    .bind(room)
    .bind(by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn enrollment_status(pool: &PgPool, room: Uuid, student: Uuid) -> Option<String> {
    sqlx::query_scalar("SELECT status FROM enrollments WHERE room_id = $1 AND student_id = $2")
        .bind(room)
        .bind(student)
        .fetch_optional(pool)
        .await
        .unwrap()
}

fn code(r: &Reply) -> String {
    r.json
        .get("code")
        .or_else(|| r.json.get("error"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn names(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = v
        .as_array()
        .unwrap_or(&vec![])
        .iter()
        .filter_map(|x| x.as_str().map(str::to_string))
        .collect();
    out.sort();
    out
}

fn sorted(list: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = list.iter().map(|s| s.to_string()).collect();
    v.sort();
    v
}

/// Collects every mismatch so one run shows the whole table.
#[derive(Default)]
struct Failures(Vec<String>);

impl Failures {
    fn status(&mut self, what: &str, got: &Reply, want: u16) {
        if got.status.as_u16() != want {
            self.0.push(format!(
                "{what}: status {} (want {want}) {}",
                got.status,
                got.text.chars().take(200).collect::<String>()
            ));
        }
    }

    fn eq<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, got: T, want: T) {
        if got != want {
            self.0.push(format!("{what}: got {got:?}, want {want:?}"));
        }
    }

    fn check(self) {
        assert!(
            self.0.is_empty(),
            "{} mismatch(es):\n{}",
            self.0.len(),
            self.0.join("\n")
        );
    }
}

/// One manage action of decision 2, on halaqah `r` of teacher `t`, as a
/// request. The ids depend on the halaqah (R1 in scope, R3 out of scope).
struct Ids {
    r: Uuid,
    t: Uuid,
    pending_a: Uuid,
    pending_b: Uuid,
    approved: Uuid,
    direct_student: Uuid,
    upcoming: Uuid,
    upcoming_b: Uuid,
    schedule: Uuid,
    link: Uuid,
}

#[rustfmt::skip]
fn manage_actions(ids: &Ids) -> Vec<(Method, String, Option<Value>, u16)> {
    let soon = (chrono::Utc::now() + chrono::Duration::days(5)).to_rfc3339();
    let r = ids.r;
    vec![
        (Method::POST, "/api/rooms".into(), Some(json!({ "name": "P5 for her teacher", "teacher_id": ids.t })), 200),
        (Method::PUT, format!("/api/rooms/{r}"), Some(json!({ "name": "P5 renamed" })), 200),
        (Method::PUT, format!("/api/rooms/{r}"), Some(json!({ "is_public": true, "requires_approval": false })), 200),
        (Method::PUT, format!("/api/rooms/{r}/setup-complete"), None, 200),
        (Method::PUT, format!("/api/rooms/{r}/venue"), Some(json!({ "venue": "livekit" })), 200),
        (Method::PUT, format!("/api/rooms/{r}/enrollments/{}/approve", ids.pending_a), None, 200),
        (Method::PUT, format!("/api/rooms/{r}/enrollments/{}/reject", ids.pending_b), None, 204),
        (Method::DELETE, format!("/api/rooms/{r}/enrollments/{}", ids.approved), None, 204),
        (Method::POST, format!("/api/rooms/{r}/enrollments"), Some(json!({ "student_id": ids.direct_student })), 201),
        (Method::POST, format!("/api/rooms/{r}/invites"), Some(json!({ "emails": [unique_email("p5inv")] })), 200),
        (Method::POST, "/api/share-links".into(), Some(json!({ "target_type": "halaqah", "target_id": r })), 201),
        (Method::DELETE, format!("/api/share-links/{}", ids.link), None, 200),
        (Method::POST, "/api/sessions".into(), Some(json!({ "room_id": r, "scheduled_at": soon })), 201),
        (Method::PUT, format!("/api/sessions/{}", ids.upcoming), Some(json!({ "title": "P5 moved" })), 200),
        (Method::PUT, format!("/api/sessions/{}/venue", ids.upcoming), Some(json!({ "venue": null })), 200),
        (Method::PUT, format!("/api/sessions/{}", ids.upcoming), Some(json!({ "status": "cancelled" })), 200),
        (Method::DELETE, format!("/api/sessions/{}", ids.upcoming_b), None, 204),
        (Method::POST, "/api/schedules".into(), Some(json!({ "room_id": r, "day_of_week": 1, "start_time_minutes": 600 })), 201),
        (Method::PUT, format!("/api/schedules/{}", ids.schedule), Some(json!({ "title": "P5" })), 200),
        (Method::DELETE, format!("/api/schedules/{}", ids.schedule), None, 204),
        // Archive, then restore.
        (Method::DELETE, format!("/api/rooms/{r}"), None, 204),
        (Method::PUT, format!("/api/rooms/{r}"), Some(json!({ "is_active": true })), 200),
    ]
}

// ---------------------------------------------------------------------- T-SW

/// T-SW `supervisor_manage`: every manage action of decision 2 on her
/// teacher's halaqah. Off: `403 permission_disabled`, nothing changes. Out of
/// her scope: 404. On (the default): 2xx and the change is made.
#[tokio::test]
#[rustfmt::skip]
async fn t_sw_supervisor_manage() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let mut fail = Failures::default();
    let r1 = Ids {
        r: f.r1, t: f.t1, pending_a: f.e_p1, pending_b: f.e_p2, approved: f.e_st6,
        direct_student: f.st2, upcoming: f.u1, upcoming_b: f.u1b, schedule: f.sc1, link: f.link1,
    };
    // The same actions on T3's halaqah (S2's teacher), with R3's own ids.
    let p3 = enrol(&f.pool, f.r3, insert_password_user(&f.pool, "student", PW).await.0, "pending").await;
    let p3b = enrol(&f.pool, f.r3, insert_password_user(&f.pool, "student", PW).await.0, "pending").await;
    let u3b = session(&f.pool, f.r3, "scheduled", 96).await;
    let r3 = Ids {
        r: f.r3, t: f.t3, pending_a: p3, pending_b: p3b, approved: f.e_st3,
        direct_student: f.st3, upcoming: f.u3, upcoming_b: u3b, schedule: f.sc3, link: f.link3,
    };

    // Off: refused by the switch, nothing changes.
    f.switch("supervisor_manage", false).await;
    for (method, path, body, _) in manage_actions(&r1) {
        let r = f.req(method.clone(), &path, body, S1).await;
        fail.status(&format!("off: {method} {path}"), &r, 403);
        fail.eq(&format!("off: {method} {path} code"), code(&r), "permission_disabled".into());
    }
    // Viewing stays.
    for path in [
        format!("/api/rooms/{}", f.r1),
        format!("/api/rooms/{}/enrollments", f.r1),
        format!("/api/rooms/{}/enrollments/pending", f.r1),
        format!("/api/rooms/{}/sessions", f.r1),
        format!("/api/rooms/{}/schedules", f.r1),
        format!("/api/sessions/{}", f.c1),
        format!("/api/supervision/teachers/{}", f.t1),
    ] {
        fail.status(&format!("off: GET {path}"), &f.get(&path, S1).await, 200);
    }
    let off_room = f.get(&format!("/api/rooms/{}", f.r1), S1).await;
    fail.eq("off: no token", off_room.json["share_token"].is_null(), true);
    let rest = (
        f.get(&format!("/api/rooms/{}", f.r1), S1).await.json["name"].clone(),
        enrollment_status(&f.pool, f.r1, f.stx).await,
    );
    f.switch("supervisor_manage", true).await;
    fail.eq("off: R1 unchanged", rest.0, json!("P5 R1"));
    let pending: String = sqlx::query_scalar("SELECT status FROM enrollments WHERE id = $1").bind(f.e_p1).fetch_one(&f.pool).await.unwrap();
    fail.eq("off: StP1 still pending", pending.as_str(), "pending");

    // Out of her scope: 404 (she cannot learn that it exists), with the
    // switch on.
    for (method, path, body, _) in manage_actions(&r3) {
        let r = f.req(method.clone(), &path, body, S1).await;
        fail.status(&format!("R3: {method} {path}"), &r, 404);
    }
    let r = f.post("/api/rooms", json!({ "name": "P5 for T4", "teacher_id": f.t4 }), S1).await;
    fail.status("POST /api/rooms for T4 (no supervisor)", &r, 404);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM rooms WHERE teacher_id = ANY($1)")
        .bind(vec![f.t3, f.t4]).fetch_one(&f.pool).await.unwrap();
    fail.eq("no halaqah made for T3 or T4", n, 2);

    // On: each action is done.
    for (method, path, body, want) in manage_actions(&r1) {
        let r = f.req(method.clone(), &path, body, S1).await;
        fail.status(&format!("on: {method} {path}"), &r, want);
        if path == "/api/rooms" && r.status == StatusCode::OK {
            fail.eq("on: the new halaqah is T1's", r.json["teacher_id"].as_str().map(str::to_string), Some(f.t1.to_string()));
        }
    }
    let row: (String, bool, bool) = sqlx::query_as("SELECT name, is_public, is_active FROM rooms WHERE id = $1")
        .bind(f.r1).fetch_one(&f.pool).await.unwrap();
    fail.eq("on: R1 renamed, public, active", row, ("P5 renamed".to_string(), true, true));
    fail.eq("on: StP1 approved", sqlx::query_scalar::<_, String>("SELECT status FROM enrollments WHERE id = $1").bind(f.e_p1).fetch_one(&f.pool).await.unwrap(), "approved".into());
    fail.eq("on: St6 removed", enrollment_status(&f.pool, f.r1, f.st6).await, None);
    fail.eq("on: St2 added to R1", enrollment_status(&f.pool, f.r1, f.st2).await, Some("approved".into()));
    let cancelled: String = sqlx::query_scalar("SELECT status::text FROM sessions WHERE id = $1").bind(f.u1).fetch_one(&f.pool).await.unwrap();
    fail.eq("on: U1 cancelled", cancelled.as_str(), "cancelled");
    let revoked: bool = sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM share_links WHERE id = $1").bind(f.link1).fetch_one(&f.pool).await.unwrap();
    fail.eq("on: LINK1 revoked", revoked, true);
    // Her invitations are hers (they count against her own sender cap).
    let mine: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM share_links WHERE target_id = $1 AND created_by = $2")
        .bind(f.r1).bind(f.s1).fetch_one(&f.pool).await.unwrap();
    fail.eq("on: links made by S1 for R1", mine, 2);
    // The token is hers to see again.
    let r = f.get(&format!("/api/rooms/{}", f.r1), S1).await;
    fail.eq("on: share token", r.json["share_token"].is_string(), true);
    // T3's halaqah untouched.
    let name: String = sqlx::query_scalar("SELECT name FROM rooms WHERE id = $1").bind(f.r3).fetch_one(&f.pool).await.unwrap();
    fail.eq("R3 unchanged", name.as_str(), "P5 R3");
    fail.check();
}

/// Creating a halaqah: for one of her teachers under `supervisor_manage`
/// only (not the teacher switches, `is_public` included); for herself under
/// `teacher_create_rooms`, as in phase 4.
#[tokio::test]
async fn t_sw_create_for_her_teacher() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let for_t1 = json!({ "name": "P5 public for T1", "teacher_id": f.t1, "is_public": true });

    f.switch("teacher_create_rooms", false).await;
    f.switch("teacher_public_rooms", false).await;
    let a = f.post("/api/rooms", for_t1.clone(), S1).await;
    let b = f.post("/api/rooms", json!({ "name": "P5 own" }), S1).await;
    let c = f
        .post("/api/rooms", json!({ "name": "P5 T1 own" }), T1)
        .await;
    f.switch("teacher_create_rooms", true).await;
    f.switch("teacher_public_rooms", true).await;
    f.switch("supervisor_manage", false).await;
    let d = f.post("/api/rooms", for_t1.clone(), S1).await;
    let e = f
        .post(
            "/api/rooms",
            json!({ "name": "P5 own 2", "teacher_id": f.s1 }),
            S1,
        )
        .await;
    f.switch("supervisor_manage", true).await;

    assert_eq!(
        a.status,
        StatusCode::OK,
        "for T1, teacher switches off: {}",
        a.text
    );
    assert_eq!(a.json["teacher_id"], json!(f.t1.to_string()));
    assert_eq!(a.json["is_public"], json!(true));
    assert_eq!(
        (b.status, code(&b)),
        (StatusCode::FORBIDDEN, "permission_disabled".into())
    );
    assert_eq!(
        (c.status, code(&c)),
        (StatusCode::FORBIDDEN, "permission_disabled".into())
    );
    assert_eq!(
        (d.status, code(&d)),
        (StatusCode::FORBIDDEN, "permission_disabled".into())
    );
    assert_eq!(
        e.status,
        StatusCode::OK,
        "for herself, manage off: {}",
        e.text
    );
    assert_eq!(e.json["teacher_id"], json!(f.s1.to_string()));
    // A teacher's `teacher_id` is still ignored (as before phase 1).
    let r = f
        .post(
            "/api/rooms",
            json!({ "name": "P5 T1 for T2", "teacher_id": f.t2 }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["teacher_id"], json!(f.t1.to_string()));
    // Changing a halaqah's teacher is not possible: the key is ignored.
    let r = f
        .put(
            &format!("/api/rooms/{}", f.r1),
            json!({ "name": "P5 R1", "teacher_id": f.s1 }),
            S1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["teacher_id"], json!(f.t1.to_string()));
}

/// Still refused for her on her teachers' halaqat with the switch on (403):
/// grading, records, annotations, attendance, starting and ending a session,
/// running one, deleting a halaqah for good.
#[tokio::test]
#[rustfmt::skip]
async fn t_sw_still_refused() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let mut fail = Failures::default();
    let rec = json!({ "student_id": f.st1, "room_id": f.r1, "surah": 1, "ayah_start": 1, "ayah_end": 3 });
    let ann = json!({ "recitation_id": f.rec11, "surah": 2, "ayah": 1, "error_severity": "jali", "error_category": "harf" });
    let cases: Vec<(Method, String, Option<Value>)> = vec![
        (Method::POST, "/api/recitations".into(), Some(rec)),
        (Method::PUT, format!("/api/recitations/{}", f.rec11), Some(json!({ "teacher_notes": "x" }))),
        (Method::DELETE, format!("/api/recitations/{}", f.rec11), None),
        (Method::POST, "/api/error-annotations".into(), Some(ann)),
        (Method::DELETE, format!("/api/error-annotations/{}", f.ann11), None),
        (Method::PUT, format!("/api/sessions/{}/attendance", f.c1), Some(json!({ "attendance": [] }))),
        (Method::PUT, format!("/api/sessions/{}", f.u1), Some(json!({ "status": "in_progress" }))),
        (Method::PUT, format!("/api/sessions/{}", f.l2), Some(json!({ "status": "completed" }))),
        (Method::PUT, format!("/api/sessions/{}/plans/reorder", f.c1), Some(json!({ "plan_ids": [] }))),
        (Method::POST, "/api/sessions/instant".into(), Some(json!({ "room_id": f.r1 }))),
        (Method::DELETE, format!("/api/rooms/{}/permanent", f.r1), None),
    ];
    for (method, path, body) in cases {
        let r = f.req(method.clone(), &path, body, S1).await;
        fail.status(&format!("{method} {path}"), &r, 403);
        fail.eq(&format!("{method} {path} is not a switch"), code(&r) == "permission_disabled", false);
    }
    let st: String = sqlx::query_scalar("SELECT status::text FROM sessions WHERE id = $1").bind(f.u1).fetch_one(&f.pool).await.unwrap();
    fail.eq("U1 not started", st.as_str(), "scheduled");
    let st: String = sqlx::query_scalar("SELECT status::text FROM sessions WHERE id = $1").bind(f.l2).fetch_one(&f.pool).await.unwrap();
    fail.eq("L2 not ended", st.as_str(), "in_progress");
    // Teachers: no change. T1 still cannot add a student directly or move one.
    let r = f.post(&format!("/api/rooms/{}/enrollments", f.r1), json!({ "student_id": f.st2 }), T1).await;
    fail.status("T1 direct enrolment", &r, 403);
    fail.eq("T1 direct enrolment code", code(&r), "teacher_enroll_forbidden".into());
    fail.check();
}

/// The room answers carry the caller's capabilities on that halaqah (decision
/// 2, "per-room answer for the website").
#[tokio::test]
#[rustfmt::skip]
async fn t_sw_room_capabilities() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let manage = ["room_edit", "room_make_public", "room_archive", "enrollments_view", "enrollments_manage",
        "enroll_direct", "enrollment_move", "invite", "sessions_manage", "live_observe"];
    let teacher = ["room_edit", "room_make_public", "room_archive", "enrollments_view", "enrollments_manage",
        "invite", "sessions_manage", "session_instant", "attendance_edit", "session_run", "records_write",
        // AF-007 (AF-027): recording her own sessions.
        "recordings_manage"];
    let mut own: Vec<&str> = teacher.to_vec();
    own.extend(["enroll_direct", "enrollment_move"]);
    let mut all: Vec<&str> = own.clone();
    all.push("live_observe");

    let caps = |r: &Reply| names(&r.json["capabilities"]);
    let list_caps = |r: &Reply, room: Uuid| {
        r.json["items"].as_array().unwrap().iter()
            .find(|x| x["id"] == json!(room.to_string()))
            .map(|x| names(&x["capabilities"]))
    };
    let mut fail = Failures::default();
    fail.eq("S1 on R1", caps(&f.get(&format!("/api/rooms/{}", f.r1), S1).await), sorted(&manage));
    fail.eq("S1 on RS", caps(&f.get(&format!("/api/rooms/{}", f.rs), S1).await), sorted(&own));
    fail.eq("T1 on R1", caps(&f.get(&format!("/api/rooms/{}", f.r1), T1).await), sorted(&teacher));
    fail.eq("A on R1", caps(&f.get(&format!("/api/rooms/{}", f.r1), A).await), sorted(&all));
    fail.eq("St1 on R1", caps(&f.get(&format!("/api/rooms/{}", f.r1), St1).await), Vec::<String>::new());
    let list = f.get("/api/rooms?limit=100", S1).await;
    fail.eq("S1 list R1", list_caps(&list, f.r1), Some(sorted(&manage)));
    fail.eq("S1 list RS", list_caps(&list, f.rs), Some(sorted(&own)));
    let list = f.get("/api/rooms?limit=100", T1).await;
    fail.eq("T1 list R1", list_caps(&list, f.r1), Some(sorted(&teacher)));

    f.switch("supervisor_manage", false).await;
    let off = caps(&f.get(&format!("/api/rooms/{}", f.r1), S1).await);
    let off_own = caps(&f.get(&format!("/api/rooms/{}", f.rs), S1).await);
    let me = f.get("/api/auth/me", S1).await;
    f.switch("supervisor_manage", true).await;
    fail.eq("S1 on R1, off", off, sorted(&["enrollments_view", "live_observe"]));
    fail.eq("S1 on RS, off", off_own, sorted(&teacher));
    let perms = names(&me.json["permissions"]);
    for p in ["supervision_manage", "enroll_direct", "enrollment_move"] {
        fail.eq(&format!("off: no {p}"), perms.contains(&p.to_string()), false);
    }
    fail.eq("off: live_observe stays", perms.contains(&"live_observe".to_string()), true);
    let perms = names(&f.get("/api/auth/me", S1).await.json["permissions"]);
    for p in ["supervision_manage", "enroll_direct", "enrollment_move", "live_observe", "supervision_view"] {
        fail.eq(&format!("on: {p}"), perms.contains(&p.to_string()), true);
    }
    let t_perms = names(&f.get("/api/auth/me", T1).await.json["permissions"]);
    for p in ["supervision_manage", "enroll_direct", "enrollment_move", "live_observe"] {
        fail.eq(&format!("teacher: no {p}"), t_perms.contains(&p.to_string()), false);
    }
    fail.check();
}

/// Adding an existing student directly: only a student already in her scope
/// (approved in one of her halaqat or her teachers'), into a halaqah in her
/// scope; the picker lists exactly those.
#[tokio::test]
async fn t_sw_enroll_direct_in_scope() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let mut fail = Failures::default();
    let ids = |r: &Reply| -> Vec<String> {
        let mut v: Vec<String> = r
            .json
            .as_array()
            .unwrap_or(&vec![])
            .iter()
            .filter_map(|x| x["id"].as_str().map(str::to_string))
            .collect();
        v.sort();
        v
    };
    let mut want = vec![f.st2.to_string(), f.st5.to_string()];
    want.sort();
    let r = f
        .get(&format!("/api/students?exclude_room_id={}", f.r1), S1)
        .await;
    fail.status("picker for R1", &r, 200);
    fail.eq("picker for R1: St2, St5", ids(&r), want);
    let r = f
        .get(&format!("/api/students?exclude_room_id={}", f.r3), S1)
        .await;
    fail.status("picker for R3", &r, 404);
    let path = format!("/api/rooms/{}/enrollments", f.r1);
    for (who, student, status) in [(S1, f.stx, 404), (S1, f.st3, 404), (S1, f.st4, 404)] {
        let r = f.post(&path, json!({ "student_id": student }), who).await;
        fail.status(&format!("{who:?} adds {student}"), &r, status);
    }
    f.switch("supervisor_manage", false).await;
    let off_picker = f
        .get(&format!("/api/students?exclude_room_id={}", f.r1), S1)
        .await;
    let off_add = f.post(&path, json!({ "student_id": f.st5 }), S1).await;
    let off_own = f
        .post(
            &format!("/api/rooms/{}/enrollments", f.rs),
            json!({ "student_id": f.st1 }),
            S1,
        )
        .await;
    f.switch("supervisor_manage", true).await;
    fail.eq(
        "off: picker",
        (off_picker.status.as_u16(), code(&off_picker)),
        (403, "permission_disabled".into()),
    );
    fail.eq(
        "off: add",
        (off_add.status.as_u16(), code(&off_add)),
        (403, "permission_disabled".into()),
    );
    fail.eq(
        "off: add to her own",
        (off_own.status.as_u16(), code(&off_own)),
        (403, "permission_disabled".into()),
    );
    // On: St5 (her own halaqah's student) into T1's halaqah, St1 into her own.
    let r = f.post(&path, json!({ "student_id": f.st5 }), S1).await;
    fail.status("S1 adds St5 to R1", &r, 201);
    let r = f
        .post(
            &format!("/api/rooms/{}/enrollments", f.rs),
            json!({ "student_id": f.st1 }),
            S1,
        )
        .await;
    fail.status("S1 adds St1 to RS", &r, 201);
    // The admin: anyone, anywhere (unchanged).
    let r = f.post(&path, json!({ "student_id": f.stx }), A).await;
    fail.status("A adds StX to R1", &r, 201);
    fail.check();
}

// ------------------------------------------------------------------ T-MOVE-2

async fn move_req(f: &Fx, room: Uuid, enrollment: Uuid, to: Uuid, who: Who) -> Reply {
    f.post(
        &format!("/api/rooms/{room}/enrollments/{enrollment}/move"),
        json!({ "to_room_id": to }),
        who,
    )
    .await
}

/// T-MOVE-2: who may move a student, the refusals, and what a move does.
#[tokio::test]
#[rustfmt::skip]
async fn t_move_2() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let mut fail = Failures::default();
    // Both teachers have Google Calendar: the guest lists of both halaqat are
    // synced through the outbox.
    for t in [f.t1, f.t2] {
        sqlx::query("INSERT INTO google_credentials (user_id, refresh_token_enc, scopes) VALUES ($1, '\\x00'::bytea, 'x')")
            .bind(t).execute(&f.pool).await.unwrap();
    }
    // Rows of this fixture only (other tests build theirs at the same time).
    let rooms = vec![f.r1, f.r1b, f.r2, f.r3, f.r4, f.rs];
    let count = || async {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*)::bigint FROM enrollments WHERE room_id = ANY($1)")
            .bind(rooms.clone()).fetch_one(&f.pool).await.unwrap()
    };
    let before = count().await;

    let cases: Vec<(&str, Who, Uuid, Uuid, Uuid, u16, &str)> = vec![
        ("source out of scope", S1, f.r3, f.e_st3, f.r1, 404, ""),
        ("target out of scope", S1, f.r1, f.e_st1, f.r3, 404, ""),
        ("target with no supervisor", S1, f.r1, f.e_st1, f.r4, 404, ""),
        ("enrolment of another halaqah", S1, f.r1, f.e_st3, f.r2, 404, ""),
        ("unknown target", S1, f.r1, f.e_st1, Uuid::new_v4(), 404, ""),
        ("teacher, own halaqat", T1, f.r1, f.e_st1, f.r1b, 403, ""),
        ("student", St1, f.r1, f.e_st1, f.r2, 403, ""),
        ("same halaqah", S1, f.r1, f.e_st1, f.r1, 400, "same_room"),
        ("pending enrolment", S1, f.r1, f.e_p1, f.r2, 409, "enrollment_not_approved"),
    ];
    for (what, who, room, enr, to, status, want_code) in &cases {
        let r = move_req(&f, *room, *enr, *to, *who).await;
        fail.status(what, &r, *status);
        if !want_code.is_empty() {
            fail.eq(&format!("{what} code"), code(&r), want_code.to_string());
        }
    }
    // Duplicate: St2 is already in R2; add her to R1 first.
    let e_st2_r1 = enrol(&f.pool, f.r1, f.st2, "approved").await;
    let r = move_req(&f, f.r1, e_st2_r1, f.r2, S1).await;
    fail.eq("duplicate", (r.status.as_u16(), code(&r)), (409, "already_enrolled".into()));
    // A pending request in the target counts as already there.
    let stq = insert_password_user(&f.pool, "student", PW).await.0;
    let e_q = enrol(&f.pool, f.r1, stq, "approved").await;
    enrol(&f.pool, f.r2, stq, "pending").await;
    let r = move_req(&f, f.r1, e_q, f.r2, S1).await;
    fail.eq("pending in target", (r.status.as_u16(), code(&r)), (409, "already_enrolled".into()));
    // Full target.
    sqlx::query("UPDATE rooms SET max_students = 1 WHERE id = $1").bind(f.r2).execute(&f.pool).await.unwrap();
    let r = move_req(&f, f.r1, f.e_st1, f.r2, S1).await;
    fail.eq("full", (r.status.as_u16(), code(&r)), (409, "room_full".into()));
    sqlx::query("UPDATE rooms SET max_students = 20 WHERE id = $1").bind(f.r2).execute(&f.pool).await.unwrap();
    // Archived target.
    sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1").bind(f.r1b).execute(&f.pool).await.unwrap();
    let r = move_req(&f, f.r1, f.e_st1, f.r1b, S1).await;
    fail.eq("archived target", (r.status.as_u16(), code(&r)), (409, "room_inactive".into()));
    sqlx::query("UPDATE rooms SET is_active = true WHERE id = $1").bind(f.r1b).execute(&f.pool).await.unwrap();
    // Switch off.
    f.switch("supervisor_manage", false).await;
    let off = move_req(&f, f.r1, f.e_st1, f.r2, S1).await;
    f.switch("supervisor_manage", true).await;
    fail.eq("switch off", (off.status.as_u16(), code(&off)), (403, "permission_disabled".into()));
    // Nothing moved so far.
    fail.eq("St1 still in R1", enrollment_status(&f.pool, f.r1, f.st1).await, Some("approved".into()));
    let audit: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM audit_log WHERE action = 'enrollment_moved' AND target_id = $1")
        .bind(f.st1).fetch_one(&f.pool).await.unwrap();
    fail.eq("no audit row yet", audit, 0);

    // Success: St1 from R1 (T1) to R2 (T2), both S1's.
    let r = move_req(&f, f.r1, f.e_st1, f.r2, S1).await;
    fail.status("S1 moves St1 R1 → R2", &r, 200);
    fail.eq("answer: room", r.json["room_id"].as_str().map(str::to_string), Some(f.r2.to_string()));
    fail.eq("answer: student", r.json["student_id"].as_str().map(str::to_string), Some(f.st1.to_string()));
    fail.eq("St1 left R1", enrollment_status(&f.pool, f.r1, f.st1).await, None);
    fail.eq("St1 approved in R2", enrollment_status(&f.pool, f.r2, f.st1).await, Some("approved".into()));
    let after = count().await;
    // +3 rows added by this test (St2 in R1, StQ in R1 and R2); the move itself
    // replaces one row by one.
    fail.eq("exactly one enrolment moved", after, before + 3);
    fail.eq("St2 untouched", enrollment_status(&f.pool, f.r2, f.st2).await, Some("approved".into()));
    let rows: Vec<(Option<Uuid>, Option<Uuid>, Value)> = sqlx::query_as(
        "SELECT actor_id, target_id, details FROM audit_log WHERE action = 'enrollment_moved' AND target_id = $1",
    ).bind(f.st1).fetch_all(&f.pool).await.unwrap();
    fail.eq("one audit row", rows.len(), 1);
    if let Some((actor, _, details)) = rows.first() {
        fail.eq("audit actor", *actor, Some(f.s1));
        fail.eq("audit details", details.clone(), json!({ "student_id": f.st1, "from_room_id": f.r1, "to_room_id": f.r2 }));
    }
    // Attendance follows: off R1's upcoming sessions.
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM session_attendance sa JOIN sessions s ON s.id = sa.session_id \
         WHERE sa.student_id = $1 AND s.room_id = $2 AND s.status = 'scheduled'",
    ).bind(f.st1).bind(f.r1).fetch_one(&f.pool).await.unwrap();
    fail.eq("no upcoming attendance in R1", n, 0);
    // Calendar guests of both halaqat.
    for (t, room) in [(f.t1, f.r1), (f.t2, f.r2)] {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM calendar_sync_jobs WHERE kind = 'attendees' AND organizer_id = $1 \
             AND payload->>'room_id' = $2",
        ).bind(t).bind(room.to_string()).fetch_one(&f.pool).await.unwrap();
        fail.eq(&format!("guest sync for {room}"), n >= 1, true);
    }
    // From her own halaqah to her teacher's.
    let r = move_req(&f, f.rs, f.e_st5, f.r1b, S1).await;
    fail.status("S1 moves St5 RS → R1B", &r, 200);
    // The admin moves across any halaqat.
    let r = move_req(&f, f.r3, f.e_st3, f.r4, A).await;
    fail.status("A moves St3 R3 → R4", &r, 200);
    fail.eq("St3 in R4", enrollment_status(&f.pool, f.r4, f.st3).await, Some("approved".into()));
    // S2 cannot touch St4 (T4 has no supervisor).
    let r = move_req(&f, f.r4, f.e_st4, f.r3, S2).await;
    fail.status("S2 on R4", &r, 404);
    fail.check();
}

// ---------------------------------------------------------- live: WebSocket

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

/// Sends one masked text frame (clients must mask).
fn send_text(s: &mut TcpStream, text: &str) {
    let payload = text.as_bytes();
    let mask = [0x11u8, 0x22, 0x33, 0x44];
    let mut frame = vec![0x81u8];
    if payload.len() < 126 {
        frame.push(0x80 | payload.len() as u8);
    } else {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    s.write_all(&frame).unwrap();
}

/// Sends a close frame and drops the connection.
fn close(mut s: TcpStream) {
    let mask = [1u8, 2, 3, 4];
    let _ = s.write_all(&[0x88, 0x80, mask[0], mask[1], mask[2], mask[3]]);
    let _ = s.shutdown(std::net::Shutdown::Both);
}

/// Text frames (parsed) until one matches, or None (timeout, close, end).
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

fn participant(state: &Value, user: Uuid) -> Option<Value> {
    state["participants"]
        .as_array()?
        .iter()
        .find(|p| p["user_id"] == json!(user.to_string()))
        .cloned()
}

async fn serve(f: &Fx) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = maqraa::api::router::build_router(f.st.clone());
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    addr
}

async fn join(
    addr: std::net::SocketAddr,
    session: Uuid,
    token: String,
) -> (u16, Option<Value>, TcpStream) {
    tokio::task::spawn_blocking(move || ws_join(addr, session, &token))
        .await
        .unwrap()
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

/// The observer on the WebSocket: a supervisor in scope joins her teacher's
/// live session as `observer` with her account role, is listed for everyone,
/// cannot send a teacher message or raise a hand, takes no seat and gets no
/// attendance row; out of scope 404; her own halaqah as its teacher; with
/// `supervisor_manage` off she still listens. When her teacher is unassigned
/// her socket is closed, she is removed from the LiveKit room, and a new join
/// or token answers 404.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t_live_observer_websocket() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let addr = serve(&f).await;
    // R2 is full with St2: an observer takes no seat.
    sqlx::query("UPDATE rooms SET max_students = 1 WHERE id = $1")
        .bind(f.r2)
        .execute(&f.pool)
        .await
        .unwrap();

    let (code, _, mut teacher) = join(addr, f.l2, f.token(T2)).await;
    assert_eq!(code, 101);
    let (code, _, mut student) = join(addr, f.l2, f.token(St2)).await;
    assert_eq!(code, 101);
    f.switch("supervisor_manage", false).await;
    let (code, state, mut sup) = join(addr, f.l2, f.token(S1)).await;
    f.switch("supervisor_manage", true).await;
    assert_eq!(code, 101, "a supervisor listens with the switch off too");
    let state = state.unwrap();
    let me = participant(&state, f.s1).expect("listed in the room state");
    assert_eq!(me["role"], json!("observer"), "{me}");
    assert_eq!(me["account_role"], json!("supervisor"), "{me}");
    let teacher_row = participant(&state, f.t2).unwrap();
    assert_eq!(teacher_row["account_role"], json!("teacher"));
    // Everyone sees her arrive, with her account role.
    let s1 = f.s1.to_string();
    let seen = blocking(move || {
        wait_for(&mut student, |v| {
            v["type"] == json!("user-joined") && v["user"]["user_id"] == json!(s1)
        })
        .map(|v| (v, student))
    })
    .await
    .expect("the student is told");
    let (joined, mut student) = seen;
    assert_eq!(joined["user"]["role"], json!("observer"));
    assert_eq!(joined["user"]["account_role"], json!("supervisor"));
    // The admin is an observer too, with her own account role.
    let (code, state, admin_sock) = join(addr, f.l2, f.token(A)).await;
    assert_eq!(code, 101);
    let a = participant(state.as_ref().unwrap(), f.a).unwrap();
    assert_eq!(
        (a["role"].clone(), a["account_role"].clone()),
        (json!("observer"), json!("admin"))
    );
    // Her messages: every teacher message and the hand are refused.
    let st2 = f.st2;
    let (errors, mut sup) = blocking(move || {
        let mut errors = Vec::new();
        for msg in [
            json!({ "type": "set-reciter", "user_id": st2 }),
            json!({ "type": "current-page", "page": 3 }),
            json!({ "type": "set-content-mode", "mode": "board" }),
            json!({ "type": "raise-hand" }),
            json!({ "type": "strokes-clear", "page": 1 }),
        ] {
            send_text(&mut sup, &msg.to_string());
            errors.push(
                wait_for(&mut sup, |v| v["type"] == json!("error")).map(|v| v["message"].clone()),
            );
        }
        (errors, sup)
    })
    .await;
    for e in &errors {
        assert!(e.is_some(), "every message is refused: {errors:?}");
    }
    // Nothing reached the class: no reciter, no hand, no page.
    let changed = blocking(move || {
        student
            .set_read_timeout(Some(Duration::from_millis(400)))
            .unwrap();
        let got = wait_for(&mut student, |v| {
            matches!(
                v["type"].as_str(),
                Some("reciter-changed" | "hand-changed" | "current-page" | "content-mode-changed")
            )
        });
        (got, student)
    })
    .await;
    assert!(changed.0.is_none(), "{:?}", changed.0);
    let _student = changed.1;
    // No attendance row for her or the admin.
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM session_attendance WHERE session_id = $1 AND student_id = ANY($2)",
    )
    .bind(f.l2)
    .bind(vec![f.s1, f.a])
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(n, 0);

    // Out of scope: 404. Her own halaqah: the teacher.
    assert_eq!(join(addr, f.l2, f.token(S2)).await.0, 404);
    let (code, state, _own) = join(addr, f.ls, f.token(S1)).await;
    assert_eq!(code, 101);
    assert_eq!(
        participant(state.as_ref().unwrap(), f.s1).unwrap()["role"],
        json!("teacher")
    );
    // Teachers keep their 403 on another teacher's session.
    assert_eq!(join(addr, f.l2, f.token(T1)).await.0, 403);

    // A LiveKit token while she is in the session.
    let r = f
        .post("/api/livekit/token", json!({ "session_id": f.l2 }), S1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    // T2 is unassigned: S1 loses her at once.
    let r = f
        .put(
            &format!("/api/admin/supervision/{}", f.t2),
            json!({ "supervisor_id": null }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let closed = blocking(move || closed_by_server(&mut sup)).await;
    assert!(closed, "the server closes her socket");
    assert!(
        f.removed_from_livekit(f.l2, f.s1).await,
        "she is removed from the LiveKit room"
    );
    assert_eq!(join(addr, f.l2, f.token(S1)).await.0, 404);
    let r = f
        .post("/api/livekit/token", json!({ "session_id": f.l2 }), S1)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    // The others stay.
    assert_eq!(f.livekit_removals(f.l2, f.a).await, 0, "the admin stays");
    assert_eq!(
        f.livekit_removals(f.l2, f.st2).await,
        0,
        "the student stays"
    );
    let t = blocking(move || {
        teacher
            .set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        let mut buf = [0u8; 1];
        // Still open: a read times out instead of ending.
        matches!(teacher.read(&mut buf), Err(_) | Ok(1..))
    })
    .await;
    assert!(t, "the teacher's socket stays open");
    drop(admin_sock);
}

/// Moving her teacher to another supervisor drops her too; the role change of
/// her teacher (teacher → supervisor removes the supervision) as well.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t_live_observer_dropped_on_reassign_and_role_change() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let addr = serve(&f).await;
    let (code, _, mut sup) = join(addr, f.l2, f.token(S1)).await;
    assert_eq!(code, 101);
    let r = f
        .put(
            &format!("/api/admin/supervision/{}", f.t2),
            json!({ "supervisor_id": f.s2 }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        blocking(move || closed_by_server(&mut sup)).await,
        "S1 is dropped"
    );
    assert!(f.removed_from_livekit(f.l2, f.s1).await);
    // S2 now listens.
    let (code, state, mut sup2) = join(addr, f.l2, f.token(S2)).await;
    assert_eq!(code, 101);
    assert_eq!(
        participant(state.as_ref().unwrap(), f.s2).unwrap()["role"],
        json!("observer")
    );
    // T2 becomes a supervisor herself: her own supervision row goes, so S2
    // loses her.
    let r = f
        .put(
            &format!("/api/admin/users/{}/role", f.t2),
            json!({ "role": "supervisor" }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        blocking(move || closed_by_server(&mut sup2)).await,
        "S2 is dropped"
    );
    assert!(f.removed_from_livekit(f.l2, f.s2).await);
    assert_eq!(join(addr, f.l2, f.token(S2)).await.0, 404);
}

// ------------------------------------------------------ live: no hidden ears

fn jwt_claims(token: &str) -> Value {
    let payload = token.split('.').nth(1).unwrap();
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

/// Hidden listening (decision 4): a LiveKit token is only given to an
/// observer (supervisor or admin) who is in the session's participant list on
/// the WebSocket, it is short-lived and listen-only, and leaving the
/// WebSocket removes her from the LiveKit room.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t_live_no_hidden_listening() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let addr = serve(&f).await;
    let body = json!({ "session_id": f.l2 });
    for who in [S1, A] {
        let r = f.post("/api/livekit/token", body.clone(), who).await;
        assert_eq!(
            r.status,
            StatusCode::CONFLICT,
            "{who:?} without a WebSocket: {}",
            r.text
        );
        assert_eq!(code(&r), "join_session_first", "{who:?}");

        let (c, _, sock) = join(addr, f.l2, f.token(who)).await;
        assert_eq!(c, 101, "{who:?}");
        let r = f.post("/api/livekit/token", body.clone(), who).await;
        assert_eq!(
            r.status,
            StatusCode::OK,
            "{who:?} in the session: {}",
            r.text
        );
        let claims = jwt_claims(r.json["token"].as_str().unwrap());
        let video = &claims["video"];
        assert_eq!(video["canSubscribe"], json!(true), "{who:?} {claims}");
        assert_eq!(video["canPublish"], json!(false), "{who:?} {claims}");
        assert_eq!(video["canPublishData"], json!(false), "{who:?} {claims}");
        assert!(
            video["canPublishSources"]
                .as_array()
                .is_none_or(|a| a.is_empty()),
            "{who:?} {claims}"
        );
        let ttl = claims["exp"].as_i64().unwrap() - claims["nbf"].as_i64().unwrap();
        assert!(
            ttl <= 120,
            "{who:?}: an observer's token is short-lived ({ttl} s)"
        );

        // She leaves the WebSocket: out of the LiveKit room, no new token.
        blocking(move || close(sock)).await;
        assert!(
            f.removed_from_livekit(f.l2, f.id(who)).await,
            "{who:?} removed from LiveKit"
        );
        let mut refused = false;
        for _ in 0..40 {
            let r = f.post("/api/livekit/token", body.clone(), who).await;
            if r.status == StatusCode::CONFLICT {
                refused = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(refused, "{who:?}: no token after leaving");
    }
    // The class itself is unchanged: the teacher and an approved student get
    // their token as before (see the report).
    for who in [T2, St2] {
        let r = f.post("/api/livekit/token", body.clone(), who).await;
        assert_eq!(r.status, StatusCode::OK, "{who:?}: {}", r.text);
    }
    // A teacher's token is not short-lived.
    let r = f.post("/api/livekit/token", body.clone(), T2).await;
    let claims = jwt_claims(r.json["token"].as_str().unwrap());
    assert!(claims["exp"].as_i64().unwrap() - claims["nbf"].as_i64().unwrap() > 3600);
}

/// A second tab replaces the first; when the first closes, the second stays
/// in the participant list (and in the LiveKit room).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn t_live_second_tab_stays_listed() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let addr = serve(&f).await;
    let (c, _, first) = join(addr, f.l2, f.token(S1)).await;
    assert_eq!(c, 101);
    let (c, _, mut second) = join(addr, f.l2, f.token(S1)).await;
    assert_eq!(c, 101);
    blocking(move || close(first)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (c, state, _t) = join(addr, f.l2, f.token(St2)).await;
    assert_eq!(c, 101);
    assert!(
        participant(state.as_ref().unwrap(), f.s1).is_some(),
        "the second tab is still listed: {state:?}"
    );
    assert_eq!(f.livekit_removals(f.l2, f.s1).await, 0);
    let r = f
        .post("/api/livekit/token", json!({ "session_id": f.l2 }), S1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // The second tab still works: a ping is answered.
    let pong = blocking(move || {
        send_text(&mut second, &json!({ "type": "ping" }).to_string());
        wait_for(&mut second, |v| v["type"] == json!("pong")).is_some()
    })
    .await;
    assert!(pong);
}

/// Accepting her teacher's halaqah link during a live session takes a
/// supervisor to the live page, like the admin.
#[tokio::test]
async fn t_live_share_link_routes_observer() {
    let Some(f) = Fx::new().await else { return };
    let _g = lock().lock().await;
    reset_switches(&f.pool).await;
    let token: String = format!("p5acc{}", Uuid::new_v4().simple());
    sqlx::query("INSERT INTO share_links (token, target_type, target_id, created_by) VALUES ($1, 'halaqah', $2, $3)")
        .bind(&token)
        .bind(f.r2)
        .bind(f.t2)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f
        .post(&format!("/api/share-links/{token}/accept"), json!({}), S1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        r.json["route"],
        json!(format!("/sessions/{}/live", f.l2)),
        "{}",
        r.json
    );
    let r = f
        .post(&format!("/api/share-links/{token}/accept"), json!({}), S2)
        .await;
    assert_ne!(
        r.json["route"],
        json!(format!("/sessions/{}/live", f.l2)),
        "{}",
        r.json
    );
}
