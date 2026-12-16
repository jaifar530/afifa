// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019 phase 4: the supervisor (المشرفة) sees. Study sections 6.1-6.4, 9.1,
//! 9.2 and 11 (T-SCOPE, T-MOVE, T-STALE, T-ESC-3/4).
//!
//! Fixture: admin A; supervisors S1, S2; teachers T1 and T2 under S1, T3 under
//! S2, T4 with no supervisor. Each teacher has one private halaqah (R1..R4)
//! with one approved student (St1..St4); St1 is also approved in T3's R3 (the
//! shared student). S1 also teaches a halaqah of her own (RS) with St5. StP
//! waits (pending) in R1, StQ in RS. Each halaqah has a completed session, an
//! upcoming one and a weekly schedule; R2 and RS also have a live session.
//! Records: St1 in R1 (graded by T1), St1 in R3 (T3), St1 with no halaqah
//! (T1), St2 in R2 (T2), St3 in R3 (T3), St4 in R4 (T4), St5 in RS (S1), each
//! with one annotation.
//!
//! Must hold (study 11): S1 sees T1, T2, their halaqat, students, sessions,
//! attendance and records, and her own halaqah; she gets 404 / empty lists for
//! T3, T4 and S2's things; S2 sees St1 only through R3; teachers and students
//! answer as in phase 1. In this phase she only *sees*: every manage action on
//! her teachers' halaqat is refused (403, the object is visible), and on her
//! own halaqah she acts as a teacher.
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    A,
    S1,
    S2,
    T1,
    T2,
    T3,
    T4,
    St1,
    St2,
    St3,
    St4,
    St5,
}
use Who::*;

const EVERYONE: [Who; 12] = [A, S1, S2, T1, T2, T3, T4, St1, St2, St3, St4, St5];

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    /// One state for the in-process calls and the served router (T-STALE:
    /// the role change must reach the same live-session sockets).
    st: maqraa::api::AppState,
    app: axum::Router,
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
    stp: Uuid,
    stq: Uuid,
    r1: Uuid,
    r2: Uuid,
    r3: Uuid,
    r4: Uuid,
    rs: Uuid,
    /// Completed sessions.
    c1: Uuid,
    c2: Uuid,
    c3: Uuid,
    c4: Uuid,
    cs: Uuid,
    /// Upcoming sessions.
    u1: Uuid,
    u2: Uuid,
    u3: Uuid,
    u4: Uuid,
    us: Uuid,
    /// Live sessions (R2, RS).
    l2: Uuid,
    ls: Uuid,
    sc1: Uuid,
    sc3: Uuid,
    rec11: Uuid,
    rec13: Uuid,
    rec1n: Uuid,
    rec22: Uuid,
    rec33: Uuid,
    rec44: Uuid,
    rec55: Uuid,
    ann11: Uuid,
    ann13: Uuid,
    ann1n: Uuid,
    ann22: Uuid,
    ann33: Uuid,
    ann44: Uuid,
    ann55: Uuid,
    /// StP pending in R1, StQ pending in RS.
    enr_p: Uuid,
    enr_q: Uuid,
    stroke1: Uuid,
    stroke3: Uuid,
    link1: Uuid,
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        Some(Fx::on(pool, default_config()).await)
    }

    async fn on(pool: PgPool, cfg: maqraa::config::AppConfig) -> Fx {
        let st = state(pool.clone(), cfg.clone());
        let app = app(st.clone());
        let (a, _) = insert_password_user(&pool, "admin", PW).await;
        let (s1, _) = insert_password_user(&pool, "supervisor", PW).await;
        let (s2, _) = insert_password_user(&pool, "supervisor", PW).await;
        let (t1, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t2, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t3, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t4, _) = insert_password_user(&pool, "teacher", PW).await;
        let (st1, _) = insert_password_user(&pool, "student", PW).await;
        let (st2, _) = insert_password_user(&pool, "student", PW).await;
        let (st3, _) = insert_password_user(&pool, "student", PW).await;
        let (st4, _) = insert_password_user(&pool, "student", PW).await;
        let (st5, _) = insert_password_user(&pool, "student", PW).await;
        let (stp, _) = insert_password_user(&pool, "student", PW).await;
        let (stq, _) = insert_password_user(&pool, "student", PW).await;
        supervise(&pool, t1, s1).await;
        supervise(&pool, t2, s1).await;
        supervise(&pool, t3, s2).await;
        let r1 = room(&pool, t1, "P4 R1").await;
        let r2 = room(&pool, t2, "P4 R2").await;
        let r3 = room(&pool, t3, "P4 R3").await;
        let r4 = room(&pool, t4, "P4 R4").await;
        let rs = room(&pool, s1, "P4 RS").await;
        enrol(&pool, r1, st1, "approved").await;
        enrol(&pool, r2, st2, "approved").await;
        enrol(&pool, r3, st3, "approved").await;
        enrol(&pool, r3, st1, "approved").await;
        enrol(&pool, r4, st4, "approved").await;
        enrol(&pool, rs, st5, "approved").await;
        let enr_p = enrol(&pool, r1, stp, "pending").await;
        let enr_q = enrol(&pool, rs, stq, "pending").await;
        let c1 = session(&pool, r1, "completed", -48).await;
        let c2 = session(&pool, r2, "completed", -48).await;
        let c3 = session(&pool, r3, "completed", -48).await;
        let c4 = session(&pool, r4, "completed", -48).await;
        let cs = session(&pool, rs, "completed", -48).await;
        let u1 = session(&pool, r1, "scheduled", 48).await;
        let u2 = session(&pool, r2, "scheduled", 48).await;
        let u3 = session(&pool, r3, "scheduled", 48).await;
        let u4 = session(&pool, r4, "scheduled", 48).await;
        let us = session(&pool, rs, "scheduled", 48).await;
        let l2 = session(&pool, r2, "in_progress", 0).await;
        let ls = session(&pool, rs, "in_progress", 0).await;
        let sc1 = schedule(&pool, r1).await;
        schedule(&pool, r2).await;
        let sc3 = schedule(&pool, r3).await;
        schedule(&pool, r4).await;
        schedule(&pool, rs).await;
        let rec11 = recitation(&pool, st1, Some(r1), t1).await;
        let rec13 = recitation(&pool, st1, Some(r3), t3).await;
        let rec1n = recitation(&pool, st1, None, t1).await;
        let rec22 = recitation(&pool, st2, Some(r2), t2).await;
        let rec33 = recitation(&pool, st3, Some(r3), t3).await;
        let rec44 = recitation(&pool, st4, Some(r4), t4).await;
        let rec55 = recitation(&pool, st5, Some(rs), s1).await;
        let ann11 = annotation(&pool, rec11).await;
        let ann13 = annotation(&pool, rec13).await;
        let ann1n = annotation(&pool, rec1n).await;
        let ann22 = annotation(&pool, rec22).await;
        let ann33 = annotation(&pool, rec33).await;
        let ann44 = annotation(&pool, rec44).await;
        let ann55 = annotation(&pool, rec55).await;
        let stroke1 = stroke(&pool, c1, t1).await;
        let stroke3 = stroke(&pool, c3, t3).await;
        let link1 = share_link(&pool, r1, t1).await;
        Fx {
            pool,
            cfg,
            st,
            app,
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
            stp,
            stq,
            r1,
            r2,
            r3,
            r4,
            rs,
            c1,
            c2,
            c3,
            c4,
            cs,
            u1,
            u2,
            u3,
            u4,
            us,
            l2,
            ls,
            sc1,
            sc3,
            rec11,
            rec13,
            rec1n,
            rec22,
            rec33,
            rec44,
            rec55,
            ann11,
            ann13,
            ann1n,
            ann22,
            ann33,
            ann44,
            ann55,
            enr_p,
            enr_q,
            stroke1,
            stroke3,
            link1,
        }
    }

    fn id(&self, who: Who) -> Uuid {
        match who {
            A => self.a,
            S1 => self.s1,
            S2 => self.s2,
            T1 => self.t1,
            T2 => self.t2,
            T3 => self.t3,
            T4 => self.t4,
            St1 => self.st1,
            St2 => self.st2,
            St3 => self.st3,
            St4 => self.st4,
            St5 => self.st5,
        }
    }

    /// The token carries the role the account had when it was made; the
    /// server reads the role from the database anyway.
    fn token(&self, who: Who) -> String {
        let role = match who {
            A => "admin",
            S1 | S2 => "supervisor",
            T1 | T2 | T3 | T4 => "teacher",
            St1 | St2 | St3 | St4 | St5 => "student",
        };
        token_for(&self.cfg, self.id(who), role)
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, who: Who) -> Reply {
        self.req_token(method, uri, body, &self.token(who)).await
    }

    async fn req_token(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        token: &str,
    ) -> Reply {
        let bearer = format!("Bearer {token}");
        call(
            &self.app,
            method,
            uri,
            body,
            &[("authorization", &bearer), ("x-real-ip", "10.40.40.40")],
        )
        .await
    }

    async fn get(&self, uri: &str, who: Who) -> Reply {
        self.req(Method::GET, uri, None, who).await
    }

    async fn put(&self, uri: &str, body: Value, who: Who) -> Reply {
        self.req(Method::PUT, uri, Some(body), who).await
    }
}

fn token_for(cfg: &maqraa::config::AppConfig, id: Uuid, role: &str) -> String {
    maqraa::auth::jwt::create_token(id, role, &cfg.jwt_secret).unwrap()
}

async fn supervise(pool: &PgPool, teacher: Uuid, supervisor: Uuid) {
    sqlx::query("INSERT INTO teacher_supervision (teacher_id, supervisor_id) VALUES ($1, $2)")
        .bind(teacher)
        .bind(supervisor)
        .execute(pool)
        .await
        .unwrap();
}

async fn supervisor_of(pool: &PgPool, teacher: Uuid) -> Option<Uuid> {
    sqlx::query_scalar("SELECT supervisor_id FROM teacher_supervision WHERE teacher_id = $1")
        .bind(teacher)
        .fetch_optional(pool)
        .await
        .unwrap()
}

async fn role_of(pool: &PgPool, id: Uuid) -> String {
    sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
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
        "INSERT INTO session_attendance (session_id, student_id, attended, attendance_note) \
         SELECT $1, e.student_id, true, 'note' FROM enrollments e WHERE e.room_id = $2 AND e.status = 'approved'",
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

async fn recitation(pool: &PgPool, student: Uuid, room: Option<Uuid>, grader: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO recitations (student_id, room_id, teacher_id, surah, ayah_start, ayah_end, grade) \
         VALUES ($1, $2, $3, 2, 1, 5, 'good') RETURNING id",
    )
    .bind(student)
    .bind(room)
    .bind(grader)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn annotation(pool: &PgPool, recitation: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO error_annotations (recitation_id, surah, ayah, error_severity, error_category) \
         VALUES ($1, 2, 3, 'jali', 'harf') RETURNING id",
    )
    .bind(recitation)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn stroke(pool: &PgPool, session: Uuid, by: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO session_strokes (session_id, page, points, color, width, created_by) \
         VALUES ($1, 1, '[[0.1,0.1],[0.2,0.2]]'::jsonb, '#EF5350', 0.01, $2) RETURNING id",
    )
    .bind(session)
    .bind(by)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn share_link(pool: &PgPool, room: Uuid, by: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO share_links (token, target_type, target_id, created_by) VALUES ($1, 'halaqah', $2, $3) \
         RETURNING id",
    )
    .bind(format!("p4{}", Uuid::new_v4().simple()))
    .bind(room)
    .bind(by)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn s(ids: &[Uuid]) -> Vec<String> {
    let mut v: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    v.sort();
    v
}

/// Ids under `key` in a JSON array, or in `items` / `teachers` of an object.
fn ids_of(v: &Value, key: &str) -> Vec<String> {
    let arr = v.get("items").or_else(|| v.get("teachers")).unwrap_or(v);
    let mut out: Vec<String> = arr
        .as_array()
        .unwrap_or(&vec![])
        .iter()
        .filter_map(|x| x.get(key).and_then(Value::as_str).map(str::to_string))
        .collect();
    out.sort();
    out
}

fn keep(got: Vec<String>, universe: &[Uuid]) -> Vec<String> {
    let u = s(universe);
    got.into_iter().filter(|x| u.contains(x)).collect()
}

fn code(r: &Reply) -> String {
    r.json
        .get("code")
        .or_else(|| r.json.get("error"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// Collects every mismatch so one run shows the whole table.
#[derive(Default)]
struct Failures(Vec<String>);

impl Failures {
    fn status(&mut self, who: Who, what: &str, got: &Reply, want: u16) {
        if got.status.as_u16() != want {
            self.0.push(format!(
                "{who:?} {what}: status {} (want {want}) {}",
                got.status,
                got.text.chars().take(200).collect::<String>()
            ));
        }
    }

    fn eq<T: PartialEq + std::fmt::Debug>(&mut self, who: Who, what: &str, got: T, want: T) {
        if got != want {
            self.0
                .push(format!("{who:?} {what}: got {got:?}, want {want:?}"));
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

const OK: u16 = 200;
const NF: u16 = 404;
const NO: u16 = 403;

// ------------------------------------------------------------------ T-SCOPE

/// Status of every single-object and per-halaqah endpoint, for all twelve
/// actors. Out of scope is 404 for a supervisor (study 6.3); teachers and
/// students keep their phase-1 codes.
#[tokio::test]
#[rustfmt::skip]
async fn t_scope4_single_object_status() {
    let Some(f) = Fx::new().await else { return };
    let mut fail = Failures::default();

    //                                                      A   S1  S2  T1  T2  T3  T4  St1 St2 St3 St4 St5
    let table: Vec<(String, [u16; 12])> = vec![
        // Halaqah detail.
        (format!("/api/rooms/{}", f.r1),                    [OK, OK, NF, OK, NF, NF, NF, OK, NO, NO, NO, NO]),
        (format!("/api/rooms/{}", f.r2),                    [OK, OK, NF, NF, OK, NF, NF, NO, OK, NO, NO, NO]),
        (format!("/api/rooms/{}", f.r3),                    [OK, NF, OK, NF, NF, OK, NF, OK, NO, OK, NO, NO]),
        (format!("/api/rooms/{}", f.r4),                    [OK, NF, NF, NF, NF, NF, OK, NO, NO, NO, OK, NO]),
        (format!("/api/rooms/{}", f.rs),                    [OK, OK, NF, NF, NF, NF, NF, NO, NO, NO, NO, OK]),
        // Enrolment lists.
        (format!("/api/rooms/{}/enrollments", f.r1),        [OK, OK, NF, OK, NO, NO, NO, NO, NO, NO, NO, NO]),
        (format!("/api/rooms/{}/enrollments", f.r3),        [OK, NF, OK, NO, NO, OK, NO, NO, NO, NO, NO, NO]),
        (format!("/api/rooms/{}/enrollments", f.r4),        [OK, NF, NF, NO, NO, NO, OK, NO, NO, NO, NO, NO]),
        (format!("/api/rooms/{}/enrollments", f.rs),        [OK, OK, NF, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
        (format!("/api/rooms/{}/enrollments/pending", f.r1),[OK, OK, NF, OK, NO, NO, NO, NO, NO, NO, NO, NO]),
        (format!("/api/rooms/{}/enrollments/pending", f.rs),[OK, OK, NF, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
        // Open to every signed-in user (unchanged).
        (format!("/api/rooms/{}/enrollments/count", f.r3),  [OK; 12]),
        (format!("/api/rooms/{}/my-enrollment", f.r3),      [OK; 12]),
        // Sessions, schedules, student memory of a halaqah.
        (format!("/api/rooms/{}/sessions", f.r1),           [OK, OK, NF, OK, NO, NO, NO, OK, NO, NO, NO, NO]),
        (format!("/api/rooms/{}/sessions", f.r3),           [OK, NF, OK, NO, NO, OK, NO, OK, NO, OK, NO, NO]),
        (format!("/api/rooms/{}/sessions", f.rs),           [OK, OK, NF, NO, NO, NO, NO, NO, NO, NO, NO, OK]),
        (format!("/api/rooms/{}/schedules", f.r1),          [OK, OK, NF, OK, NO, NO, NO, OK, NO, NO, NO, NO]),
        (format!("/api/rooms/{}/schedules", f.r3),          [OK, NF, OK, NO, NO, OK, NO, OK, NO, OK, NO, NO]),
        (format!("/api/rooms/{}/student-memory", f.r1),     [OK, OK, NF, OK, NO, NO, NO, NO, NO, NO, NO, NO]),
        (format!("/api/rooms/{}/student-memory", f.r3),     [OK, NF, OK, NO, NO, OK, NO, NO, NO, NO, NO, NO]),
        // One session, its drawings and calendar file.
        (format!("/api/sessions/{}", f.c1),                 [OK, OK, NF, OK, NO, NO, NO, OK, NO, NO, NO, NO]),
        (format!("/api/sessions/{}", f.c3),                 [OK, NF, OK, NO, NO, OK, NO, OK, NO, OK, NO, NO]),
        (format!("/api/sessions/{}", f.c4),                 [OK, NF, NF, NO, NO, NO, OK, NO, NO, NO, OK, NO]),
        (format!("/api/sessions/{}", f.cs),                 [OK, OK, NF, NO, NO, NO, NO, NO, NO, NO, NO, OK]),
        (format!("/api/sessions/{}/strokes", f.c1),         [OK, OK, NF, OK, NO, NO, NO, OK, NO, NO, NO, NO]),
        (format!("/api/sessions/{}/strokes", f.c3),         [OK, NF, OK, NO, NO, OK, NO, OK, NO, OK, NO, NO]),
        (format!("/api/sessions/{}/ics", f.c1),             [OK, OK, NF, OK, NO, NO, NO, OK, NO, NO, NO, NO]),
        // One record: the supervisor by halaqah scope (no halaqah: the
        // grader's scope); teachers by the grader, as in phase 1.
        (format!("/api/recitations/{}", f.rec11),           [OK, OK, NF, OK, NO, NO, NO, OK, NO, NO, NO, NO]),
        (format!("/api/recitations/{}", f.rec13),           [OK, NF, OK, NO, NO, OK, NO, OK, NO, NO, NO, NO]),
        (format!("/api/recitations/{}", f.rec1n),           [OK, OK, NF, OK, NO, NO, NO, OK, NO, NO, NO, NO]),
        (format!("/api/recitations/{}", f.rec22),           [OK, OK, NF, NO, OK, NO, NO, NO, OK, NO, NO, NO]),
        (format!("/api/recitations/{}", f.rec44),           [OK, NF, NF, NO, NO, NO, OK, NO, NO, NO, OK, NO]),
        (format!("/api/recitations/{}", f.rec55),           [OK, OK, NF, NO, NO, NO, NO, NO, NO, NO, NO, OK]),
        // A student's records and progress: S2 sees St1 only through R3.
        (format!("/api/students/{}/recitations", f.st1),    [OK, OK, OK, OK, NO, OK, NO, OK, NO, NO, NO, NO]),
        (format!("/api/students/{}/recitations", f.st2),    [OK, OK, NF, NO, OK, NO, NO, NO, OK, NO, NO, NO]),
        (format!("/api/students/{}/recitations", f.st3),    [OK, NF, OK, NO, NO, OK, NO, NO, NO, OK, NO, NO]),
        (format!("/api/students/{}/recitations", f.st4),    [OK, NF, NF, NO, NO, NO, OK, NO, NO, NO, OK, NO]),
        (format!("/api/students/{}/recitations", f.st5),    [OK, OK, NF, NO, NO, NO, NO, NO, NO, NO, NO, OK]),
        (format!("/api/students/{}/progress", f.st1),       [OK, OK, OK, OK, NO, OK, NO, OK, NO, NO, NO, NO]),
        (format!("/api/students/{}/progress", f.st3),       [OK, NF, OK, NO, NO, OK, NO, NO, NO, OK, NO, NO]),
        (format!("/api/students/{}/progress", f.st4),       [OK, NF, NF, NO, NO, NO, OK, NO, NO, NO, OK, NO]),
        // Supervision (study 9.2).
        ("/api/supervision/teachers".into(),                [OK, OK, OK, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
        (format!("/api/supervision/teachers/{}", f.t1),     [OK, OK, NF, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
        (format!("/api/supervision/teachers/{}", f.t2),     [OK, OK, NF, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
        (format!("/api/supervision/teachers/{}", f.t3),     [OK, NF, OK, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
        (format!("/api/supervision/teachers/{}", f.t4),     [OK, NF, NF, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
        // A supervisor is not a teacher of this list (not supervised).
        (format!("/api/supervision/teachers/{}", f.s1),     [NF, NF, NF, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
        (format!("/api/supervision/teachers/{}/students", f.t1), [OK, OK, NF, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
        (format!("/api/supervision/teachers/{}/students", f.t3), [OK, NF, OK, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
        ("/api/admin/supervision".into(),                   [OK, NO, NO, NO, NO, NO, NO, NO, NO, NO, NO, NO]),
    ];
    for (path, want) in &table {
        for (who, code) in EVERYONE.iter().zip(want.iter()) {
            let r = f.get(path, *who).await;
            fail.status(*who, &format!("GET {path}"), &r, *code);
        }
    }

    // Live: out of scope 404; her own halaqah: she teaches. Phase 5: S1
    // listens to her teacher T2's session as an observer, and an observer
    // (the admin too) gets a LiveKit token only while in the session's
    // participant list (409 join_session_first here, no WebSocket; was 403
    // for S1 and 200 for the admin in phase 4).
    const JF: u16 = 409;
    //                                                      A   S1  S2  T1  T2  T3  T4  St1 St2 St3 St4 St5
    let live: Vec<(Uuid, [u16; 12])> = vec![
        (f.l2,                                              [JF, JF, NF, NO, OK, NO, NO, NO, OK, NO, NO, NO]),
        (f.ls,                                              [JF, OK, NF, NO, NO, NO, NO, NO, NO, NO, NO, OK]),
    ];
    for (session, want) in &live {
        let body = json!({ "session_id": session });
        for (who, code) in EVERYONE.iter().zip(want.iter()) {
            let r = f.req(Method::POST, "/api/livekit/token", Some(body.clone()), *who).await;
            fail.status(*who, &format!("POST /api/livekit/token {session}"), &r, *code);
        }
    }
    // AF-030: join-meet is gone (410 for everyone; joining is the join link).
    let want_meet = [410; 12];
    let path = format!("/api/sessions/{}/join-meet", f.c1);
    for (who, code) in EVERYONE.iter().zip(want_meet.iter()) {
        let r = f.req(Method::POST, &path, None, *who).await;
        fail.status(*who, &format!("POST {path}"), &r, *code);
    }
    fail.check();
}

/// What each actor gets back in lists: exact ids.
#[tokio::test]
#[rustfmt::skip]
async fn t_scope4_list_contents() {
    let Some(f) = Fx::new().await else { return };
    let mut fail = Failures::default();
    let rooms = [f.r1, f.r2, f.r3, f.r4, f.rs];
    let students = [f.st1, f.st2, f.st3, f.st4, f.st5, f.stp, f.stq];
    let recs = [f.rec11, f.rec13, f.rec1n, f.rec22, f.rec33, f.rec44, f.rec55];
    let anns = [f.ann11, f.ann13, f.ann1n, f.ann22, f.ann33, f.ann44, f.ann55];

    // Halaqat.
    let want: Vec<(Who, Vec<Uuid>, bool)> = vec![
        (A, rooms.to_vec(), false),
        (S1, vec![f.r1, f.r2, f.rs], true),
        (S2, vec![f.r3], true),
        (T1, vec![f.r1], true),
        (T2, vec![f.r2], true),
        (T3, vec![f.r3], true),
        (T4, vec![f.r4], true),
        (St1, vec![f.r1, f.r3], false),
        (St5, vec![f.rs], false),
    ];
    for (who, ids, exact) in &want {
        let r = f.get("/api/rooms?limit=100", *who).await;
        fail.status(*who, "GET /api/rooms", &r, OK);
        let got = ids_of(&r.json, "id");
        let got = if *exact { got } else { keep(got, &rooms) };
        fail.eq(*who, "GET /api/rooms ids", got, s(ids));
        if *exact {
            fail.eq(*who, "GET /api/rooms total", r.json["total"].as_i64(), Some(ids.len() as i64));
        }
    }

    // Students (S1 fix): her teachers' students and her own.
    let want: Vec<(Who, u16, Vec<Uuid>)> = vec![
        (A, OK, vec![f.st1, f.st2, f.st3, f.st4, f.st5, f.stp, f.stq]),
        (S1, OK, vec![f.st1, f.st2, f.st5]),
        (S2, OK, vec![f.st1, f.st3]),
        (T1, OK, vec![f.st1]),
        (T3, OK, vec![f.st1, f.st3]),
        (T4, OK, vec![f.st4]),
        (St1, NO, vec![]),
    ];
    for (who, code, ids) in &want {
        let r = f.get("/api/students", *who).await;
        fail.status(*who, "GET /api/students", &r, *code);
        if *code == OK {
            let got = ids_of(&r.json, "id");
            let got = if *who == A { keep(got, &students) } else { got };
            fail.eq(*who, "GET /api/students ids", got, s(ids));
        }
    }
    // Direct enrolment (phase 5, `supervisor_manage`): off, refused; on, the
    // students of her scope not yet in R1.
    {
        let _guard = switch_lock().lock().await;
        let r = f.put("/api/admin/role-settings", json!({ "key": "supervisor_manage", "enabled": false }), A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let off = f.get(&format!("/api/students?exclude_room_id={}", f.r1), S1).await;
        let r = f.put("/api/admin/role-settings", json!({ "key": "supervisor_manage", "enabled": true }), A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        fail.eq(S1, "students not in R1, switch off", (off.status.as_u16(), code(&off)), (NO, "permission_disabled".to_string()));
        let r = f.get(&format!("/api/students?exclude_room_id={}", f.r1), S1).await;
        fail.status(S1, "students not in R1, switch on", &r, OK);
        fail.eq(S1, "students not in R1", ids_of(&r.json, "id"), s(&[f.st2, f.st5]));
    }

    // Enrolments of her teachers' halaqat.
    let r = f.get(&format!("/api/rooms/{}/enrollments", f.r1), S1).await;
    fail.eq(S1, "R1 enrollments", ids_of(&r.json, "student_id"), s(&[f.st1]));
    let r = f.get(&format!("/api/rooms/{}/enrollments/pending", f.r1), S1).await;
    fail.eq(S1, "R1 pending", ids_of(&r.json, "student_id"), s(&[f.stp]));
    let r = f.get(&format!("/api/rooms/{}/enrollments", f.r3), S2).await;
    fail.eq(S2, "R3 enrollments", ids_of(&r.json, "student_id"), s(&[f.st1, f.st3]));
    let r = f.get(&format!("/api/rooms/{}/student-memory", f.r2), S1).await;
    fail.eq(S1, "R2 student memory", ids_of(&r.json, "student_id"), s(&[f.st2]));

    // Sessions.
    let want: Vec<(Who, Vec<Uuid>)> = vec![
        (S1, vec![f.c1, f.u1, f.c2, f.u2, f.l2, f.cs, f.us, f.ls]),
        (S2, vec![f.c3, f.u3]),
        (T1, vec![f.c1, f.u1]),
        (T2, vec![f.c2, f.u2, f.l2]),
        (T4, vec![f.c4, f.u4]),
        (St1, vec![f.c1, f.u1, f.c3, f.u3]),
        (St5, vec![f.cs, f.us, f.ls]),
    ];
    for (who, ids) in &want {
        let r = f.get("/api/sessions?limit=100", *who).await;
        fail.status(*who, "GET /api/sessions", &r, OK);
        fail.eq(*who, "GET /api/sessions ids", ids_of(&r.json, "id"), s(ids));
        fail.eq(*who, "GET /api/sessions total", r.json["total"].as_i64(), Some(ids.len() as i64));
    }
    for (who, ids) in [(S1, vec![f.u1, f.u2, f.us]), (S2, vec![f.u3]), (T4, vec![f.u4])] {
        let r = f.get("/api/sessions/upcoming", who).await;
        fail.eq(who, "upcoming ids", ids_of(&r.json, "id"), s(&ids));
    }
    let r = f.get(&format!("/api/rooms/{}/sessions", f.r2), S1).await;
    fail.eq(S1, "R2 sessions", ids_of(&r.json, "id"), s(&[f.c2, f.u2, f.l2]));
    let r = f.get(&format!("/api/rooms/{}/schedules", f.r3), S2).await;
    fail.eq(S2, "R3 schedules", ids_of(&r.json, "id"), s(&[f.sc3]));
    let r = f.get(&format!("/api/rooms/{}/schedules", f.r1), S1).await;
    fail.eq(S1, "R1 schedules", ids_of(&r.json, "id"), s(&[f.sc1]));

    // Attendance: the supervisor reads the whole sheet, with full names.
    let r = f.get(&format!("/api/sessions/{}", f.c3), S2).await;
    fail.eq(S2, "C3 attendance", ids_of(&r.json["attendance"], "student_id"), s(&[f.st1, f.st3]));
    let r = f.get(&format!("/api/sessions/{}", f.c1), S1).await;
    fail.eq(S1, "C1 attendance", ids_of(&r.json["attendance"], "student_id"), s(&[f.st1]));
    let r = f.get(&format!("/api/sessions/{}", f.c3), St3).await;
    fail.eq(St3, "C3 attendance (own row)", ids_of(&r.json["attendance"], "student_id"), s(&[f.st3]));
    let r = f.get(&format!("/api/sessions/{}/strokes", f.c1), S1).await;
    fail.eq(S1, "C1 strokes", ids_of(&r.json, "id"), s(&[f.stroke1]));
    let r = f.get(&format!("/api/sessions/{}/strokes", f.c3), S2).await;
    fail.eq(S2, "C3 strokes", ids_of(&r.json, "id"), s(&[f.stroke3]));

    // Recitation feed (records in an active halaqah): the supervisor by
    // halaqah scope; teachers by the grader.
    let want: Vec<(Who, Vec<Uuid>)> = vec![
        (A, vec![f.rec11, f.rec13, f.rec22, f.rec33, f.rec44, f.rec55]),
        (S1, vec![f.rec11, f.rec22, f.rec55]),
        (S2, vec![f.rec13, f.rec33]),
        (T1, vec![f.rec11]),
        (T3, vec![f.rec13, f.rec33]),
        (T4, vec![f.rec44]),
        (St1, vec![f.rec11, f.rec13]),
    ];
    for (who, ids) in &want {
        let r = f.get("/api/recitations?limit=100", *who).await;
        fail.status(*who, "GET /api/recitations", &r, OK);
        let got = ids_of(&r.json, "id");
        let got = if *who == A { keep(got, &recs) } else { got };
        fail.eq(*who, "GET /api/recitations ids", got, s(ids));
    }
    let r = f.get(&format!("/api/recitations?limit=100&student_id={}", f.st1), S1).await;
    fail.eq(S1, "St1's records in the feed", ids_of(&r.json, "id"), s(&[f.rec11]));

    // A student's records (S4 rule, scope for the supervisor).
    let want: Vec<(Who, Vec<Uuid>)> = vec![
        (A, vec![f.rec11, f.rec13, f.rec1n]),
        (S1, vec![f.rec11, f.rec1n]),
        (S2, vec![f.rec13]),
        (T1, vec![f.rec11, f.rec1n]),
        (T3, vec![f.rec13]),
        (St1, vec![f.rec11, f.rec13, f.rec1n]),
    ];
    for (who, ids) in &want {
        let r = f.get(&format!("/api/students/{}/recitations", f.st1), *who).await;
        fail.eq(*who, "St1 records", ids_of(&r.json, "id"), s(ids));
        let r = f.get(&format!("/api/students/{}/progress", f.st1), *who).await;
        fail.eq(*who, "St1 progress total", r.json["total_recitations"].as_i64(), Some(ids.len() as i64));
    }

    // Annotations: the supervisor by the record scope.
    let want: Vec<(Who, Vec<Uuid>)> = vec![
        (A, anns.to_vec()),
        (S1, vec![f.ann11, f.ann1n, f.ann22, f.ann55]),
        (S2, vec![f.ann13, f.ann33]),
        (T1, vec![f.ann11, f.ann1n]),
        (T4, vec![f.ann44]),
        (St5, vec![f.ann55]),
    ];
    for (who, ids) in &want {
        let r = f.get("/api/error-annotations", *who).await;
        fail.status(*who, "GET /api/error-annotations", &r, OK);
        let got = ids_of(&r.json, "id");
        let got = if *who == A { keep(got, &anns) } else { got };
        fail.eq(*who, "annotations ids", got, s(ids));
        if *who != A {
            let r = f.get("/api/error-annotations/summary", *who).await;
            fail.eq(*who, "annotation summary", r.json["total_errors"].as_i64(), Some(ids.len() as i64));
        }
    }
    let path = format!("/api/error-annotations?recitation_id={}", f.rec13);
    for (who, ids) in [(S1, vec![]), (S2, vec![f.ann13])] {
        let r = f.get(&path, who).await;
        fail.eq(who, "annotations of rec13", ids_of(&r.json, "id"), s(&ids));
    }

    // Invitation links: each sees the links she created.
    let r = f.get("/api/share-links", S1).await;
    fail.status(S1, "GET /api/share-links", &r, OK);
    fail.eq(S1, "share links", keep(ids_of(&r.json, "id"), &[f.link1]), vec![]);

    // Figures over her scope (study 6.4).
    for (who, total, pending) in [(S1, 3, 2), (S2, 1, 0), (T1, 1, 1)] {
        let r = f.get("/api/rooms/stats", who).await;
        fail.eq(who, "rooms/stats total", r.json["total"].as_i64(), Some(total));
        fail.eq(who, "rooms/stats pending", r.json["pending_count_total"].as_i64(), Some(pending));
    }
    for (who, total) in [(S1, 8), (S2, 2), (T2, 3)] {
        let r = f.get("/api/sessions/stats", who).await;
        fail.eq(who, "sessions/stats total", r.json["total"].as_i64(), Some(total));
    }
    for (who, total) in [(S1, 3), (S2, 2), (T3, 2)] {
        let r = f.get("/api/recitations/stats", who).await;
        fail.eq(who, "recitations/stats total", r.json["total"].as_i64(), Some(total));
    }
    let r = f.get("/api/me/whats-new", S1).await;
    fail.status(S1, "GET /api/me/whats-new", &r, OK);

    // The supervision answers.
    let r = f.get("/api/supervision/teachers", S1).await;
    fail.eq(S1, "her teachers", ids_of(&r.json, "id"), s(&[f.t1, f.t2]));
    let r = f.get("/api/supervision/teachers", S2).await;
    fail.eq(S2, "her teachers", ids_of(&r.json, "id"), s(&[f.t3]));
    let r = f.get("/api/supervision/teachers", A).await;
    fail.eq(A, "all teachers", keep(ids_of(&r.json, "id"), &[f.t1, f.t2, f.t3, f.t4, f.s1, f.s2]), s(&[f.t1, f.t2, f.t3, f.t4]));
    let r = f.get(&format!("/api/supervision/teachers?supervisor_id={}", f.s1), A).await;
    fail.eq(A, "S1's teachers", ids_of(&r.json, "id"), s(&[f.t1, f.t2]));
    let r = f.get(&format!("/api/supervision/teachers?supervisor_id={}", f.s1), S2).await;
    fail.eq(S2, "?supervisor_id is the admin's", ids_of(&r.json, "id"), s(&[f.t3]));
    fail.check();
}

/// The teacher cards and detail carry the figures of study 6.2 and the
/// students' contact details.
#[tokio::test]
async fn t_scope4_supervision_figures() {
    let Some(f) = Fx::new().await else { return };
    sqlx::query("UPDATE users SET phone = '+96890000001', country_code = 'OM' WHERE id = $1")
        .bind(f.st1)
        .execute(&f.pool)
        .await
        .unwrap();
    let r = f.get("/api/supervision/teachers", S1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let t1 = r.json["teachers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == json!(f.t1.to_string()))
        .cloned()
        .unwrap();
    assert_eq!(t1["rooms_count"], json!(1), "{t1}");
    assert_eq!(t1["students_count"], json!(1), "{t1}");
    assert_eq!(t1["pending_count"], json!(1), "{t1}");
    assert_eq!(t1["sessions_held_30d"], json!(1), "{t1}");
    assert_eq!(t1["sessions_cancelled_30d"], json!(0), "{t1}");
    assert_eq!(t1["attendance_rate_30d"], json!(100.0), "{t1}");
    assert!(t1["last_session_at"].is_string(), "{t1}");
    assert!(t1["email"].is_string(), "{t1}");
    assert!(t1.get("phone").is_some(), "{t1}");
    assert_eq!(t1["calendar_connected"], json!(false), "{t1}");
    assert_eq!(t1["supervisor"]["id"], json!(f.s1.to_string()), "{t1}");
    // Totals for the home page: her teachers' figures, not her own halaqah.
    assert_eq!(r.json["totals"]["teachers"], json!(2), "{}", r.json);
    assert_eq!(r.json["totals"]["rooms"], json!(2), "{}", r.json);
    assert_eq!(r.json["totals"]["students"], json!(2), "{}", r.json);

    let r = f
        .get(&format!("/api/supervision/teachers/{}", f.t1), S1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["id"], json!(f.t1.to_string()));
    assert_eq!(ids_of(&r.json["rooms"], "id"), s(&[f.r1]), "{}", r.json);

    let r = f
        .get(&format!("/api/supervision/teachers/{}/students", f.t1), S1)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(ids_of(&r.json, "id"), s(&[f.st1]), "{}", r.json);
    let st1 = &r.json.as_array().unwrap()[0];
    assert_eq!(st1["phone"], json!("+96890000001"), "{st1}");
    assert!(st1["email"].as_str().unwrap().contains('@'), "{st1}");
    assert!(st1.get("full_name").is_some(), "{st1}");
    assert!(st1.get("country").is_some(), "{st1}");
    assert_eq!(ids_of(&st1["rooms"], "id"), s(&[f.r1]), "{st1}");
    assert!(st1["since"].is_string(), "{st1}");
    assert!(st1["last_recitation_at"].is_string(), "{st1}");
    assert_eq!(st1["attendance_rate"], json!(100.0), "{st1}");
    // Through T3, S2 sees St1 with R3 only.
    let r = f
        .get(&format!("/api/supervision/teachers/{}/students", f.t3), S2)
        .await;
    assert_eq!(ids_of(&r.json, "id"), s(&[f.st1, f.st3]), "{}", r.json);
    let st1 = r
        .json
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == json!(f.st1.to_string()))
        .unwrap();
    assert_eq!(ids_of(&st1["rooms"], "id"), s(&[f.r3]), "{st1}");
}

/// The room detail of her teacher's halaqah: the invitation token only while
/// she may invite there (phase 5: `supervisor_manage`; phase 4 asserted no
/// token, which is now the switch-off case), the attendance sheet with full
/// names.
#[tokio::test]
async fn t_scope4_read_only_details() {
    let Some(f) = Fx::new().await else { return };
    let _guard = switch_lock().lock().await;
    let r = f.put("/api/admin/role-settings", json!({ "key": "supervisor_manage", "enabled": false }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let off = f.get(&format!("/api/rooms/{}", f.r1), S1).await;
    let r = f.put("/api/admin/role-settings", json!({ "key": "supervisor_manage", "enabled": true }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(off.status, StatusCode::OK, "{}", off.text);
    assert!(off.json["share_token"].is_null(), "{}", off.json);
    let r = f.get(&format!("/api/rooms/{}", f.r1), S1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(r.json["share_token"].is_string(), "switch on: {}", r.json);
    share_link(&f.pool, f.rs, f.s1).await;
    let r = f.get(&format!("/api/rooms/{}", f.rs), S1).await;
    assert!(
        r.json["share_token"].is_string(),
        "her own halaqah: {}",
        r.json
    );
    let r = f.get(&format!("/api/sessions/{}", f.c1), S1).await;
    let row = &r.json["attendance"][0];
    assert_eq!(row["attendance_note"], json!("note"), "{row}");
    assert!(row.get("student_full_name").is_some(), "{row}");
}

/// Role-level gates for a supervisor, and T-ESC-3: she cannot create users,
/// invite staff, change roles, assign supervision, touch switches or read the
/// audit log.
#[tokio::test]
#[rustfmt::skip]
async fn t_esc_3_supervisor_role_gates() {
    let Some(f) = Fx::new().await else { return };
    let mut fail = Failures::default();
    let gets: Vec<(&str, u16)> = vec![
        ("/api/users", NO),
        ("/api/users/stats", NO),
        ("/api/teachers", NO),
        ("/api/admin/dashboard", NO),
        ("/api/admin/funnel", NO),
        ("/api/admin/settings", NO),
        ("/api/admin/google", NO),
        ("/api/admin/role-settings", NO),
        ("/api/admin/audit-log", NO),
        ("/api/admin/supervision", NO),
        ("/api/share-links?target_type=instance", NO),
        ("/api/google/calendar/status", OK),
        ("/api/students", OK),
        ("/api/rooms/stats", OK),
        ("/api/sessions/stats", OK),
        ("/api/recitations/stats", OK),
        ("/api/sessions/live-public", OK),
        ("/api/me/whats-new", OK),
        ("/api/auth/me", OK),
    ];
    for (path, want) in gets {
        let r = f.get(path, S1).await;
        fail.status(S1, &format!("GET {path}"), &r, want);
    }
    let writes: Vec<(Method, String, Value)> = vec![
        (Method::POST, "/api/users".into(), json!({ "name": "X", "email": unique_email("p4x"), "role": "teacher" })),
        (Method::POST, "/api/admin/staff".into(), json!({ "name": "X", "email": unique_email("p4y"), "role": "teacher" })),
        (Method::POST, "/api/admin/staff".into(), json!({ "name": "X", "email": unique_email("p4z"), "role": "supervisor" })),
        (Method::PUT, format!("/api/admin/users/{}/role", f.t4), json!({ "role": "supervisor" })),
        (Method::PUT, format!("/api/admin/users/{}/role", f.s1), json!({ "role": "teacher" })),
        (Method::PUT, format!("/api/admin/users/{}/role", f.st1), json!({ "role": "teacher", "drop_enrollments": true })),
        (Method::PUT, format!("/api/admin/supervision/{}", f.t4), json!({ "supervisor_id": f.s1 })),
        (Method::PUT, format!("/api/admin/supervision/{}", f.t1), json!({ "supervisor_id": null })),
        (Method::PUT, "/api/admin/role-settings".into(), json!({ "key": "supervisor_manage", "enabled": false })),
        (Method::PUT, "/api/admin/settings".into(), json!({})),
        (Method::PUT, format!("/api/users/{}", f.st1), json!({ "name": "x" })),
        (Method::DELETE, format!("/api/users/{}", f.st1), Value::Null),
    ];
    for (method, path, body) in writes {
        let body = if body.is_null() { None } else { Some(body) };
        let r = f.req(method.clone(), &path, body, S1).await;
        fail.status(S1, &format!("{method} {path}"), &r, NO);
    }
    // Nothing changed.
    fail.eq(S1, "T4 role", role_of(&f.pool, f.t4).await, "teacher".to_string());
    fail.eq(S1, "S1 role", role_of(&f.pool, f.s1).await, "supervisor".to_string());
    fail.eq(S1, "T4 supervisor", supervisor_of(&f.pool, f.t4).await, None);
    fail.eq(S1, "T1 supervisor", supervisor_of(&f.pool, f.t1).await, Some(f.s1));
    fail.check();
}

/// T-ESC-4: a teacher or a supervisor cannot call the assignment endpoint.
#[tokio::test]
async fn t_esc_4_assignment_is_admin_only() {
    let Some(f) = Fx::new().await else { return };
    for (who, teacher, sup) in [
        (T4, f.t4, Some(f.s1)),
        (T1, f.t1, None),
        (T1, f.t1, Some(f.s2)),
        (S2, f.t4, Some(f.s2)),
        (S2, f.t1, Some(f.s2)),
        (St1, f.t4, Some(f.s1)),
    ] {
        let r = f
            .put(
                &format!("/api/admin/supervision/{teacher}"),
                json!({ "supervisor_id": sup }),
                who,
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{who:?}: {}", r.text);
        let r = f.get("/api/admin/supervision", who).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{who:?}: {}", r.text);
    }
    assert_eq!(supervisor_of(&f.pool, f.t4).await, None);
    assert_eq!(supervisor_of(&f.pool, f.t1).await, Some(f.s1));
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM audit_log WHERE target_id = ANY($1) AND action LIKE 'supervisor_%'",
    )
    .bind(vec![f.t1, f.t4])
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(n, 0);
}

/// Phase 4 asserted that every manage action on her teachers' halaqat is
/// refused (403). Phase 5 opens the organising ones behind `supervisor_manage`
/// (on by default), so those assertions moved to the switch-off case (403
/// `permission_disabled`), with a switch-on twin (2xx). Grading, records,
/// attendance, starting a session, an instant session and deleting for good
/// stay refused (403) with the switch on. The same actions out of her scope
/// answer 404, and so does a halaqah for a teacher who is not hers. On her own
/// halaqah she acts as a teacher.
#[tokio::test]
#[rustfmt::skip]
async fn t_scope4_supervisor_manage_refused() {
    let Some(f) = Fx::new().await else { return };
    // The switch tests of this binary turn switches off.
    let _guard = switch_lock().lock().await;
    let mut fail = Failures::default();
    let soon = (chrono::Utc::now() + chrono::Duration::days(3)).to_rfc3339();
    let rec = |student: Uuid, room: Uuid| json!({ "student_id": student, "room_id": room, "surah": 1, "ayah_start": 1, "ayah_end": 3 });
    let ann = |r: Uuid| json!({ "recitation_id": r, "surah": 2, "ayah": 1, "error_severity": "jali", "error_category": "harf" });
    // Phase 5 twin: its own requests and an approved student to remove.
    let enr_r = enrol(&f.pool, f.r1, insert_password_user(&f.pool, "student", PW).await.0, "pending").await;
    let enr_x = enrol(&f.pool, f.r1, insert_password_user(&f.pool, "student", PW).await.0, "approved").await;
    let u1b = session(&f.pool, f.r1, "scheduled", 120).await;
    // Her teacher T1's halaqah: organising (phase 5, behind `supervisor_manage`).
    let manage: Vec<(Method, String, Option<Value>, u16)> = vec![
        (Method::POST, "/api/rooms".into(), Some(json!({ "name": "For T1", "teacher_id": f.t1 })), OK),
        (Method::PUT, format!("/api/rooms/{}", f.r1), Some(json!({ "name": "x" })), OK),
        (Method::PUT, format!("/api/rooms/{}/setup-complete", f.r1), None, OK),
        (Method::PUT, format!("/api/rooms/{}/venue", f.r1), Some(json!({ "venue": "livekit" })), OK),
        (Method::PUT, format!("/api/rooms/{}/enrollments/{}/approve", f.r1, f.enr_p), None, OK),
        (Method::PUT, format!("/api/rooms/{}/enrollments/{}/reject", f.r1, enr_r), None, 204),
        (Method::DELETE, format!("/api/rooms/{}/enrollments/{}", f.r1, enr_x), None, 204),
        (Method::POST, format!("/api/rooms/{}/enrollments", f.r1), Some(json!({ "student_id": f.st2 })), 201),
        (Method::POST, format!("/api/rooms/{}/invites", f.r1), Some(json!({ "emails": ["p4@example.com"] })), OK),
        (Method::POST, "/api/share-links".into(), Some(json!({ "target_type": "halaqah", "target_id": f.r1 })), 201),
        (Method::DELETE, format!("/api/share-links/{}", f.link1), None, OK),
        (Method::POST, "/api/sessions".into(), Some(json!({ "room_id": f.r1, "scheduled_at": soon })), 201),
        (Method::PUT, format!("/api/sessions/{}", f.u1), Some(json!({ "title": "x" })), OK),
        (Method::PUT, format!("/api/sessions/{}/venue", f.u1), Some(json!({ "venue": null })), OK),
        (Method::DELETE, format!("/api/sessions/{u1b}"), None, 204),
        (Method::POST, "/api/schedules".into(), Some(json!({ "room_id": f.r1, "day_of_week": 1, "start_time_minutes": 600 })), 201),
        (Method::PUT, format!("/api/schedules/{}", f.sc1), Some(json!({ "title": "x" })), OK),
        (Method::DELETE, format!("/api/schedules/{}", f.sc1), None, 204),
        // Archive last.
        (Method::DELETE, format!("/api/rooms/{}", f.r1), None, 204),
    ];
    // Never on her teacher's halaqah, whatever the switch: 403.
    let never: Vec<(Method, String, Option<Value>)> = vec![
        (Method::PUT, format!("/api/sessions/{}", f.u1), Some(json!({ "status": "in_progress" }))),
        (Method::PUT, format!("/api/sessions/{}/attendance", f.c1), Some(json!({ "attendance": [] }))),
        (Method::PUT, format!("/api/sessions/{}/plans/reorder", f.c1), Some(json!({ "plan_ids": [] }))),
        (Method::POST, "/api/sessions/instant".into(), Some(json!({ "room_id": f.r1 }))),
        (Method::POST, "/api/recitations".into(), Some(rec(f.st1, f.r1))),
        (Method::PUT, format!("/api/recitations/{}", f.rec11), Some(json!({ "teacher_notes": "x" }))),
        (Method::DELETE, format!("/api/recitations/{}", f.rec11), None),
        (Method::POST, "/api/error-annotations".into(), Some(ann(f.rec11))),
        (Method::DELETE, format!("/api/error-annotations/{}", f.ann11), None),
        (Method::DELETE, format!("/api/rooms/{}/permanent", f.r1), None),
    ];

    // `supervisor_manage` off: she only sees (study 5.1).
    let r = f.put("/api/admin/role-settings", json!({ "key": "supervisor_manage", "enabled": false }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let mut off = Vec::new();
    for (method, path, body, _) in &manage {
        let r = f.req(method.clone(), path, body.clone(), S1).await;
        off.push((format!("off: {method} {path}"), r.status.as_u16(), code(&r)));
    }
    let r = f.put("/api/admin/role-settings", json!({ "key": "supervisor_manage", "enabled": true }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    for (what, status, c) in off {
        fail.eq(S1, &what, (status, c.as_str()), (NO, "permission_disabled"));
    }
    for (method, path, body) in &never {
        let r = f.req(method.clone(), path, body.clone(), S1).await;
        fail.status(S1, &format!("never: {method} {path}"), &r, NO);
    }
    let cases: Vec<(Method, String, Option<Value>, u16)> = vec![
        // Out of her scope (T3, S2's teacher; T4, no supervisor): 404, she
        // cannot learn it exists.
        (Method::POST, "/api/rooms".into(), Some(json!({ "name": "For T3", "teacher_id": f.t3 })), NF),
        (Method::POST, "/api/rooms".into(), Some(json!({ "name": "For T4", "teacher_id": f.t4 })), NF),
        (Method::PUT, format!("/api/rooms/{}", f.r3), Some(json!({ "name": "x" })), NF),
        (Method::DELETE, format!("/api/rooms/{}", f.r3), None, NF),
        (Method::POST, "/api/sessions".into(), Some(json!({ "room_id": f.r3, "scheduled_at": soon })), NF),
        (Method::PUT, format!("/api/sessions/{}", f.u3), Some(json!({ "title": "x" })), NF),
        (Method::PUT, format!("/api/sessions/{}/attendance", f.c3), Some(json!({ "attendance": [] })), NF),
        (Method::POST, "/api/schedules".into(), Some(json!({ "room_id": f.r3, "day_of_week": 1, "start_time_minutes": 600 })), NF),
        (Method::DELETE, format!("/api/schedules/{}", f.sc3), None, NF),
        (Method::POST, "/api/share-links".into(), Some(json!({ "target_type": "halaqah", "target_id": f.r3 })), NF),
        (Method::POST, format!("/api/rooms/{}/invites", f.r3), Some(json!({ "emails": ["p4@example.com"] })), NF),
        (Method::POST, "/api/sessions/instant".into(), Some(json!({ "room_id": f.r3 })), NF),
        (Method::POST, "/api/recitations".into(), Some(rec(f.st3, f.r3)), NF),
        (Method::PUT, format!("/api/recitations/{}", f.rec33), Some(json!({ "teacher_notes": "x" })), NF),
        (Method::POST, "/api/error-annotations".into(), Some(ann(f.rec33)), NF),
    ];
    for (method, path, body, want) in cases {
        let r = f.req(method.clone(), &path, body, S1).await;
        fail.status(S1, &format!("{method} {path}"), &r, want);
    }

    // Nothing changed so far.
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM rooms WHERE teacher_id = ANY($1)")
        .bind(vec![f.t1, f.t3, f.t4, f.s1]).fetch_one(&f.pool).await.unwrap();
    fail.eq(S1, "halaqat of T1, T3, T4, S1", n, 4);
    let name: String = sqlx::query_scalar("SELECT name FROM rooms WHERE id = $1").bind(f.r1).fetch_one(&f.pool).await.unwrap();
    fail.eq(S1, "R1 name", name.as_str(), "P4 R1");
    let status: String = sqlx::query_scalar("SELECT status FROM enrollments WHERE id = $1").bind(f.enr_p).fetch_one(&f.pool).await.unwrap();
    fail.eq(S1, "StP still pending", status.as_str(), "pending");
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM sessions WHERE room_id = ANY($1)")
        .bind(vec![f.r1, f.r3]).fetch_one(&f.pool).await.unwrap();
    fail.eq(S1, "sessions of R1 and R3", n, 5);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM recitations WHERE room_id = ANY($1)")
        .bind(vec![f.r1, f.r3]).fetch_one(&f.pool).await.unwrap();
    fail.eq(S1, "records of R1 and R3", n, 3);
    let st: String = sqlx::query_scalar("SELECT status::text FROM sessions WHERE id = $1").bind(f.u1).fetch_one(&f.pool).await.unwrap();
    fail.eq(S1, "U1 not started", st.as_str(), "scheduled");

    // `supervisor_manage` on (the default): the switch-on twin, each done.
    for (method, path, body, want) in &manage {
        let r = f.req(method.clone(), path, body.clone(), S1).await;
        fail.status(S1, &format!("on: {method} {path}"), &r, *want);
    }
    let status: String = sqlx::query_scalar("SELECT status FROM enrollments WHERE id = $1").bind(f.enr_p).fetch_one(&f.pool).await.unwrap();
    fail.eq(S1, "on: StP approved", status.as_str(), "approved");
    let active: bool = sqlx::query_scalar("SELECT is_active FROM rooms WHERE id = $1").bind(f.r1).fetch_one(&f.pool).await.unwrap();
    fail.eq(S1, "on: R1 archived", active, false);

    // Her own halaqah: she teaches (study D3).
    let own: Vec<(Method, String, Option<Value>, u16)> = vec![
        (Method::PUT, format!("/api/rooms/{}", f.rs), Some(json!({ "name": "P4 RS" })), OK),
        (Method::PUT, format!("/api/rooms/{}/enrollments/{}/approve", f.rs, f.enr_q), None, OK),
        (Method::POST, "/api/sessions".into(), Some(json!({ "room_id": f.rs, "scheduled_at": soon })), 201),
        (Method::POST, "/api/schedules".into(), Some(json!({ "room_id": f.rs, "day_of_week": 1, "start_time_minutes": 600 })), 201),
        (Method::POST, "/api/recitations".into(), Some(rec(f.st5, f.rs)), 201),
        (Method::PUT, format!("/api/recitations/{}", f.rec55), Some(json!({ "teacher_notes": "ok" })), OK),
        (Method::POST, "/api/error-annotations".into(), Some(ann(f.rec55)), 201),
        (Method::PUT, format!("/api/sessions/{}/attendance", f.cs), Some(json!({ "attendance": [] })), OK),
        (Method::POST, "/api/share-links".into(), Some(json!({ "target_type": "halaqah", "target_id": f.rs })), 201),
        (Method::POST, "/api/rooms".into(), Some(json!({ "name": "P4 own second" })), OK),
        (Method::POST, "/api/rooms".into(), Some(json!({ "name": "P4 own third", "teacher_id": f.s1 })), OK),
    ];
    for (method, path, body, want) in own {
        let r = f.req(method.clone(), &path, body, S1).await;
        fail.status(S1, &format!("own: {method} {path}"), &r, want);
        if path == "/api/rooms" && r.status == StatusCode::OK {
            fail.eq(S1, "new halaqah is hers", r.json["teacher_id"].as_str().map(str::to_string), Some(f.s1.to_string()));
        }
    }
    // A grade she gives in her own halaqah is hers to edit; T1's never.
    let r = f.req(Method::POST, "/api/recitations", Some(rec(f.st5, f.rs)), S1).await;
    fail.eq(S1, "grader of her record", r.json["teacher_id"].as_str().map(str::to_string), Some(f.s1.to_string()));
    fail.check();
}

/// The teacher switches also bind a supervisor on her own halaqah (she
/// teaches under them); `supervisor_manage` off leaves her viewing and her
/// own halaqah (it gates only her teachers' halaqat, phase 5).
#[tokio::test]
async fn t_scope4_teacher_switches_bind_her_own_halaqah() {
    let Some(f) = Fx::new().await else { return };
    let _guard = switch_lock().lock().await;
    let set = |key: &'static str, on: bool| {
        let f = &f;
        async move {
            let r = f
                .put(
                    "/api/admin/role-settings",
                    json!({ "key": key, "enabled": on }),
                    A,
                )
                .await;
            assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        }
    };
    set("teacher_create_rooms", false).await;
    let r = f
        .req(
            Method::POST,
            "/api/rooms",
            Some(json!({ "name": "blocked" })),
            S1,
        )
        .await;
    let refused = (r.status, code(&r));
    set("teacher_create_rooms", true).await;
    assert_eq!(
        refused,
        (StatusCode::FORBIDDEN, "permission_disabled".to_string())
    );

    set("supervisor_manage", false).await;
    let r = f.get(&format!("/api/rooms/{}", f.r1), S1).await;
    let seen = r.status;
    let r = f
        .put(
            &format!("/api/rooms/{}", f.rs),
            json!({ "name": "P4 RS" }),
            S1,
        )
        .await;
    let own = r.status;
    set("supervisor_manage", true).await;
    assert_eq!(seen, StatusCode::OK);
    assert_eq!(own, StatusCode::OK);
}

fn switch_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// `permissions` in `/api/auth/me` for a supervisor: the teacher's (for her
/// own halaqat) and `supervision_view`; nothing of the admin's. Phase 5 adds
/// her organising (`supervision_manage`, `enroll_direct`, `enrollment_move`,
/// behind `supervisor_manage`) and listening (`live_observe`, her teachers'
/// sessions only).
#[tokio::test]
async fn t_scope4_me_permissions_and_supervisor() {
    let Some(f) = Fx::new().await else { return };
    let _guard = switch_lock().lock().await;
    let names = |v: &Value| -> Vec<String> {
        let mut out: Vec<String> = v
            .as_array()
            .unwrap_or(&vec![])
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect();
        out.sort();
        out
    };
    let mut want: Vec<String> = [
        "calendar_connect",
        // AF-035.
        "meet_connect",
        "room_create",
        "room_edit",
        "room_make_public",
        "room_archive",
        "enrollments_view",
        "enrollments_manage",
        "students_list",
        "invite",
        "sessions_manage",
        "session_instant",
        "session_auto_room",
        "attendance_edit",
        "session_run",
        "records_write",
        "supervision_view",
        // Phase 5.
        "supervision_manage",
        "enroll_direct",
        "enrollment_move",
        "live_observe",
        // AF-018: issuing in her scope; AF-047: handing over (both while
        // «مشرفات الأميرات يُصدرن الشهادات» is on, the default).
        "certificates_issue",
        "certificates_release",
        // AF-024 phase B: her own series and titles, adding for her أميرات,
        // their capacity and place, and places.
        "series_manage",
        "series_add_for_teacher",
        "series_capacity_edit",
        "places_manage",
        "session_titles",
        "series_place_change",
        // AF-024 phase D: attendance in place of her أميرات (switch on).
        "attendance_supervise",
        // AF-024 phase E: asking for a change on her own حلقة, deciding her
        // أميرات' requests (a series-wide request stays off by default).
        "change_request_create",
        "change_request_decide",
        // AF-007 (AF-027): recording the halaqat she teaches herself.
        "recordings_manage",
    ]
    .iter()
    .map(|x| x.to_string())
    .collect();
    want.sort();
    let r = f.get("/api/auth/me", S1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["role"], json!("supervisor"));
    assert_eq!(names(&r.json["permissions"]), want);
    assert!(
        r.json.get("supervisor").is_none(),
        "only a teacher has it: {}",
        r.json
    );

    let r = f.get("/api/auth/me", A).await;
    assert!(names(&r.json["permissions"]).contains(&"supervision_view".to_string()));
    assert!(r.json.get("supervisor").is_none(), "{}", r.json);
    let r = f.get("/api/auth/me", T1).await;
    assert!(!names(&r.json["permissions"]).contains(&"supervision_view".to_string()));

    // A teacher: her supervisor, or null.
    let s1_name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(f.s1)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = f.get("/api/auth/me", T1).await;
    assert_eq!(
        r.json["supervisor"],
        json!({ "id": f.s1.to_string(), "name": s1_name })
    );
    let r = f.get("/api/auth/me", T4).await;
    assert!(
        r.json.get("supervisor").is_some_and(Value::is_null),
        "{}",
        r.json
    );
    let r = f.get("/api/auth/me", St1).await;
    assert!(r.json.get("supervisor").is_none(), "{}", r.json);
    // The admin's view of a teacher's account carries the same.
    let r = f.get(&format!("/api/users/{}", f.t1), A).await;
    assert_eq!(
        r.json["supervisor"]["id"],
        json!(f.s1.to_string()),
        "{}",
        r.json
    );
    let r = f.get(&format!("/api/users/{}", f.t4), A).await;
    assert!(
        r.json.get("supervisor").is_some_and(Value::is_null),
        "{}",
        r.json
    );
}

/// User counts and dashboard totals: supervisors are their own number; the
/// role filter knows them.
#[tokio::test]
async fn t_scope4_counts_and_filter() {
    let Some(f) = Fx::new().await else { return };
    let supervisors: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM users WHERE role = 'supervisor'")
            .fetch_one(&f.pool)
            .await
            .unwrap();
    let r = f.get("/api/users/stats", A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(r.json["supervisors"].as_i64().unwrap() >= 2, "{}", r.json);
    assert!(
        r.json["supervisors"].as_i64().unwrap() <= supervisors + 50,
        "{}",
        r.json
    );
    let r = f.get("/api/admin/dashboard", A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let totals = r.json.get("totals").unwrap_or(&r.json);
    assert!(totals["supervisors"].as_i64().unwrap() >= 2, "{}", r.json);
    let r = f.get("/api/users?role=supervisor&limit=100", A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let items = r.json["items"].as_array().cloned().unwrap_or_default();
    assert!(
        items.iter().all(|u| u["role"] == json!("supervisor")),
        "{}",
        r.json
    );
    // The admin's teacher picker marks the supervisors who teach.
    let r = f.get("/api/teachers", A).await;
    let s1 = r
        .json
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == json!(f.s1.to_string()))
        .cloned();
    assert_eq!(
        s1.map(|t| t["role"].clone()),
        Some(json!("supervisor")),
        "{}",
        r.json
    );
    let t1 = r
        .json
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == json!(f.t1.to_string()))
        .cloned();
    assert_eq!(t1.map(|t| t["role"].clone()), Some(json!("teacher")));
}

// --------------------------------------------------------------- assignment

#[derive(Debug, sqlx::FromRow)]
struct AuditRow {
    action: String,
    actor_id: Option<Uuid>,
    target_id: Option<Uuid>,
    details: Value,
}

async fn audit_rows(pool: &PgPool, target: Uuid) -> Vec<AuditRow> {
    sqlx::query_as(
        "SELECT action, actor_id, target_id, details FROM audit_log WHERE target_id = $1 ORDER BY id",
    )
    .bind(target)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// `GET /api/admin/supervision`: each supervisor with her teachers, and the
/// teachers with none.
#[tokio::test]
async fn t_assign_board() {
    let Some(f) = Fx::new().await else { return };
    let r = f.get("/api/admin/supervision", A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let sups = r.json["supervisors"].as_array().unwrap();
    let s1 = sups
        .iter()
        .find(|x| x["id"] == json!(f.s1.to_string()))
        .unwrap();
    assert_eq!(ids_of(&s1["teachers"], "id"), s(&[f.t1, f.t2]), "{s1}");
    let t1 = s1["teachers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == json!(f.t1.to_string()))
        .unwrap();
    assert_eq!(t1["rooms_count"], json!(1), "{t1}");
    assert_eq!(t1["students_count"], json!(1), "{t1}");
    let s2 = sups
        .iter()
        .find(|x| x["id"] == json!(f.s2.to_string()))
        .unwrap();
    assert_eq!(ids_of(&s2["teachers"], "id"), s(&[f.t3]), "{s2}");
    let unassigned = ids_of(&r.json["unassigned"], "id");
    assert!(unassigned.contains(&f.t4.to_string()), "{}", r.json);
    assert!(!unassigned.contains(&f.t1.to_string()), "{}", r.json);
    // Supervisors are never in the teachers' columns.
    assert!(!unassigned.contains(&f.s1.to_string()));
}

/// `PUT /api/admin/supervision/{teacher}`: assign, move, unassign; one audit
/// row each with `{from, to}`; role integrity checked; no row for no change.
#[tokio::test]
async fn t_assign_put_and_audit() {
    let Some(f) = Fx::new().await else { return };
    let path = format!("/api/admin/supervision/{}", f.t4);
    let r = f.put(&path, json!({ "supervisor_id": f.s1 }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["teacher_id"], json!(f.t4.to_string()));
    assert_eq!(r.json["supervisor"]["id"], json!(f.s1.to_string()));
    assert_eq!(supervisor_of(&f.pool, f.t4).await, Some(f.s1));
    let r = f.put(&path, json!({ "supervisor_id": f.s1 }), A).await;
    assert_eq!(r.status, StatusCode::OK, "same again: {}", r.text);
    let r = f.put(&path, json!({ "supervisor_id": f.s2 }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(supervisor_of(&f.pool, f.t4).await, Some(f.s2));
    let r = f.put(&path, json!({ "supervisor_id": null }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(r.json["supervisor"].is_null(), "{}", r.json);
    assert_eq!(supervisor_of(&f.pool, f.t4).await, None);
    let r = f.put(&path, json!({ "supervisor_id": null }), A).await;
    assert_eq!(r.status, StatusCode::OK, "nothing to remove: {}", r.text);

    let rows = audit_rows(&f.pool, f.t4).await;
    let got: Vec<(&str, Value)> = rows
        .iter()
        .map(|r| (r.action.as_str(), r.details.clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "supervisor_assigned",
                json!({ "from": null, "to": f.s1.to_string() })
            ),
            (
                "supervisor_changed",
                json!({ "from": f.s1.to_string(), "to": f.s2.to_string() })
            ),
            (
                "supervisor_unassigned",
                json!({ "from": f.s2.to_string(), "to": null })
            ),
        ]
    );
    assert!(rows
        .iter()
        .all(|r| r.actor_id == Some(f.a) && r.target_id == Some(f.t4)));

    // Role integrity: the left side a teacher, the right side a supervisor.
    let cases = [
        (
            f.t4,
            json!({ "supervisor_id": f.t1 }),
            400,
            "not_a_supervisor",
        ),
        (
            f.t4,
            json!({ "supervisor_id": f.st1 }),
            400,
            "not_a_supervisor",
        ),
        (
            f.t4,
            json!({ "supervisor_id": f.a }),
            400,
            "not_a_supervisor",
        ),
        (
            f.t4,
            json!({ "supervisor_id": Uuid::new_v4() }),
            400,
            "not_a_supervisor",
        ),
        (
            f.st1,
            json!({ "supervisor_id": f.s1 }),
            400,
            "not_a_teacher",
        ),
        (f.s2, json!({ "supervisor_id": f.s1 }), 400, "not_a_teacher"),
        (f.s1, json!({ "supervisor_id": f.s1 }), 400, "not_a_teacher"),
        (
            Uuid::new_v4(),
            json!({ "supervisor_id": f.s1 }),
            404,
            "not_found",
        ),
    ];
    for (teacher, body, status, want) in cases {
        let r = f
            .put(
                &format!("/api/admin/supervision/{teacher}"),
                body.clone(),
                A,
            )
            .await;
        assert_eq!(
            (r.status.as_u16(), code(&r)),
            (status, want.to_string()),
            "{teacher} {body}: {}",
            r.text
        );
    }
    assert_eq!(
        audit_rows(&f.pool, f.t4).await.len(),
        3,
        "refusals write nothing"
    );
    assert_eq!(audit_rows(&f.pool, f.st1).await.len(), 0);
}

/// T-MOVE: after T2 moves from S1 to S2, S1's next calls on T2, her halaqah,
/// her students and records are 404 / empty, and S2's are 200.
#[tokio::test]
#[rustfmt::skip]
async fn t_move_takes_effect_on_the_next_call() {
    let Some(f) = Fx::new().await else { return };
    let mut fail = Failures::default();
    let paths = [
        format!("/api/supervision/teachers/{}", f.t2),
        format!("/api/supervision/teachers/{}/students", f.t2),
        format!("/api/rooms/{}", f.r2),
        format!("/api/rooms/{}/enrollments", f.r2),
        format!("/api/rooms/{}/sessions", f.r2),
        format!("/api/sessions/{}", f.c2),
        format!("/api/recitations/{}", f.rec22),
        format!("/api/students/{}/recitations", f.st2),
        format!("/api/students/{}/progress", f.st2),
    ];
    for p in &paths {
        fail.status(S1, &format!("before: GET {p}"), &f.get(p, S1).await, OK);
        fail.status(S2, &format!("before: GET {p}"), &f.get(p, S2).await, NF);
    }
    let r = f.put(&format!("/api/admin/supervision/{}", f.t2), json!({ "supervisor_id": f.s2 }), A).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    for p in &paths {
        fail.status(S1, &format!("after: GET {p}"), &f.get(p, S1).await, NF);
        fail.status(S2, &format!("after: GET {p}"), &f.get(p, S2).await, OK);
    }
    // Lists swap exactly T2's data.
    let r = f.get("/api/rooms?limit=100", S1).await;
    fail.eq(S1, "rooms after", ids_of(&r.json, "id"), s(&[f.r1, f.rs]));
    let r = f.get("/api/rooms?limit=100", S2).await;
    fail.eq(S2, "rooms after", ids_of(&r.json, "id"), s(&[f.r2, f.r3]));
    let r = f.get("/api/students", S1).await;
    fail.eq(S1, "students after", ids_of(&r.json, "id"), s(&[f.st1, f.st5]));
    let r = f.get("/api/students", S2).await;
    fail.eq(S2, "students after", ids_of(&r.json, "id"), s(&[f.st1, f.st2, f.st3]));
    let r = f.get("/api/supervision/teachers", S1).await;
    fail.eq(S1, "teachers after", ids_of(&r.json, "id"), s(&[f.t1]));
    let r = f.get("/api/supervision/teachers", S2).await;
    fail.eq(S2, "teachers after", ids_of(&r.json, "id"), s(&[f.t2, f.t3]));
    let r = f.get("/api/recitations?limit=100", S1).await;
    fail.eq(S1, "records after", ids_of(&r.json, "id"), s(&[f.rec11, f.rec55]));
    let r = f.get("/api/sessions?limit=100", S1).await;
    fail.eq(S1, "sessions after", ids_of(&r.json, "id"), s(&[f.c1, f.u1, f.cs, f.us, f.ls]));
    // T1 under S1 still cannot see T2, as before.
    fail.status(T1, "T1 on R2", &f.get(&format!("/api/rooms/{}", f.r2), T1).await, NF);
    fail.check();
}

// -------------------------------------------------------------- role change

async fn put_role(f: &Fx, id: Uuid, body: Value) -> Reply {
    f.put(&format!("/api/admin/users/{id}/role"), body, A).await
}

/// The guards of study 9.1 with a supervisor.
#[tokio::test]
async fn t_role_change_with_a_supervisor() {
    let Some(f) = Fx::new().await else { return };

    // teacher → supervisor: allowed; she keeps her halaqah; her own
    // supervision row goes (a supervisor is not supervised).
    let r = put_role(&f, f.t1, json!({ "role": "supervisor" })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["role"], json!("supervisor"));
    assert_eq!(supervisor_of(&f.pool, f.t1).await, None);
    let rooms: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM rooms WHERE teacher_id = $1")
        .bind(f.t1)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(rooms, 1);
    let actions: Vec<String> = audit_rows(&f.pool, f.t1)
        .await
        .into_iter()
        .map(|r| r.action)
        .collect();
    assert_eq!(actions, vec!["supervisor_unassigned", "role_changed"]);
    // ...and as a supervisor who teaches, she still teaches R1.
    let r = f
        .put(
            &format!("/api/rooms/{}", f.r1),
            json!({ "name": "P4 R1" }),
            T1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);

    // supervisor → teacher with teachers: 409 with the count.
    let r = put_role(&f, f.s1, json!({ "role": "teacher" })).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "{}", r.text);
    assert_eq!(code(&r), "supervisor_has_teachers");
    assert_eq!(r.json["count"], json!(1), "T2 is left under S1: {}", r.json);
    // reassign_to must be another supervisor.
    for bad in [f.s1, f.t2, f.st1, Uuid::new_v4()] {
        let r = put_role(&f, f.s1, json!({ "role": "teacher", "reassign_to": bad })).await;
        assert_eq!(
            (r.status, code(&r)),
            (StatusCode::BAD_REQUEST, "invalid_reassign".into()),
            "{bad}: {}",
            r.text
        );
    }
    let r = put_role(&f, f.s1, json!({ "role": "teacher", "reassign_to": f.s2 })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(supervisor_of(&f.pool, f.t2).await, Some(f.s2));
    let role_row = audit_rows(&f.pool, f.s1)
        .await
        .into_iter()
        .find(|r| r.action == "role_changed")
        .unwrap();
    assert_eq!(
        role_row.details["reassigned_to"],
        json!(f.s2.to_string()),
        "{:?}",
        role_row
    );
    assert_eq!(role_row.details["teachers"], json!(1), "{:?}", role_row);
    let moved: Vec<String> = audit_rows(&f.pool, f.t2)
        .await
        .into_iter()
        .map(|r| r.action)
        .collect();
    assert_eq!(moved, vec!["supervisor_changed"]);
    // S1 (now a teacher) still owns RS: → student is refused.
    let r = put_role(&f, f.s1, json!({ "role": "student" })).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "teacher_has_rooms".into()),
        "{}",
        r.text
    );

    // supervisor → student: her teachers first, then her halaqat.
    let r = put_role(&f, f.s2, json!({ "role": "student" })).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "supervisor_has_teachers".into()),
        "{}",
        r.text
    );
    assert_eq!(r.json["count"], json!(2));
    let r = put_role(&f, f.s2, json!({ "role": "student", "unassign": true })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(supervisor_of(&f.pool, f.t2).await, None);
    assert_eq!(supervisor_of(&f.pool, f.t3).await, None);
    let unassigned: Vec<String> = audit_rows(&f.pool, f.t3)
        .await
        .into_iter()
        .map(|r| r.action)
        .collect();
    assert_eq!(unassigned, vec!["supervisor_unassigned"]);

    // student → supervisor: her enrolments first.
    let r = put_role(&f, f.st4, json!({ "role": "supervisor" })).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::CONFLICT, "has_enrollments".into()),
        "{}",
        r.text
    );
    let r = put_role(
        &f,
        f.st4,
        json!({ "role": "supervisor", "drop_enrollments": true }),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(role_of(&f.pool, f.st4).await, "supervisor");

    // Admins stay locked; nobody changes her own role.
    let r = put_role(&f, f.a, json!({ "role": "supervisor" })).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = put_role(&f, f.st4, json!({ "role": "admin" })).await;
    assert_eq!(
        (r.status, code(&r)),
        (StatusCode::FORBIDDEN, "admin_role_locked".into())
    );
    // A refused change writes nothing.
    let before = audit_rows(&f.pool, f.t3).await.len();
    let r = put_role(&f, f.t3, json!({ "role": "student" })).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(audit_rows(&f.pool, f.t3).await.len(), before);
}

/// Staff invitation: `role: supervisor`, and a teacher with her supervisor.
#[tokio::test]
async fn t_staff_invitation_with_supervisor() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut cfg = default_config();
    cfg.notifications_enabled = true;
    let f = Fx::on(pool, cfg).await;
    let email = unique_email("p4sup");
    let r = f
        .req(
            Method::POST,
            "/api/admin/staff",
            Some(json!({ "email": email, "name": "مشرفة", "role": "supervisor" })),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json["user"]["role"], json!("supervisor"));
    let sup: Uuid = r.json["user"]["id"].as_str().unwrap().parse().unwrap();
    let row = audit_rows(&f.pool, sup).await;
    assert_eq!(row.len(), 1);
    assert_eq!(row[0].details["role"], json!("supervisor"));
    // The invitation e-mail names the role.
    let (template, body): (String, String) = sqlx::query_as(
        "SELECT template_key, body_text FROM notifications WHERE recipient_email = $1",
    )
    .bind(&email)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(template, "staff_invite");
    assert!(body.contains("بصفة مشرفة"), "{body}");
    assert!(!body.contains("أميرة سلسلة حلقات"), "{body}");

    let email = unique_email("p4tea");
    let r = f
        .req(
            Method::POST,
            "/api/admin/staff",
            Some(
                json!({ "email": email, "name": "أميرة", "role": "teacher", "supervisor_id": sup }),
            ),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let teacher: Uuid = r.json["user"]["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(supervisor_of(&f.pool, teacher).await, Some(sup));
    let actions: Vec<String> = audit_rows(&f.pool, teacher)
        .await
        .into_iter()
        .map(|r| r.action)
        .collect();
    assert_eq!(actions, vec!["staff_invited", "supervisor_assigned"]);
    let rows = audit_rows(&f.pool, teacher).await;
    assert_eq!(rows[0].details["supervisor_id"], json!(sup.to_string()));

    for body in [
        json!({ "email": unique_email("p4b1"), "name": "Staff Name", "role": "teacher", "supervisor_id": f.t1 }),
        json!({ "email": unique_email("p4b2"), "name": "Staff Name", "role": "teacher", "supervisor_id": Uuid::new_v4() }),
        json!({ "email": unique_email("p4b3"), "name": "Staff Name", "role": "supervisor", "supervisor_id": sup }),
    ] {
        let r = f
            .req(Method::POST, "/api/admin/staff", Some(body.clone()), A)
            .await;
        assert_eq!(
            (r.status, code(&r)),
            (StatusCode::BAD_REQUEST, "invalid_supervisor".into()),
            "{body}: {}",
            r.text
        );
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM users WHERE email = $1")
            .bind(body["email"].as_str().unwrap())
            .fetch_one(&f.pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "nothing created");
    }
}

// --------------------------------------------------------------- WebSocket

/// Opens the live-session WebSocket on a real server; returns the HTTP status
/// of the upgrade and, on 101, the first text frame.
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

/// One frame: (opcode, payload), or None at end of stream / timeout.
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

/// Reads frames until a close frame (opcode 8) or the end of the stream.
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

fn participants(v: &Value) -> Option<Vec<Value>> {
    if let Some(arr) = v.get("participants").and_then(Value::as_array) {
        return Some(arr.clone());
    }
    match v {
        Value::Object(map) => map.values().find_map(participants),
        _ => None,
    }
}

fn own_role(state: &Value, me: Uuid) -> Option<String> {
    participants(state)?
        .iter()
        .find(|p| p["user_id"] == json!(me.to_string()))
        .and_then(|p| p["role"].as_str().map(str::to_string))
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

/// The live-session WebSocket for supervisors: her own halaqah as its
/// teacher; her teacher's session as an observer (phase 5; was 403 in phase
/// 4); out of scope 404.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t_scope4_websocket_join() {
    let Some(f) = Fx::new().await else { return };
    let addr = serve(&f).await;
    let mut open = Vec::new();
    for (who, session, want, role) in [
        (S1, f.ls, 101, Some("teacher")),
        (St5, f.ls, 101, Some("student")),
        (A, f.ls, 101, Some("observer")),
        (S1, f.l2, 101, Some("observer")),
        (S2, f.l2, 404, None),
        (S2, f.ls, 404, None),
        (T1, f.l2, 403, None),
    ] {
        let (got, state, sock) = join(addr, session, f.token(who)).await;
        assert_eq!(got, want, "{who:?} WS join {session}");
        if let (Some(state), Some(role)) = (state.as_ref(), role) {
            assert_eq!(own_role(state, f.id(who)).as_deref(), Some(role), "{who:?}");
        }
        open.push(sock);
    }
}

/// T-STALE: a token issued while the user was a supervisor. After each role
/// change the next REST call and the next WebSocket join follow the new role
/// (both read it from the database), and the change closes her open
/// live-session sockets.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn t_stale_role_change_reaches_rest_and_websocket() {
    let Some(f) = Fx::new().await else { return };
    let addr = serve(&f).await;
    let (x, _) = insert_password_user(&f.pool, "supervisor", PW).await;
    supervise(&f.pool, f.t4, x).await;
    let token = token_for(&f.cfg, x, "supervisor");
    let rest = |path: String| {
        let token = token.clone();
        let f = &f;
        async move {
            f.req_token(Method::GET, &path, None, &token)
                .await
                .status
                .as_u16()
        }
    };
    // As a supervisor.
    assert_eq!(rest("/api/supervision/teachers".into()).await, 200);
    assert_eq!(rest(format!("/api/rooms/{}", f.r4)).await, 200);
    assert_eq!(join(addr, f.l2, token.clone()).await.0, 404);

    // → student (with `unassign`, she supervises T4), then enrolled in R2.
    let r = put_role(&f, x, json!({ "role": "student", "unassign": true })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    enrol(&f.pool, f.r2, x, "approved").await;
    assert_eq!(rest("/api/supervision/teachers".into()).await, 403);
    assert_eq!(rest(format!("/api/rooms/{}", f.r4)).await, 403);
    assert_eq!(rest(format!("/api/rooms/{}", f.r2)).await, 200);
    let (got, state, mut sock) = join(addr, f.l2, token.clone()).await;
    assert_eq!(got, 101);
    assert_eq!(
        own_role(state.as_ref().unwrap(), x).as_deref(),
        Some("student")
    );

    // → supervisor again: the change closes her open socket.
    let r = put_role(
        &f,
        x,
        json!({ "role": "supervisor", "drop_enrollments": true }),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    let closed = tokio::task::spawn_blocking(move || closed_by_server(&mut sock))
        .await
        .unwrap();
    assert!(closed, "the role change closes her live-session socket");
    assert_eq!(join(addr, f.l2, token.clone()).await.0, 404);
    assert_eq!(rest("/api/supervision/teachers".into()).await, 200);
    assert_eq!(rest(format!("/api/rooms/{}", f.r2)).await, 404);
}
