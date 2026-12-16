// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019 phase 1: the scope matrix (T-SCOPE, study section 11) for the three
//! roles that exist today. Written against `af-019-phase0` first and kept green
//! through the move to `backend/src/authz/`: phase 1 must not change any answer.
//!
//! Fixture: admin A; teachers T1, T2, T3, each with one private halaqah (R1, R2,
//! R3) and one student (St1, St2, St3); St1 is also approved in T3's R3 (the
//! shared student); St4 has a pending request in R1. Each halaqah has a past
//! completed session, an upcoming one and a weekly schedule; R1 also has a live
//! session. Records: St1 in R1 (graded by T1), St1 in R3 (T3), St1 with no
//! halaqah (T1), St2 in R2 (T2), St3 in R3 (T3), each with one annotation.
//!
//! Lists are compared by id. The admin and the students' halaqah list also see
//! rows that other tests leave in the shared test database, so those lists are
//! compared after keeping only this fixture's ids; every other list must be
//! exactly the expected one.
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use axum::http::Method;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use common::*;

const PW: &str = "long-enough-password";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    A,
    T1,
    T2,
    T3,
    St1,
    St2,
    St3,
    St4,
}
use Who::*;

const EVERYONE: [Who; 8] = [A, T1, T2, T3, St1, St2, St3, St4];

struct Fx {
    pool: PgPool,
    cfg: maqraa::config::AppConfig,
    app: axum::Router,
    a: Uuid,
    t1: Uuid,
    t2: Uuid,
    t3: Uuid,
    st1: Uuid,
    st2: Uuid,
    st3: Uuid,
    st4: Uuid,
    r1: Uuid,
    r2: Uuid,
    r3: Uuid,
    /// Completed sessions.
    s1: Uuid,
    s2: Uuid,
    s3: Uuid,
    /// Upcoming (scheduled) sessions.
    u1: Uuid,
    u2: Uuid,
    u3: Uuid,
    /// Live session in R1.
    l1: Uuid,
    sc1: Uuid,
    sc2: Uuid,
    sc3: Uuid,
    /// Records: student_room.
    rec_1_1: Uuid,
    rec_1_3: Uuid,
    rec_1_none: Uuid,
    rec_2_2: Uuid,
    rec_3_3: Uuid,
    ann_1_1: Uuid,
    ann_1_3: Uuid,
    ann_1_none: Uuid,
    ann_2_2: Uuid,
    ann_3_3: Uuid,
    link1: Uuid,
    link2: Uuid,
    link3: Uuid,
    /// St2's enrolment in R2 (for the cross-teacher enrolment writes).
    enr_2_2: Uuid,
    stroke1: Uuid,
    stroke3: Uuid,
}

impl Fx {
    async fn new() -> Option<Fx> {
        let pool = test_pool().await?;
        let cfg = default_config();
        let app = app(state(pool.clone(), cfg.clone()));
        let (a, _) = insert_password_user(&pool, "admin", PW).await;
        let (t1, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t2, _) = insert_password_user(&pool, "teacher", PW).await;
        let (t3, _) = insert_password_user(&pool, "teacher", PW).await;
        let (st1, _) = insert_password_user(&pool, "student", PW).await;
        let (st2, _) = insert_password_user(&pool, "student", PW).await;
        let (st3, _) = insert_password_user(&pool, "student", PW).await;
        let (st4, _) = insert_password_user(&pool, "student", PW).await;
        let r1 = room(&pool, t1, "Scope R1").await;
        let r2 = room(&pool, t2, "Scope R2").await;
        let r3 = room(&pool, t3, "Scope R3").await;
        enrol(&pool, r1, st1, "approved").await;
        let enr_2_2 = enrol(&pool, r2, st2, "approved").await;
        enrol(&pool, r3, st3, "approved").await;
        enrol(&pool, r3, st1, "approved").await;
        enrol(&pool, r1, st4, "pending").await;
        let s1 = session(&pool, r1, "completed", -48).await;
        let s2 = session(&pool, r2, "completed", -48).await;
        let s3 = session(&pool, r3, "completed", -48).await;
        let u1 = session(&pool, r1, "scheduled", 48).await;
        let u2 = session(&pool, r2, "scheduled", 48).await;
        let u3 = session(&pool, r3, "scheduled", 48).await;
        let l1 = session(&pool, r1, "in_progress", 0).await;
        let sc1 = schedule(&pool, r1).await;
        let sc2 = schedule(&pool, r2).await;
        let sc3 = schedule(&pool, r3).await;
        let rec_1_1 = recitation(&pool, st1, Some(r1), t1).await;
        let rec_1_3 = recitation(&pool, st1, Some(r3), t3).await;
        let rec_1_none = recitation(&pool, st1, None, t1).await;
        let rec_2_2 = recitation(&pool, st2, Some(r2), t2).await;
        let rec_3_3 = recitation(&pool, st3, Some(r3), t3).await;
        let ann_1_1 = annotation(&pool, rec_1_1).await;
        let ann_1_3 = annotation(&pool, rec_1_3).await;
        let ann_1_none = annotation(&pool, rec_1_none).await;
        let ann_2_2 = annotation(&pool, rec_2_2).await;
        let ann_3_3 = annotation(&pool, rec_3_3).await;
        let link1 = share_link(&pool, r1, t1).await;
        let link2 = share_link(&pool, r2, t2).await;
        let link3 = share_link(&pool, r3, t3).await;
        let stroke1 = stroke(&pool, s1, t1).await;
        let stroke3 = stroke(&pool, s3, t3).await;
        Some(Fx {
            pool,
            cfg,
            app,
            a,
            t1,
            t2,
            t3,
            st1,
            st2,
            st3,
            st4,
            r1,
            r2,
            r3,
            s1,
            s2,
            s3,
            u1,
            u2,
            u3,
            l1,
            sc1,
            sc2,
            sc3,
            rec_1_1,
            rec_1_3,
            rec_1_none,
            rec_2_2,
            rec_3_3,
            ann_1_1,
            ann_1_3,
            ann_1_none,
            ann_2_2,
            ann_3_3,
            link1,
            link2,
            link3,
            enr_2_2,
            stroke1,
            stroke3,
        })
    }

    fn id(&self, who: Who) -> Uuid {
        match who {
            A => self.a,
            T1 => self.t1,
            T2 => self.t2,
            T3 => self.t3,
            St1 => self.st1,
            St2 => self.st2,
            St3 => self.st3,
            St4 => self.st4,
        }
    }

    /// The token carries the role the account has; the server reads the role
    /// from the database anyway.
    fn token(&self, who: Who) -> String {
        let role = match who {
            A => "admin",
            T1 | T2 | T3 => "teacher",
            St1 | St2 | St3 | St4 => "student",
        };
        maqraa::auth::jwt::create_token(self.id(who), role, &self.cfg.jwt_secret).unwrap()
    }

    async fn req(&self, method: Method, uri: &str, body: Option<Value>, who: Who) -> Reply {
        let bearer = format!("Bearer {}", self.token(who));
        call(&self.app, method, uri, body, &[("authorization", &bearer)]).await
    }

    async fn get(&self, uri: &str, who: Who) -> Reply {
        self.req(Method::GET, uri, None, who).await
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

async fn share_link(pool: &PgPool, room: Uuid, by: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO share_links (token, target_type, target_id, created_by) VALUES ($1, 'halaqah', $2, $3) \
         RETURNING id",
    )
    .bind(format!("scope{}", Uuid::new_v4().simple()))
    .bind(room)
    .bind(by)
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

fn s(ids: &[Uuid]) -> Vec<String> {
    let mut v: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    v.sort();
    v
}

/// Ids under `key` in a JSON array, or in `items` of a page.
fn ids_of(v: &Value, key: &str) -> Vec<String> {
    let arr = v.get("items").unwrap_or(v);
    let mut out: Vec<String> = arr
        .as_array()
        .unwrap_or(&vec![])
        .iter()
        .filter_map(|x| x.get(key).and_then(Value::as_str).map(str::to_string))
        .collect();
    out.sort();
    out
}

/// Collects every mismatch so one run shows the whole table.
#[derive(Default)]
struct Failures(Vec<String>);

impl Failures {
    fn status(&mut self, who: Who, what: &str, got: &Reply, want: u16) {
        if got.status.as_u16() != want {
            self.0.push(format!(
                "{who:?} {what}: status {} (want {want}) {}",
                got.status, got.text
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

/// Status of single-object and per-halaqah endpoints, for every actor.
#[tokio::test]
#[rustfmt::skip]
async fn t_scope_single_object_status() {
    let Some(f) = Fx::new().await else { return };
    let mut fail = Failures::default();

    // (path, [A, T1, T2, T3, St1, St2, St3, St4])
    let table: Vec<(String, [u16; 8])> = vec![
        // Halaqah detail: other teachers 404 (phase 0, S2); students need a
        // pending or approved enrolment in a private halaqah.
        (format!("/api/rooms/{}", f.r1), [200, 200, 404, 404, 200, 403, 403, 200]),
        (format!("/api/rooms/{}", f.r2), [200, 404, 200, 404, 403, 200, 403, 403]),
        (format!("/api/rooms/{}", f.r3), [200, 404, 404, 200, 200, 403, 200, 403]),
        (format!("/api/rooms/{}/enrollments", f.r1), [200, 200, 403, 403, 403, 403, 403, 403]),
        (format!("/api/rooms/{}/enrollments", f.r3), [200, 403, 403, 200, 403, 403, 403, 403]),
        (format!("/api/rooms/{}/enrollments/pending", f.r1), [200, 200, 403, 403, 403, 403, 403, 403]),
        // Counts are open to every signed-in user (unchanged).
        (format!("/api/rooms/{}/enrollments/count", f.r2), [200; 8]),
        (format!("/api/rooms/{}/my-enrollment", f.r2), [200; 8]),
        (format!("/api/rooms/{}/sessions", f.r1), [200, 200, 403, 403, 200, 403, 403, 403]),
        (format!("/api/rooms/{}/sessions", f.r3), [200, 403, 403, 200, 200, 403, 200, 403]),
        (format!("/api/rooms/{}/schedules", f.r1), [200, 200, 403, 403, 200, 403, 403, 403]),
        (format!("/api/rooms/{}/schedules", f.r3), [200, 403, 403, 200, 200, 403, 200, 403]),
        (format!("/api/rooms/{}/student-memory", f.r1), [200, 200, 403, 403, 403, 403, 403, 403]),
        (format!("/api/sessions/{}", f.s1), [200, 200, 403, 403, 200, 403, 403, 403]),
        (format!("/api/sessions/{}", f.s3), [200, 403, 403, 200, 200, 403, 200, 403]),
        (format!("/api/sessions/{}/strokes", f.s1), [200, 200, 403, 403, 200, 403, 403, 403]),
        (format!("/api/sessions/{}/ics", f.s1), [200, 200, 403, 403, 200, 403, 403, 403]),
        (format!("/api/recitations/{}", f.rec_1_1), [200, 200, 403, 403, 200, 403, 403, 403]),
        (format!("/api/recitations/{}", f.rec_1_3), [200, 403, 403, 200, 200, 403, 403, 403]),
        (format!("/api/recitations/{}", f.rec_1_none), [200, 200, 403, 403, 200, 403, 403, 403]),
        (format!("/api/recitations/{}", f.rec_2_2), [200, 403, 200, 403, 403, 200, 403, 403]),
        // A student's records: the admin, her teachers, herself.
        (format!("/api/students/{}/recitations", f.st1), [200, 200, 403, 200, 200, 403, 403, 403]),
        (format!("/api/students/{}/recitations", f.st3), [200, 403, 403, 200, 403, 403, 200, 403]),
        (format!("/api/students/{}/recitations", f.st4), [200, 403, 403, 403, 403, 403, 403, 200]),
        (format!("/api/students/{}/progress", f.st1), [200, 200, 403, 200, 200, 403, 403, 403]),
        (format!("/api/students/{}/progress", f.st2), [200, 403, 200, 403, 403, 200, 403, 403]),
    ];
    for (path, want) in &table {
        for (who, code) in EVERYONE.iter().zip(want.iter()) {
            let r = f.get(path, *who).await;
            fail.status(*who, &format!("GET {path}"), &r, *code);
        }
    }

    // Live: the LiveKit token and the Meet join (Meet is off in tests, so a
    // permitted caller gets 409 not_meet_session). AF-019 phase 5: the admin
    // listens only while in the session's participant list, so without a
    // WebSocket her token answers 409 join_session_first (was 200).
    let body = json!({ "session_id": f.l1 });
    let want_token = [409, 200, 403, 403, 200, 403, 403, 403];
    for (who, code) in EVERYONE.iter().zip(want_token.iter()) {
        let r = f.req(Method::POST, "/api/livekit/token", Some(body.clone()), *who).await;
        fail.status(*who, "POST /api/livekit/token", &r, *code);
    }
    // AF-030: join-meet is gone (410 for everyone; joining is the join link).
    let want_meet = [410; 8];
    let path = format!("/api/sessions/{}/join-meet", f.s1);
    for (who, code) in EVERYONE.iter().zip(want_meet.iter()) {
        let r = f.req(Method::POST, &path, None, *who).await;
        fail.status(*who, &format!("POST {path}"), &r, *code);
    }
    fail.check();
}

/// What each actor gets back: exact ids for lists and nested lists.
#[tokio::test]
#[rustfmt::skip]
async fn t_scope_list_contents() {
    let Some(f) = Fx::new().await else { return };
    let mut fail = Failures::default();

    let rooms = [f.r1, f.r2, f.r3];
    let students = [f.st1, f.st2, f.st3, f.st4];
    let sessions = [f.s1, f.s2, f.s3, f.u1, f.u2, f.u3, f.l1];
    let recs = [f.rec_1_1, f.rec_1_3, f.rec_1_none, f.rec_2_2, f.rec_3_3];
    let anns = [f.ann_1_1, f.ann_1_3, f.ann_1_none, f.ann_2_2, f.ann_3_3];
    let links = [f.link1, f.link2, f.link3];
    let keep = |got: Vec<String>, universe: &[Uuid]| -> Vec<String> {
        let u = s(universe);
        got.into_iter().filter(|x| u.contains(x)).collect()
    };

    // Halaqat list. Students also see public halaqat of other tests: compare
    // within this fixture's halaqat.
    let want: [(Who, Vec<Uuid>, bool); 8] = [
        (A, vec![f.r1, f.r2, f.r3], false),
        (T1, vec![f.r1], true),
        (T2, vec![f.r2], true),
        (T3, vec![f.r3], true),
        (St1, vec![f.r1, f.r3], false),
        (St2, vec![f.r2], false),
        (St3, vec![f.r3], false),
        (St4, vec![f.r1], false),
    ];
    for (who, ids, exact) in &want {
        let r = f.get("/api/rooms?limit=100", *who).await;
        fail.status(*who, "GET /api/rooms", &r, 200);
        let got = ids_of(&r.json, "id");
        let got = if *exact { got } else { keep(got, &rooms) };
        fail.eq(*who, "GET /api/rooms ids", got, s(ids));
    }

    // Students list (S1): teachers get their own students only.
    let want: [(Who, u16, Vec<Uuid>); 8] = [
        (A, 200, vec![f.st1, f.st2, f.st3, f.st4]),
        (T1, 200, vec![f.st1]),
        (T2, 200, vec![f.st2]),
        (T3, 200, vec![f.st1, f.st3]),
        (St1, 403, vec![]),
        (St2, 403, vec![]),
        (St3, 403, vec![]),
        (St4, 403, vec![]),
    ];
    for (who, code, ids) in &want {
        let r = f.get("/api/students", *who).await;
        fail.status(*who, "GET /api/students", &r, *code);
        if *code == 200 {
            let got = ids_of(&r.json, "id");
            let got = if *who == A { keep(got, &students) } else { got };
            fail.eq(*who, "GET /api/students ids", got, s(ids));
        }
    }
    // Students not yet in R1 (admin's direct enrolment picker).
    let path = format!("/api/students?exclude_room_id={}", f.r1);
    for who in EVERYONE {
        let r = f.get(&path, who).await;
        fail.status(who, &format!("GET {path}"), &r, if who == A { 200 } else { 403 });
        if who == A {
            fail.eq(who, "exclude_room_id ids", keep(ids_of(&r.json, "id"), &students), s(&[f.st2, f.st3]));
        }
    }

    // Enrolments of a halaqah.
    let r = f.get(&format!("/api/rooms/{}/enrollments", f.r3), A).await;
    fail.eq(A, "R3 enrollments", ids_of(&r.json, "student_id"), s(&[f.st1, f.st3]));
    let r = f.get(&format!("/api/rooms/{}/enrollments", f.r3), T3).await;
    fail.eq(T3, "R3 enrollments", ids_of(&r.json, "student_id"), s(&[f.st1, f.st3]));
    let r = f.get(&format!("/api/rooms/{}/enrollments/pending", f.r1), T1).await;
    fail.eq(T1, "R1 pending", ids_of(&r.json, "student_id"), s(&[f.st4]));

    // Sessions list, upcoming, per halaqah.
    let want: [(Who, Vec<Uuid>); 8] = [
        (A, sessions.to_vec()),
        (T1, vec![f.s1, f.u1, f.l1]),
        (T2, vec![f.s2, f.u2]),
        (T3, vec![f.s3, f.u3]),
        (St1, vec![f.s1, f.u1, f.l1, f.s3, f.u3]),
        (St2, vec![f.s2, f.u2]),
        (St3, vec![f.s3, f.u3]),
        (St4, vec![]),
    ];
    for (who, ids) in &want {
        // The admin's list is the whole platform, oldest first: read it one
        // fixture halaqah at a time so the page holds this fixture's rows.
        let got = if *who == A {
            let mut all = Vec::new();
            for room in rooms {
                let r = f.get(&format!("/api/sessions?limit=100&room_id={room}"), *who).await;
                fail.status(*who, "GET /api/sessions?room_id", &r, 200);
                all.extend(ids_of(&r.json, "id"));
            }
            all.sort();
            keep(all, &sessions)
        } else {
            let r = f.get("/api/sessions?limit=100", *who).await;
            fail.status(*who, "GET /api/sessions", &r, 200);
            fail.eq(*who, "GET /api/sessions total", r.json["total"].as_i64(), Some(ids.len() as i64));
            ids_of(&r.json, "id")
        };
        fail.eq(*who, "GET /api/sessions ids", got, s(ids));
    }
    let want: [(Who, Vec<Uuid>); 7] = [
        (T1, vec![f.u1]),
        (T2, vec![f.u2]),
        (T3, vec![f.u3]),
        (St1, vec![f.u1, f.u3]),
        (St2, vec![f.u2]),
        (St3, vec![f.u3]),
        (St4, vec![]),
    ];
    for (who, ids) in &want {
        let r = f.get("/api/sessions/upcoming", *who).await;
        fail.status(*who, "GET /api/sessions/upcoming", &r, 200);
        fail.eq(*who, "upcoming ids", ids_of(&r.json, "id"), s(ids));
    }
    for (who, ids) in [(A, vec![f.s3, f.u3]), (T3, vec![f.s3, f.u3]), (St1, vec![f.s3, f.u3])] {
        let r = f.get(&format!("/api/rooms/{}/sessions", f.r3), who).await;
        fail.eq(who, "R3 sessions", ids_of(&r.json, "id"), s(&ids));
    }
    for (who, ids) in [(A, vec![f.sc1]), (T1, vec![f.sc1]), (St1, vec![f.sc1])] {
        let r = f.get(&format!("/api/rooms/{}/schedules", f.r1), who).await;
        fail.eq(who, "R1 schedules", ids_of(&r.json, "id"), s(&ids));
    }

    // Attendance (S12): a student gets her own row only.
    let want: [(Who, Vec<Uuid>); 4] = [
        (A, vec![f.st1, f.st3]),
        (T3, vec![f.st1, f.st3]),
        (St1, vec![f.st1]),
        (St3, vec![f.st3]),
    ];
    for (who, ids) in &want {
        let r = f.get(&format!("/api/sessions/{}", f.s3), *who).await;
        fail.eq(*who, "S3 attendance", ids_of(&r.json["attendance"], "student_id"), s(ids));
    }
    for (who, ids) in [(A, vec![f.stroke1]), (T1, vec![f.stroke1]), (St1, vec![f.stroke1])] {
        let r = f.get(&format!("/api/sessions/{}/strokes", f.s1), who).await;
        fail.eq(who, "S1 strokes", ids_of(&r.json, "id"), s(&ids));
    }
    let r = f.get(&format!("/api/sessions/{}/strokes", f.s3), St1).await;
    fail.eq(St1, "S3 strokes", ids_of(&r.json, "id"), s(&[f.stroke3]));

    // Recitation feed: teachers see what they graded, in active halaqat.
    let want: [(Who, Vec<Uuid>); 8] = [
        (A, vec![f.rec_1_1, f.rec_1_3, f.rec_2_2, f.rec_3_3]),
        (T1, vec![f.rec_1_1]),
        (T2, vec![f.rec_2_2]),
        (T3, vec![f.rec_1_3, f.rec_3_3]),
        (St1, vec![f.rec_1_1, f.rec_1_3]),
        (St2, vec![f.rec_2_2]),
        (St3, vec![f.rec_3_3]),
        (St4, vec![]),
    ];
    for (who, ids) in &want {
        let r = f.get("/api/recitations?limit=100", *who).await;
        fail.status(*who, "GET /api/recitations", &r, 200);
        let got = ids_of(&r.json, "id");
        let got = if *who == A { keep(got, &recs) } else { got };
        fail.eq(*who, "GET /api/recitations ids", got, s(ids));
    }
    let r = f.get(&format!("/api/recitations?student_id={}", f.st2), St1).await;
    fail.status(St1, "recitations of another student", &r, 403);

    // A student's records (S4): a teacher sees those of her own halaqat and
    // those without a halaqah that she graded.
    let want: [(Who, Vec<Uuid>); 4] = [
        (A, vec![f.rec_1_1, f.rec_1_3, f.rec_1_none]),
        (T1, vec![f.rec_1_1, f.rec_1_none]),
        (T3, vec![f.rec_1_3]),
        (St1, vec![f.rec_1_1, f.rec_1_3, f.rec_1_none]),
    ];
    for (who, ids) in &want {
        let r = f.get(&format!("/api/students/{}/recitations", f.st1), *who).await;
        fail.eq(*who, "St1 records", ids_of(&r.json, "id"), s(ids));
        let r = f.get(&format!("/api/students/{}/progress", f.st1), *who).await;
        fail.eq(*who, "St1 progress total", r.json["total_recitations"].as_i64(), Some(ids.len() as i64));
    }

    // Annotations follow the recitation feed rule (the grader), with no
    // halaqah filter.
    let want: [(Who, Vec<Uuid>); 8] = [
        (A, anns.to_vec()),
        (T1, vec![f.ann_1_1, f.ann_1_none]),
        (T2, vec![f.ann_2_2]),
        (T3, vec![f.ann_1_3, f.ann_3_3]),
        (St1, vec![f.ann_1_1, f.ann_1_3, f.ann_1_none]),
        (St2, vec![f.ann_2_2]),
        (St3, vec![f.ann_3_3]),
        (St4, vec![]),
    ];
    for (who, ids) in &want {
        let r = f.get("/api/error-annotations", *who).await;
        fail.status(*who, "GET /api/error-annotations", &r, 200);
        let got = ids_of(&r.json, "id");
        let got = if *who == A { keep(got, &anns) } else { got };
        fail.eq(*who, "annotations ids", got, s(ids));
        if *who != A {
            let r = f.get("/api/error-annotations/summary", *who).await;
            fail.eq(*who, "annotation summary", r.json["total_errors"].as_i64(), Some(ids.len() as i64));
        }
    }
    let path = format!("/api/error-annotations?recitation_id={}", f.rec_1_3);
    for (who, ids) in [(A, vec![f.ann_1_3]), (T1, vec![]), (T3, vec![f.ann_1_3]), (St1, vec![f.ann_1_3]), (St2, vec![])] {
        let r = f.get(&path, who).await;
        fail.eq(who, "annotations of rec_1_3", ids_of(&r.json, "id"), s(&ids));
    }

    // Invitation links: each sees the links she created.
    for (who, ids) in [(A, vec![]), (T1, vec![f.link1]), (T2, vec![f.link2]), (T3, vec![f.link3]), (St1, vec![])] {
        let r = f.get("/api/share-links", who).await;
        fail.status(who, "GET /api/share-links", &r, 200);
        fail.eq(who, "share links", keep(ids_of(&r.json, "id"), &links), s(&ids));
    }

    // Figures.
    for (who, total, pending) in [(T1, 1, 1), (T2, 1, 0), (T3, 1, 0)] {
        let r = f.get("/api/rooms/stats", who).await;
        fail.eq(who, "rooms/stats total", r.json["total"].as_i64(), Some(total));
        fail.eq(who, "rooms/stats pending", r.json["pending_count_total"].as_i64(), Some(pending));
    }
    for (who, total) in [(T1, 3), (T2, 2), (T3, 2), (St1, 5), (St2, 2), (St4, 0)] {
        let r = f.get("/api/sessions/stats", who).await;
        fail.eq(who, "sessions/stats total", r.json["total"].as_i64(), Some(total));
    }
    for (who, total) in [(T1, 1), (T2, 1), (T3, 2), (St1, 3), (St2, 1), (St3, 1), (St4, 0)] {
        let r = f.get("/api/recitations/stats", who).await;
        fail.eq(who, "recitations/stats total", r.json["total"].as_i64(), Some(total));
    }
    fail.check();
}

/// Role-level gates (no halaqah involved).
#[tokio::test]
#[rustfmt::skip]
async fn t_scope_role_gates() {
    let Some(f) = Fx::new().await else { return };
    let mut fail = Failures::default();
    // (path, [admin, teacher, student])
    let table: Vec<(String, [u16; 3])> = vec![
        ("/api/users".into(), [200, 403, 403]),
        ("/api/users/stats".into(), [200, 403, 403]),
        (format!("/api/users/{}", f.st1), [200, 403, 403]),
        (format!("/api/users/{}/notifications", f.st1), [200, 403, 403]),
        ("/api/teachers".into(), [200, 403, 403]),
        ("/api/admin/dashboard".into(), [200, 403, 403]),
        ("/api/admin/funnel".into(), [200, 403, 403]),
        ("/api/admin/settings".into(), [200, 403, 403]),
        ("/api/admin/google".into(), [200, 403, 403]),
        ("/api/google/calendar/status".into(), [200, 200, 403]),
        ("/api/students".into(), [200, 200, 403]),
        ("/api/share-links?target_type=instance".into(), [200, 403, 403]),
        ("/api/rooms/stats".into(), [200, 200, 200]),
        ("/api/sessions/stats".into(), [200, 200, 200]),
        ("/api/recitations/stats".into(), [200, 200, 200]),
        ("/api/sessions/live-public".into(), [200, 200, 200]),
        ("/api/me/whats-new".into(), [200, 200, 200]),
        ("/api/auth/me".into(), [200, 200, 200]),
    ];
    for (path, want) in &table {
        for (who, code) in [A, T1, St1].iter().zip(want.iter()) {
            let r = f.get(path, *who).await;
            fail.status(*who, &format!("GET {path}"), &r, *code);
        }
    }
    fail.check();
}

/// Writes outside one's scope are refused with today's codes (and change
/// nothing, so this test leaves the fixture as it was).
#[tokio::test]
#[rustfmt::skip]
async fn t_scope_refused_writes() {
    let Some(f) = Fx::new().await else { return };
    let mut fail = Failures::default();
    let soon = (chrono::Utc::now() + chrono::Duration::days(3)).to_rfc3339();
    let rec_body = |student: Uuid, room: Uuid| {
        json!({ "student_id": student, "room_id": room, "surah": 1, "ayah_start": 1, "ayah_end": 3 })
    };
    let ann_body = |rec: Uuid| {
        json!({ "recitation_id": rec, "surah": 2, "ayah": 1, "error_severity": "jali", "error_category": "harf" })
    };

    let cases: Vec<(Who, Method, String, Option<Value>, u16)> = vec![
        // Halaqat.
        (T1, Method::PUT, format!("/api/rooms/{}", f.r2), Some(json!({ "name": "x" })), 403),
        (St2, Method::PUT, format!("/api/rooms/{}", f.r2), Some(json!({ "name": "x" })), 403),
        (T1, Method::DELETE, format!("/api/rooms/{}", f.r2), None, 403),
        (St2, Method::DELETE, format!("/api/rooms/{}", f.r2), None, 403),
        (T1, Method::DELETE, format!("/api/rooms/{}/permanent", f.r2), None, 403),
        (T2, Method::DELETE, format!("/api/rooms/{}/permanent", f.r2), None, 403),
        (T1, Method::PUT, format!("/api/rooms/{}/setup-complete", f.r2), None, 403),
        (T1, Method::PUT, format!("/api/rooms/{}/venue", f.r2), Some(json!({ "venue": "livekit" })), 403),
        (T1, Method::PUT, format!("/api/admin/rooms/{}/website-listing", f.r1), Some(json!({ "website_listed": true })), 403),
        (St1, Method::POST, "/api/rooms".into(), Some(json!({ "name": "x" })), 403),
        (T1, Method::GET, format!("/api/rooms/{}/student-memory", f.r2), None, 403),
        // Enrolment.
        (T2, Method::POST, format!("/api/rooms/{}/enrollments", f.r2), Some(json!({ "student_id": f.st3 })), 403),
        (T1, Method::PUT, format!("/api/rooms/{}/enrollments/{}/approve", f.r2, f.enr_2_2), None, 403),
        (T1, Method::PUT, format!("/api/rooms/{}/enrollments/{}/reject", f.r2, f.enr_2_2), None, 403),
        (T1, Method::DELETE, format!("/api/rooms/{}/enrollments/{}", f.r2, f.enr_2_2), None, 403),
        (St2, Method::DELETE, format!("/api/rooms/{}/enrollments/{}", f.r2, f.enr_2_2), None, 403),
        (T1, Method::POST, format!("/api/rooms/{}/join", f.r2), None, 403),
        // Invitations.
        (T1, Method::POST, format!("/api/rooms/{}/invites", f.r2), Some(json!({ "emails": ["a@example.com"] })), 403),
        (St2, Method::POST, format!("/api/rooms/{}/invites", f.r2), Some(json!({ "emails": ["a@example.com"] })), 403),
        (T1, Method::POST, "/api/share-links".into(), Some(json!({ "target_type": "halaqah", "target_id": f.r2 })), 403),
        (T1, Method::POST, "/api/share-links".into(), Some(json!({ "target_type": "session", "target_id": f.s2 })), 403),
        (T1, Method::POST, "/api/share-links".into(), Some(json!({ "target_type": "instance" })), 403),
        (T1, Method::DELETE, format!("/api/share-links/{}", f.link2), None, 403),
        (St1, Method::DELETE, format!("/api/share-links/{}", f.link1), None, 403),
        // Sessions and schedules.
        (T1, Method::POST, "/api/sessions".into(), Some(json!({ "room_id": f.r2, "scheduled_at": soon })), 403),
        (St1, Method::POST, "/api/sessions".into(), Some(json!({ "room_id": f.r1, "scheduled_at": soon })), 403),
        (St1, Method::POST, "/api/sessions".into(), Some(json!({ "scheduled_at": soon })), 400),
        (A, Method::POST, "/api/sessions".into(), Some(json!({ "scheduled_at": soon })), 400),
        (T1, Method::PUT, format!("/api/sessions/{}", f.u2), Some(json!({ "title": "x" })), 403),
        (St2, Method::PUT, format!("/api/sessions/{}", f.u2), Some(json!({ "title": "x" })), 403),
        (T1, Method::DELETE, format!("/api/sessions/{}", f.u2), None, 403),
        (T1, Method::PUT, format!("/api/sessions/{}/attendance", f.s2), Some(json!({ "attendance": [] })), 403),
        (St2, Method::PUT, format!("/api/sessions/{}/attendance", f.s2), Some(json!({ "attendance": [] })), 403),
        (T1, Method::PUT, format!("/api/sessions/{}/venue", f.u2), Some(json!({ "venue": null })), 403),
        (T1, Method::PUT, format!("/api/sessions/{}/plans/reorder", f.s2), Some(json!({ "plan_ids": [] })), 403),
        (T2, Method::POST, "/api/sessions/instant".into(), Some(json!({ "room_id": f.r1 })), 403),
        (St1, Method::POST, "/api/sessions/instant".into(), Some(json!({})), 403),
        (T1, Method::POST, "/api/schedules".into(), Some(json!({ "room_id": f.r2, "day_of_week": 1, "start_time_minutes": 600 })), 403),
        (T1, Method::PUT, format!("/api/schedules/{}", f.sc2), Some(json!({ "title": "x" })), 403),
        (T1, Method::DELETE, format!("/api/schedules/{}", f.sc2), None, 403),
        (St2, Method::DELETE, format!("/api/schedules/{}", f.sc2), None, 403),
        // Records (S3).
        (T1, Method::POST, "/api/recitations".into(), Some(rec_body(f.st2, f.r2)), 403),
        (T1, Method::POST, "/api/recitations".into(), Some(rec_body(f.st1, f.r3)), 403),
        (T1, Method::POST, "/api/recitations".into(), Some(rec_body(f.st4, f.r1)), 403),
        (St1, Method::POST, "/api/recitations".into(), Some(rec_body(f.st1, f.r1)), 403),
        (T1, Method::PUT, format!("/api/recitations/{}", f.rec_2_2), Some(json!({})), 403),
        (T1, Method::PUT, format!("/api/recitations/{}", f.rec_1_3), Some(json!({})), 403),
        (St1, Method::PUT, format!("/api/recitations/{}", f.rec_1_1), Some(json!({})), 403),
        (T1, Method::DELETE, format!("/api/recitations/{}", f.rec_2_2), None, 403),
        (T1, Method::POST, "/api/error-annotations".into(), Some(ann_body(f.rec_2_2)), 403),
        (St1, Method::POST, "/api/error-annotations".into(), Some(ann_body(f.rec_1_1)), 403),
        (T1, Method::DELETE, format!("/api/error-annotations/{}", f.ann_2_2), None, 403),
        (St1, Method::DELETE, format!("/api/error-annotations/{}", f.ann_1_1), None, 403),
        // Accounts and admin.
        (T1, Method::PUT, format!("/api/users/{}", f.st1), Some(json!({ "name": "x" })), 403),
        (T1, Method::DELETE, format!("/api/users/{}", f.st1), None, 403),
        (T1, Method::POST, format!("/api/users/{}/send-session-guide", f.t2), None, 403),
        (T1, Method::PUT, "/api/admin/settings".into(), Some(json!({})), 403),
        (St1, Method::POST, "/api/google/calendar/connect".into(), Some(json!({ "code": "x" })), 403),
    ];
    for (who, method, path, body, code) in cases {
        let r = f.req(method.clone(), &path, body, who).await;
        fail.status(who, &format!("{method} {path}"), &r, code);
    }

    // Nothing changed.
    let name: String = sqlx::query_scalar("SELECT name FROM rooms WHERE id = $1").bind(f.r2).fetch_one(&f.pool).await.unwrap();
    fail.eq(T1, "R2 name after refused writes", name.as_str(), "Scope R2");
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM recitations WHERE student_id = ANY($1)")
        .bind(vec![f.st1, f.st2, f.st3, f.st4])
        .fetch_one(&f.pool)
        .await
        .unwrap();
    fail.eq(T1, "records after refused writes", n, 5);
    fail.check();
}

/// The owner and the admin still pass the same checks.
#[tokio::test]
#[rustfmt::skip]
async fn t_scope_owner_and_admin_writes() {
    let Some(f) = Fx::new().await else { return };
    let mut fail = Failures::default();
    let soon = (chrono::Utc::now() + chrono::Duration::days(3)).to_rfc3339();
    let cases: Vec<(Who, Method, String, Option<Value>, u16)> = vec![
        (T1, Method::PUT, format!("/api/rooms/{}", f.r1), Some(json!({ "name": "Scope R1" })), 200),
        (A, Method::PUT, format!("/api/rooms/{}", f.r2), Some(json!({ "name": "Scope R2" })), 200),
        (T1, Method::GET, format!("/api/rooms/{}/student-memory", f.r1), None, 200),
        (T1, Method::POST, "/api/schedules".into(), Some(json!({ "room_id": f.r1, "day_of_week": 1, "start_time_minutes": 600 })), 201),
        (A, Method::POST, "/api/schedules".into(), Some(json!({ "room_id": f.r2, "day_of_week": 1, "start_time_minutes": 600 })), 201),
        (T1, Method::PUT, format!("/api/schedules/{}", f.sc1), Some(json!({ "title": "x" })), 200),
        (A, Method::PUT, format!("/api/schedules/{}", f.sc3), Some(json!({ "title": "x" })), 200),
        (T1, Method::POST, "/api/sessions".into(), Some(json!({ "room_id": f.r1, "scheduled_at": soon })), 201),
        (T1, Method::PUT, format!("/api/sessions/{}", f.u1), Some(json!({ "title": "x" })), 200),
        (A, Method::PUT, format!("/api/sessions/{}", f.u2), Some(json!({ "title": "x" })), 200),
        (T1, Method::PUT, format!("/api/sessions/{}/attendance", f.s1), Some(json!({ "attendance": [] })), 200),
        (A, Method::PUT, format!("/api/sessions/{}/attendance", f.s2), Some(json!({ "attendance": [] })), 200),
        (T1, Method::POST, "/api/recitations".into(),
            Some(json!({ "student_id": f.st1, "room_id": f.r1, "surah": 1, "ayah_start": 1, "ayah_end": 3 })), 201),
        (A, Method::POST, "/api/recitations".into(),
            Some(json!({ "student_id": f.st2, "room_id": f.r3, "surah": 1, "ayah_start": 1, "ayah_end": 3 })), 201),
        (T1, Method::PUT, format!("/api/recitations/{}", f.rec_1_1), Some(json!({ "teacher_notes": "ok" })), 200),
        (A, Method::PUT, format!("/api/recitations/{}", f.rec_2_2), Some(json!({ "teacher_notes": "ok" })), 200),
        (T3, Method::POST, "/api/error-annotations".into(),
            Some(json!({ "recitation_id": f.rec_1_3, "surah": 2, "ayah": 1, "error_severity": "khafi", "error_category": "madd" })), 201),
        (T1, Method::POST, "/api/share-links".into(), Some(json!({ "target_type": "halaqah", "target_id": f.r1 })), 201),
        (A, Method::POST, "/api/share-links".into(), Some(json!({ "target_type": "invite", "target_id": f.r3 })), 201),
        (A, Method::DELETE, format!("/api/share-links/{}", f.link2), None, 200),
        (T1, Method::GET, format!("/api/rooms/{}/enrollments/pending", f.r1), None, 200),
        (A, Method::PUT, format!("/api/admin/rooms/{}/website-listing", f.r3), Some(json!({ "website_listed": false })), 200),
        (T2, Method::DELETE, format!("/api/error-annotations/{}", f.ann_2_2), None, 204),
        (T2, Method::DELETE, format!("/api/recitations/{}", f.rec_2_2), None, 204),
    ];
    for (who, method, path, body, code) in cases {
        let r = f.req(method.clone(), &path, body, who).await;
        fail.status(who, &format!("{method} {path}"), &r, code);
    }

    // A teacher creates a halaqah for herself: a teacher_id in the body is ignored.
    let r = f.req(Method::POST, "/api/rooms", Some(json!({ "name": "Own", "teacher_id": f.t2 })), T1).await;
    fail.status(T1, "POST /api/rooms with another teacher_id", &r, 200);
    fail.eq(T1, "new halaqah teacher", r.json["teacher_id"].as_str().map(str::to_string), Some(f.t1.to_string()));
    let r = f.req(Method::POST, "/api/rooms", Some(json!({ "name": "For T2", "teacher_id": f.t2 })), A).await;
    fail.status(A, "POST /api/rooms for T2", &r, 200);
    fail.eq(A, "admin's halaqah teacher", r.json["teacher_id"].as_str().map(str::to_string), Some(f.t2.to_string()));
    let r = f.req(Method::POST, "/api/rooms", Some(json!({ "name": "No teacher" })), A).await;
    fail.status(A, "POST /api/rooms without teacher_id", &r, 400);
    let r = f.req(Method::POST, "/api/rooms", Some(json!({ "name": "To a student", "teacher_id": f.st1 })), A).await;
    fail.status(A, "POST /api/rooms for a student", &r, 400);
    fail.check();
}

/// AF-019 phase 1, the one API addition: `permissions` on the user object of
/// `GET /api/auth/me` and of the sign-in answers (snake_case names).
#[tokio::test]
#[rustfmt::skip]
async fn t_scope_me_lists_permissions() {
    let Some(f) = Fx::new().await else { return };
    // The lists below are the switches' defaults: other suites that share the
    // test database may leave a role switch changed.
    sqlx::query("DELETE FROM app_settings WHERE starts_with(key, 'role.')")
        .execute(&f.pool)
        .await
        .unwrap();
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
    let owned = |v: &[&str]| -> Vec<String> {
        let mut out: Vec<String> = v.iter().map(|x| x.to_string()).collect();
        out.sort();
        out
    };
    let admin = owned(&[
        "scope_all", "users_manage", "admin_dashboard", "app_settings", "google_admin", "website_listing",
        "calendar_connect", "meet_connect", "room_create", "room_assign_teacher", "room_edit", "room_make_public",
        "room_archive", "room_purge", "enrollments_view", "enrollments_manage", "enroll_direct",
        "students_list", "invite", "instance_links", "share_links_all", "sessions_manage",
        "session_instant", "attendance_edit", "session_run", "live_observe", "records_write",
        // AF-019 phase 4: the supervision screens.
        "supervision_view",
        // AF-019 phase 5: organising her teachers' halaqat, moving students.
        "supervision_manage", "enrollment_move",
        // AF-018: certificates.
        "certificate_templates", "certificates_issue", "certificates_all",
        // AF-047: handing a certificate over to its student.
        "certificates_release",
        // AF-024: confirming a student's university e-mail by hand.
        "university_email_verify_manual",
        // AF-024 phase B: courses, series, places, titles.
        "courses_manage", "series_manage", "series_add_for_teacher", "series_capacity_edit",
        "places_manage", "session_titles", "series_place_change",
        // AF-024 phase D: attendance in place of an أميرة.
        "attendance_supervise",
        // AF-024 phase E: deciding change requests.
        "change_request_decide",
        // AF-007 (AF-027): recording any session.
        "recordings_manage",
        // AF-031: platform staff, deleting any account, operations settings.
        "staff_manage", "users_delete_any", "operations_settings",
    ]);
    let teacher = owned(&[
        "calendar_connect", "meet_connect", "room_create", "room_edit", "room_make_public", "room_archive",
        "enrollments_view", "enrollments_manage", "students_list", "invite", "sessions_manage",
        "session_instant", "session_auto_room", "attendance_edit", "session_run", "records_write",
        // AF-018 issued in her own halaqat; AF-047: only behind
        // `teacher_issue_certificates`, off by default.
        // AF-024 phase B: her own series, their titles and (switch on) place.
        "series_manage", "session_titles", "series_place_change",
        // AF-024 phase E: asking her مشرفة to move or cancel a حلقة.
        "change_request_create",
        // AF-007 (AF-027): recording her own sessions.
        "recordings_manage",
    ]);
    let student = owned(&["room_join"]);
    for (who, want) in [(A, &admin), (T1, &teacher), (St1, &student)] {
        let r = f.get("/api/auth/me", who).await;
        assert_eq!(r.status.as_u16(), 200, "{who:?} {}", r.text);
        assert_eq!(&names(&r.json["permissions"]), want, "{who:?}");
        // The other keys are unchanged.
        assert_eq!(r.json["id"], json!(f.id(who).to_string()));
    }

    // Password sign-in (admins): the user object carries the same list.
    let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(f.a)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let r = post(&f.app, "/api/auth/login", json!({ "email": email, "password": PW }), "203.0.113.91").await;
    assert_eq!(r.status.as_u16(), 200, "{}", r.text);
    assert_eq!(names(&r.json["user"]["permissions"]), admin);
}

// ------------------------------------------------------------ WebSocket join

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

/// The live-session WebSocket: owner as teacher, admin as observer, approved
/// student as student; everyone else 403.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[rustfmt::skip]
async fn t_scope_websocket_join() {
    let Some(f) = Fx::new().await else { return };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = maqraa::api::router::build_router(state(f.pool.clone(), f.cfg.clone()));
    tokio::spawn(async move {
        axum::serve(listener, router.into_make_service_with_connect_info::<std::net::SocketAddr>())
            .await
            .unwrap();
    });
    let mut fail = Failures::default();
    let want: [(Who, u16, Option<&str>); 8] = [
        (A, 101, Some("observer")),
        (T1, 101, Some("teacher")),
        (T2, 403, None),
        (T3, 403, None),
        (St1, 101, Some("student")),
        (St2, 403, None),
        (St3, 403, None),
        (St4, 403, None),
    ];
    let mut open = Vec::new();
    for (who, code, role) in want {
        let token = f.token(who);
        let l1 = f.l1;
        let (got, state, sock) = tokio::task::spawn_blocking(move || ws_join(addr, l1, &token)).await.unwrap();
        if got != code {
            fail.0.push(format!("{who:?} WS join: {got} (want {code})"));
        }
        if let (Some(state), Some(role)) = (state.as_ref(), role) {
            fail.eq(who, "WS participant role", own_role(state, f.id(who)).as_deref(), Some(role));
        }
        open.push(sock);
    }
    // A completed session cannot be joined, even by its teacher.
    let token = f.token(T1);
    let s1 = f.s1;
    let (got, _, _sock) = tokio::task::spawn_blocking(move || ws_join(addr, s1, &token)).await.unwrap();
    if got != 403 {
        fail.0.push(format!("T1 WS join of a completed session: {got} (want 403)"));
    }
    drop(open);
    fail.check();
}
