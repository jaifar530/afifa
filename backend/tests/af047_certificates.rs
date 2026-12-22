// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-047: issuing certificates as a role permission, and «التسليم» (hand-over), so a student
//! sees a certificate only once it is handed over (plan `AF-047-certificate-permission.md`,
//! section 7, cases 1 to 12).
//!
//! The role switches and the count of waiting certificate e-mails are one set for the whole
//! database, while the tests of a binary run in parallel. So every test here runs under
//! [`with_switches`]: one at a time, every switch at its default before and after.
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod af018;
mod common;

use af018::*;
use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

fn today() -> chrono::NaiveDate {
    chrono::Utc::now()
        .with_timezone(&chrono_tz::Asia::Muscat)
        .date_naive()
}

/// An issue body (forced, so a test may issue the same certificate again); `extra` is merged in.
fn body(template: Uuid, room: Option<Uuid>, students: &[Uuid], extra: Value) -> Value {
    let d = today();
    let (y, m, dd) = maqraa::certificates::hijri::gregorian_to_hijri(d);
    let mut b = json!({
        "template_id": template,
        "room_id": room,
        "issued_on": d,
        "hijri": { "y": y, "m": m, "d": dd },
        "achievement": "حفظ جزء عمّ",
        "students": students.iter().map(|s| json!({ "id": s })).collect::<Vec<_>>(),
        "force": true,
    });
    for (k, v) in extra.as_object().unwrap() {
        b[k] = v.clone();
    }
    b
}

/// Issues to `students` as `by`; the new certificates' ids, in the answer's order.
async fn issue(
    f: &Fx,
    template: Uuid,
    room: Option<Uuid>,
    students: &[Uuid],
    by: Who,
    extra: Value,
) -> Vec<Uuid> {
    let r = f
        .post("/api/certificates", body(template, room, students, extra), by)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{by:?}: {}", r.text);
    r.json
        .as_array()
        .unwrap()
        .iter()
        .map(|c| uuid(&c["id"]))
        .collect()
}

async fn release(f: &Fx, b: Value, who: Who) -> common::Reply {
    f.post("/api/certificates/release", b, who).await
}

/// `(handed over, released_by)` of one certificate.
async fn hand_over_state(f: &Fx, id: Uuid) -> (bool, Option<Uuid>) {
    sqlx::query_as("SELECT released_at IS NOT NULL, released_by FROM certificates WHERE id = $1")
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap()
}

async fn count_certificates(f: &Fx, students: &[Uuid]) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM certificates WHERE student_id = ANY($1)")
        .bind(students)
        .fetch_one(&f.pool)
        .await
        .unwrap()
}

/// `certificate_issued` e-mails queued for these students.
async fn mails(f: &Fx, students: &[Uuid]) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE template_key = 'certificate_issued' \
         AND recipient_user_id = ANY($1)",
    )
    .bind(students)
    .fetch_one(&f.pool)
    .await
    .unwrap()
}

/// `certificate_released` in-app notices of these students.
async fn notices(f: &Fx, students: &[Uuid]) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM in_app_notifications WHERE kind = 'certificate_released' \
         AND user_id = ANY($1)",
    )
    .bind(students)
    .fetch_one(&f.pool)
    .await
    .unwrap()
}

/// No worker sends mail in the tests: certificate e-mails of earlier runs still wait in the
/// shared database. A test that counts them marks the old ones sent first.
async fn clear_mail_backlog(f: &Fx) {
    sqlx::query(
        "UPDATE notifications SET status = 'sent', sent_at = now() \
         WHERE template_key = 'certificate_issued' AND status IN ('queued', 'sending')",
    )
    .execute(&f.pool)
    .await
    .unwrap();
}

fn mail_on() -> maqraa::config::AppConfig {
    let mut cfg = common::default_config();
    cfg.notifications_enabled = true;
    cfg
}

/// `n` more students with four-part names and no halaqah.
async fn students(f: &Fx, n: usize) -> Vec<Uuid> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, name, email, password_hash, role) \
             VALUES ($1, 'طالبة', $2, 'x', 'student'::user_role)",
        )
        .bind(id)
        .bind(common::unique_email("af047"))
        .execute(&f.pool)
        .await
        .unwrap();
        set_name(&f.pool, id, &format!("طالبة{i}"), &f.tag).await;
        out.push(id);
    }
    out
}

/// A مشرفة المنصة: her id and her `authorization` header.
async fn staff(f: &Fx) -> (Uuid, String) {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, name, email, password_hash, role) \
         VALUES ($1, 'مشرفة المنصة', $2, 'x', 'platform_staff'::user_role)",
    )
    .bind(id)
    .bind(common::unique_email("af047-staff"))
    .execute(&f.pool)
    .await
    .unwrap();
    let token = maqraa::auth::jwt::create_token(id, "platform_staff", &f.cfg.jwt_secret).unwrap();
    (id, format!("Bearer {token}"))
}

async fn as_bearer(
    f: &Fx,
    bearer: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> common::Reply {
    common::call(
        &f.app,
        method,
        uri,
        body,
        &[("authorization", bearer), ("x-real-ip", "10.47.0.2")],
    )
    .await
}

async fn permissions(f: &Fx, who: Who) -> Vec<String> {
    let r = f.get("/api/auth/me", who).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    r.json["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_string())
        .collect()
}

fn has(list: &[String], name: &str) -> bool {
    list.iter().any(|p| p == name)
}

/// Makes `room` a series of a new مقرر; the مقرر's id.
async fn in_a_course(f: &Fx, room: Uuid) -> Uuid {
    let course: Uuid = sqlx::query_scalar(
        "INSERT INTO courses (name_ar, academic_year, timezone, registration_opens_at, registration_closes_at, \
         teaching_starts_on, teaching_ends_on, published_at) \
         VALUES ('مقرر الشهادات', '2029/2030', 'Asia/Muscat', '2029-12-01T04:00:00Z', '2029-12-20T04:00:00Z', \
         '2030-01-05', '2030-06-27', NOW()) RETURNING id",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE rooms SET course_id = $2, series_state = 'confirmed', series_weekday = 0, \
         series_start_minute = 600, series_duration_minutes = 60 WHERE id = $1",
    )
    .bind(room)
    .bind(course)
    .execute(&f.pool)
    .await
    .unwrap();
    course
}

fn file_uris(id: Uuid) -> [String; 3] {
    [
        format!("/api/certificates/{id}/file.pdf"),
        format!("/api/certificates/{id}/file.png?w=600"),
        format!("/api/certificates/{id}/thumb.png"),
    ]
}

async fn file_status(f: &Fx, uri: &str, who: Who) -> StatusCode {
    f.raw(Method::GET, uri, vec![], "", Some(who), &[]).await.0
}

// ---------------------------------------------------------------------------------------------
// 1, 2: who issues and hands over
// ---------------------------------------------------------------------------------------------

/// Case 1. By default a مشرفة الأميرات issues in her scope and an أميرة gets `403
/// permission_disabled`, even from a template opened to أميرات; with the teacher switch on she
/// issues from an opened template only; with the supervisor switch off the مشرفة gets
/// `permission_disabled` on issuing, the list and the hand-over.
#[tokio::test]
async fn t01_the_switches_decide_who_issues() {
    let Some(f) = Fx::new().await else { return };
    let open = f.published_template(true).await;
    let closed = f.published_template(false).await;

    with_switches(&f.pool, &[], async {
        let t1 = permissions(&f, T1).await;
        assert!(!has(&t1, "certificates_issue") && !has(&t1, "certificates_release"), "{t1:?}");
        let s1 = permissions(&f, S1).await;
        assert!(has(&s1, "certificates_issue") && has(&s1, "certificates_release"), "{s1:?}");
        // The مشرفة: her أميرة's halaqah and her own, from any published template.
        issue(&f, closed, Some(f.r1), &[f.id(St1)], S1, json!({})).await;
        issue(&f, closed, Some(f.rs), &[f.id(St5)], S1, json!({})).await;
        // The أميرة: refused, even on the opened template; her list and candidates too.
        let r = f
            .post("/api/certificates", body(open, Some(f.r1), &[f.id(St1)], json!({})), T1)
            .await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::FORBIDDEN, "permission_disabled"),
            "{}",
            r.text
        );
        for uri in [
            "/api/certificates".to_string(),
            format!("/api/certificates/issue-candidates?template_id={open}&room_id={}", f.r1),
            "/api/certificate-templates".to_string(),
        ] {
            let r = f.get(&uri, T1).await;
            assert_eq!(
                (r.status, r.error()),
                (StatusCode::FORBIDDEN, "permission_disabled"),
                "{uri}: {}",
                r.text
            );
        }
    })
    .await;

    with_switches(&f.pool, &[("teacher_issue_certificates", true)], async {
        let t1 = permissions(&f, T1).await;
        assert!(has(&t1, "certificates_issue") && !has(&t1, "certificates_release"), "{t1:?}");
        issue(&f, open, Some(f.r1), &[f.id(St1)], T1, json!({})).await;
        // Not from a template closed to أميرات (the template's own switch still applies).
        let r = f
            .post("/api/certificates", body(closed, Some(f.r1), &[f.id(St1)], json!({})), T1)
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
        assert_ne!(r.error(), "permission_disabled");
    })
    .await;

    with_switches(&f.pool, &[("supervisor_issue_certificates", false)], async {
        let s1 = permissions(&f, S1).await;
        assert!(!has(&s1, "certificates_issue") && !has(&s1, "certificates_release"), "{s1:?}");
        let r = f
            .post("/api/certificates", body(closed, Some(f.rs), &[f.id(St5)], json!({})), S1)
            .await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::FORBIDDEN, "permission_disabled"),
            "issue: {}",
            r.text
        );
        let r = f.get("/api/certificates", S1).await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::FORBIDDEN, "permission_disabled"),
            "list: {}",
            r.text
        );
        let r = release(&f, json!({ "room_id": f.rs }), S1).await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::FORBIDDEN, "permission_disabled"),
            "hand-over: {}",
            r.text
        );
        // Turning the teacher switch on does not give it back to her.
        set_switch(&f.pool, "teacher_issue_certificates", true).await;
        let r = f.get("/api/certificates", S1).await;
        assert_eq!(r.error(), "permission_disabled", "{}", r.text);
    })
    .await;
}

/// Case 2. The super admin and مشرفة المنصة issue and hand over whatever the switches say.
#[tokio::test]
async fn t02_admin_and_staff_ignore_the_switches() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    let off = [
        ("supervisor_issue_certificates", false),
        ("teacher_issue_certificates", false),
    ];
    with_switches(&f.pool, &off, async {
        let a = permissions(&f, A).await;
        assert!(has(&a, "certificates_issue") && has(&a, "certificates_release"), "{a:?}");
        let ids = issue(&f, t, Some(f.r1), &[f.id(St1)], A, json!({})).await;
        assert_eq!(hand_over_state(&f, ids[0]).await, (false, None));
        let r = release(&f, json!({ "ids": ids }), A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["released"], json!(1));
        assert_eq!(hand_over_state(&f, ids[0]).await, (true, Some(f.id(A))));

        let (staff_id, bearer) = staff(&f).await;
        let r = as_bearer(&f, &bearer, Method::GET, "/api/auth/me", None).await;
        let p: Vec<String> = r.json["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap().to_string())
            .collect();
        assert!(has(&p, "certificates_issue") && has(&p, "certificates_release"), "{p:?}");
        // Issued and handed over at once.
        let r = as_bearer(
            &f,
            &bearer,
            Method::POST,
            "/api/certificates",
            Some(body(t, Some(f.r2), &[f.id(St3)], json!({ "release": true }))),
        )
        .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        assert!(r.json[0]["released_at"].is_string(), "{}", r.text);
        assert_eq!(r.json[0]["released_by"], json!(staff_id));
        // Held, then handed over with the whole halaqah.
        let r = as_bearer(
            &f,
            &bearer,
            Method::POST,
            "/api/certificates",
            Some(body(t, Some(f.r3), &[f.id(St4)], json!({}))),
        )
        .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        let held = uuid(&r.json[0]["id"]);
        assert_eq!(r.json[0]["released_at"], Value::Null);
        let r = as_bearer(
            &f,
            &bearer,
            Method::POST,
            "/api/certificates/release",
            Some(json!({ "room_id": f.r3 })),
        )
        .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["released"], json!(1));
        assert_eq!(hand_over_state(&f, held).await, (true, Some(staff_id)));
    })
    .await;
}

/// AF-065 phase 1. A مشرفة المنصة issues and hands over in a halaqah she teaches herself, as in
/// any other; the certificate names her as its teacher.
#[tokio::test]
async fn t02b_staff_issues_in_her_own_halaqah() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    let (staff_id, bearer) = staff(&f).await;
    let own: Uuid = sqlx::query_scalar(
        "INSERT INTO rooms (id, name, teacher_id, max_students, is_active) \
             VALUES (gen_random_uuid(), 'af065', $1, 20, true) RETURNING id",
    )
    .bind(staff_id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO enrollments (room_id, student_id, status) VALUES ($1, $2, 'approved')")
        .bind(own)
        .bind(f.id(St1))
        .execute(&f.pool)
        .await
        .unwrap();
    with_switches(&f.pool, &[], async {
        let r = as_bearer(
            &f,
            &bearer,
            Method::POST,
            "/api/certificates",
            Some(body(t, Some(own), &[f.id(St1)], json!({ "release": true }))),
        )
        .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        assert_eq!(r.json[0]["released_by"], json!(staff_id));
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// 3, 4: before the hand-over the student sees nothing
// ---------------------------------------------------------------------------------------------

/// Case 3. Issued without `release`: nothing in her «شهاداتي», no badge, her files `404` (the
/// issuer's `200`), no e-mail and no notice; the public check says `valid`; the staff list
/// shows it held.
#[tokio::test]
async fn t03_a_held_certificate_is_invisible_to_its_student() {
    let Some(f) = Fx::with_config(mail_on()).await else { return };
    with_switches(&f.pool, &[], async {
        clear_mail_backlog(&f).await;
        let t = f.published_template(false).await;
        let ids = issue(&f, t, Some(f.r1), &[f.id(St1)], A, json!({})).await;
        let id = ids[0];
        let mine = f.get("/api/certificates/mine", St1).await;
        assert_eq!(mine.status, StatusCode::OK, "{}", mine.text);
        assert_eq!(mine.json["items"], json!([]));
        assert_eq!(mine.json["unseen_count"], json!(0));
        for uri in file_uris(id) {
            assert_eq!(file_status(&f, &uri, St1).await, StatusCode::NOT_FOUND, "{uri}");
            assert_eq!(file_status(&f, &uri, A).await, StatusCode::OK, "{uri}");
        }
        assert_eq!(mails(&f, &[f.id(St1)]).await, 0, "no e-mail while held");
        assert_eq!(notices(&f, &[f.id(St1)]).await, 0, "no notice while held");
        let serial: String = sqlx::query_scalar("SELECT serial FROM certificates WHERE id = $1")
            .bind(id)
            .fetch_one(&f.pool)
            .await
            .unwrap();
        let p = common::call(
            &f.app,
            Method::GET,
            &format!("/api/public/certificates/{serial}"),
            None,
            &[("x-real-ip", "10.47.3.1")],
        )
        .await;
        assert_eq!(p.status, StatusCode::OK, "{}", p.text);
        assert_eq!(p.json["status"], json!("valid"));
        // The staff list: held, and the filter finds it.
        let held = f
            .get(&format!("/api/certificates?student_id={}&released=false", f.id(St1)), A)
            .await;
        assert_eq!(held.json["total"], json!(1), "{}", held.text);
        assert_eq!(held.json["items"][0]["released_at"], Value::Null);
        assert_eq!(held.json["items"][0]["released_by_name"], Value::Null);
        let given = f
            .get(&format!("/api/certificates?student_id={}&released=true", f.id(St1)), A)
            .await;
        assert_eq!(given.json["total"], json!(0), "{}", given.text);
        let bad = f.get("/api/certificates?released=maybe", A).await;
        assert_eq!(
            (bad.status, bad.error()),
            (StatusCode::BAD_REQUEST, "invalid_released")
        );
    })
    .await;
}

/// Case 4. «مشاهدة» while held marks nothing; once handed over the certificate is listed, new.
#[tokio::test]
async fn t04_seen_while_held_marks_nothing() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, &[], async {
        let t = f.published_template(false).await;
        let id = issue(&f, t, Some(f.r1), &[f.id(St1)], A, json!({})).await[0];
        let s = f.post("/api/certificates/mine/seen", json!({}), St1).await;
        assert_eq!(s.status, StatusCode::OK, "{}", s.text);
        let seen: Option<chrono::DateTime<chrono::Utc>> =
            sqlx::query_scalar("SELECT seen_at FROM certificates WHERE id = $1")
                .bind(id)
                .fetch_one(&f.pool)
                .await
                .unwrap();
        assert!(seen.is_none(), "a held certificate is not marked seen");
        let r = release(&f, json!({ "ids": [id], "send_email": false }), A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let mine = f.get("/api/certificates/mine", St1).await;
        assert_eq!(mine.json["items"].as_array().unwrap().len(), 1, "{}", mine.text);
        assert_eq!(mine.json["items"][0]["id"], json!(id));
        assert_eq!(mine.json["items"][0]["seen_at"], Value::Null);
        assert!(mine.json["items"][0]["released_at"].is_string());
        assert_eq!(mine.json["unseen_count"], json!(1));
        for uri in file_uris(id) {
            assert_eq!(file_status(&f, &uri, St1).await, StatusCode::OK, "{uri}");
        }
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// 5, 6, 8: handing over
// ---------------------------------------------------------------------------------------------

/// Case 5. By ids: `released_at` and `released_by` set, one notice and one e-mail per
/// certificate; again: nothing changes, nothing is queued. Selector refusals.
#[tokio::test]
async fn t05_release_by_ids() {
    let Some(f) = Fx::with_config(mail_on()).await else { return };
    with_switches(&f.pool, &[], async {
        clear_mail_backlog(&f).await;
        let t = f.published_template(false).await;
        let who = [f.id(St1), f.id(StX)];
        let ids = issue(&f, t, None, &who, A, json!({})).await;
        assert_eq!(ids.len(), 2);
        let r = release(&f, json!({ "ids": ids }), A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json, json!({ "released": 2, "skipped": 0, "emails_queued": 2 }));
        for id in &ids {
            assert_eq!(hand_over_state(&f, *id).await, (true, Some(f.id(A))));
        }
        assert_eq!(mails(&f, &who).await, 2);
        assert_eq!(notices(&f, &who).await, 2);
        let payload: Value = sqlx::query_scalar(
            "SELECT payload FROM in_app_notifications WHERE kind = 'certificate_released' AND user_id = $1",
        )
        .bind(f.id(St1))
        .fetch_one(&f.pool)
        .await
        .unwrap();
        assert!(ids.iter().any(|id| payload["certificate_id"] == json!(id)), "{payload}");
        assert_eq!(payload["kind"], json!("completion"));
        assert!(payload["template_name"].is_string(), "{payload}");
        let inbox = f.get("/api/me/notifications", St1).await;
        assert!(inbox.text.contains("certificate_released"), "{}", inbox.text);

        // Again: safe, nothing more.
        let r = release(&f, json!({ "ids": ids }), A).await;
        assert_eq!(r.json, json!({ "released": 0, "skipped": 2, "emails_queued": 0 }));
        assert_eq!(mails(&f, &who).await, 2);
        assert_eq!(notices(&f, &who).await, 2);

        // The list: who handed over, and the e-mails waiting (for the dialog's rule).
        let r = f
            .get(&format!("/api/certificates?student_id={}", f.id(St1)), A)
            .await;
        assert_eq!(r.json["items"][0]["released_by"], json!(f.id(A)));
        assert!(r.json["items"][0]["released_by_name"].is_string(), "{}", r.text);
        assert_eq!(r.json["certificate_emails_waiting"], json!(2));
        assert_eq!(r.json["certificate_email_limit"], json!(40));

        // One selector, 1 to 200 ids.
        for b in [
            json!({}),
            json!({ "ids": [] }),
            json!({ "ids": ids, "room_id": f.r1 }),
            json!({ "room_id": f.r1, "course_id": Uuid::new_v4() }),
        ] {
            let r = release(&f, b.clone(), A).await;
            assert_eq!(
                (r.status, r.error()),
                (StatusCode::BAD_REQUEST, "certificate_release_selector"),
                "{b}"
            );
        }
        let many: Vec<Uuid> = (0..201).map(|_| Uuid::new_v4()).collect();
        let r = release(&f, json!({ "ids": many }), A).await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::BAD_REQUEST, "certificate_release_ids_limit")
        );
        assert_eq!(r.json["max"], json!(200));
    })
    .await;
}

/// Case 6. A whole halaqah: the مشرفة in her أميرة's and her own, `404` in another مشرفة's;
/// a whole مقرر: the admin yes, a مشرفة `403`.
#[tokio::test]
async fn t06_release_a_halaqah_or_a_course() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, &[], async {
        let t = f.published_template(false).await;
        let in_r1 = issue(&f, t, Some(f.r1), &[f.id(St1)], A, json!({})).await[0];
        let in_r3 = issue(&f, t, Some(f.r3), &[f.id(St4)], A, json!({})).await[0];
        let in_rs = issue(&f, t, Some(f.rs), &[f.id(St5)], A, json!({})).await[0];
        let r = release(&f, json!({ "room_id": f.r3 }), S1).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "another مشرفة's: {}", r.text);
        let r = release(&f, json!({ "room_id": Uuid::new_v4() }), S1).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
        let r = release(&f, json!({ "room_id": f.r1, "send_email": false }), S1).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["released"], json!(1));
        let r = release(&f, json!({ "room_id": f.rs }), S1).await;
        assert_eq!(r.json["released"], json!(1), "{}", r.text);
        assert_eq!(hand_over_state(&f, in_r1).await, (true, Some(f.id(S1))));
        assert_eq!(hand_over_state(&f, in_rs).await, (true, Some(f.id(S1))));
        assert_eq!(hand_over_state(&f, in_r3).await, (false, None));

        let course = in_a_course(&f, f.r3).await;
        let r = f.get(&format!("/api/certificates?course_id={course}"), A).await;
        assert_eq!(r.json["total"], json!(1), "{}", r.text);
        let r = release(&f, json!({ "course_id": course }), S2).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
        let r = release(&f, json!({ "course_id": Uuid::new_v4() }), A).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
        let r = release(&f, json!({ "course_id": course }), A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["released"], json!(1));
        assert_eq!(hand_over_state(&f, in_r3).await, (true, Some(f.id(A))));
    })
    .await;
}

/// Case 8. Ids with one outside her scope (or unknown): the whole call is refused, nothing
/// handed over.
#[tokio::test]
async fn t08_mixed_ids_refuse_the_whole_call() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, &[], async {
        let t = f.published_template(false).await;
        let mine = issue(&f, t, Some(f.r1), &[f.id(St1)], A, json!({})).await[0];
        let not_mine = issue(&f, t, Some(f.r3), &[f.id(St4)], A, json!({})).await[0];
        let r = release(&f, json!({ "ids": [mine, not_mine] }), S1).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
        let r = release(&f, json!({ "ids": [mine, Uuid::new_v4()] }), A).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
        assert_eq!(hand_over_state(&f, mine).await, (false, None));
        assert_eq!(hand_over_state(&f, not_mine).await, (false, None));
        // The same id twice counts once.
        let r = release(&f, json!({ "ids": [mine, mine], "send_email": false }), S1).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["released"], json!(1));
        assert_eq!(r.json["skipped"], json!(0));
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// 7: the أميرة prepares, her مشرفة decides
// ---------------------------------------------------------------------------------------------

/// Case 7. An أميرة (switch on) cannot hand over, nor issue with `release: true`; her مشرفة
/// hands over, revokes or re-issues hers while held, and may not once it is handed over.
#[tokio::test]
async fn t07_the_teacher_prepares_her_supervisor_hands_over() {
    let Some(f) = Fx::new().await else { return };
    let open = f.published_template(true).await;
    with_switches(&f.pool, &[("teacher_issue_certificates", true)], async {
        let first = issue(&f, open, Some(f.r1), &[f.id(St1)], T1, json!({})).await[0];
        assert_eq!(hand_over_state(&f, first).await, (false, None));
        let r = release(&f, json!({ "ids": [first] }), T1).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
        let r = release(&f, json!({ "room_id": f.r1 }), T1).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
        let before = count_certificates(&f, &[f.id(St1)]).await;
        let r = f
            .post(
                "/api/certificates",
                body(open, Some(f.r1), &[f.id(St1)], json!({ "release": true })),
                T1,
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
        assert_eq!(count_certificates(&f, &[f.id(St1)]).await, before, "nothing issued");
        // Her list shows it held; the e-mail count is not hers to know.
        let r = f.get("/api/certificates?released=false", T1).await;
        assert!(
            r.json["items"].as_array().unwrap().iter().any(|c| c["id"] == json!(first)),
            "{}",
            r.text
        );
        assert!(r.json.get("certificate_emails_waiting").is_none(), "{}", r.text);

        // Another مشرفة sees nothing of it.
        let r = release(&f, json!({ "ids": [first] }), S2).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
        let r = f
            .post(&format!("/api/certificates/{first}/revoke"), json!({ "reason": "خطأ" }), S2)
            .await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);

        // Her مشرفة: revokes a held one, re-issues a held one (it stays held).
        let wrong = issue(&f, open, Some(f.r1), &[f.id(St1)], T1, json!({})).await[0];
        let r = f
            .post(&format!("/api/certificates/{wrong}/revoke"), json!({ "reason": "خطأ في الإنجاز" }), S1)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let fix = issue(&f, open, Some(f.r1), &[f.id(St1)], T1, json!({})).await[0];
        let r = f.post(&format!("/api/certificates/{fix}/reissue"), json!({}), S1).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        assert_eq!(r.json["released_at"], Value::Null, "{}", r.text);

        // She hands over the first; the student has it.
        let r = release(&f, json!({ "ids": [first] }), S1).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(hand_over_state(&f, first).await, (true, Some(f.id(S1))));
        let mine = f.get("/api/certificates/mine", St1).await;
        let listed: Vec<Value> = mine.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].clone())
            .collect();
        assert_eq!(listed, vec![json!(first)], "{}", mine.text);

        // Handed over: not hers to revoke or re-issue any more (the issuer still may).
        let r = f
            .post(&format!("/api/certificates/{first}/revoke"), json!({ "reason": "خطأ" }), S1)
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
        let r = f.post(&format!("/api/certificates/{first}/reissue"), json!({}), S1).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
        let r = f
            .post(&format!("/api/certificates/{first}/revoke"), json!({ "reason": "خطأ" }), T1)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// 9: the e-mail rule
// ---------------------------------------------------------------------------------------------

/// Case 9. At most 40 certificate e-mails may wait: 41 with e-mail are refused (nothing handed
/// over), without e-mail all 41 go with 41 notices; 30 with e-mail, then 20 more while the 30
/// wait: refused; the same rule when issuing with `release: true`.
#[tokio::test]
async fn t09_forty_emails_at_most() {
    let Some(f) = Fx::with_config(mail_on()).await else { return };
    with_switches(&f.pool, &[], async {
        clear_mail_backlog(&f).await;
        let t = f.published_template(false).await;
        let group = students(&f, 41).await;
        let ids = issue(&f, t, None, &group, A, json!({})).await;
        assert_eq!(ids.len(), 41);
        let r = release(&f, json!({ "ids": ids }), A).await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::BAD_REQUEST, "certificate_release_too_many_emails"),
            "{}",
            r.text
        );
        assert_eq!(r.json["max"], json!(40));
        assert_eq!(r.json["waiting"], json!(0));
        let handed: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM certificates WHERE id = ANY($1) AND released_at IS NOT NULL",
        )
        .bind(&ids)
        .fetch_one(&f.pool)
        .await
        .unwrap();
        assert_eq!(handed, 0, "refused whole");
        let r = release(&f, json!({ "ids": ids, "send_email": false }), A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json, json!({ "released": 41, "skipped": 0, "emails_queued": 0 }));
        assert_eq!(notices(&f, &group).await, 41);
        assert_eq!(mails(&f, &group).await, 0);

        let first = issue(&f, t, None, &group[..30], A, json!({})).await;
        let r = release(&f, json!({ "ids": first }), A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["emails_queued"], json!(30));
        let second = issue(&f, t, None, &group[..20], A, json!({})).await;
        let r = release(&f, json!({ "ids": second }), A).await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::BAD_REQUEST, "certificate_release_too_many_emails"),
            "{}",
            r.text
        );
        assert_eq!(r.json["waiting"], json!(30));
        let r = f.get("/api/certificates?per_page=1", A).await;
        assert_eq!(r.json["certificate_emails_waiting"], json!(30));

        // Issuing with `release: true` and e-mail: the same rule, nothing issued.
        let before = count_certificates(&f, &group).await;
        let r = f
            .post("/api/certificates", body(t, None, &group[..11], json!({ "release": true })), A)
            .await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::BAD_REQUEST, "certificate_release_too_many_emails"),
            "{}",
            r.text
        );
        assert_eq!(count_certificates(&f, &group).await, before);
        let ten = issue(&f, t, None, &group[..10], A, json!({ "release": true })).await;
        assert_eq!(ten.len(), 10, "30 + 10 is the limit");
        assert_eq!(mails(&f, &group).await, 40);
        let r = f
            .post(
                "/api/certificates",
                body(t, None, &group[..11], json!({ "release": true, "send_email": false })),
                A,
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// 10, 11: re-issue and revoked certificates
// ---------------------------------------------------------------------------------------------

/// Case 10. Re-issuing a held certificate: the new one is held (no e-mail); a handed-over one:
/// the new one is handed over too (same time and person) and visible.
#[tokio::test]
async fn t10_reissue_keeps_the_hand_over_state() {
    let Some(f) = Fx::with_config(mail_on()).await else { return };
    with_switches(&f.pool, &[], async {
        clear_mail_backlog(&f).await;
        let t = f.published_template(false).await;
        let held = issue(&f, t, Some(f.r1), &[f.id(St1)], A, json!({})).await[0];
        let r = f.post(&format!("/api/certificates/{held}/reissue"), json!({}), A).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        assert_eq!(r.json["released_at"], Value::Null);
        assert_eq!(mails(&f, &[f.id(St1)]).await, 0);
        assert_eq!(
            f.get("/api/certificates/mine", St1).await.json["items"],
            json!([])
        );

        let shown = issue(
            &f,
            t,
            Some(f.r2),
            &[f.id(St3)],
            A,
            json!({ "release": true, "send_email": false }),
        )
        .await[0];
        let (old_at, old_by): (Option<chrono::DateTime<chrono::Utc>>, Option<Uuid>) =
            sqlx::query_as("SELECT released_at, released_by FROM certificates WHERE id = $1")
                .bind(shown)
                .fetch_one(&f.pool)
                .await
                .unwrap();
        let r = f.post(&format!("/api/certificates/{shown}/reissue"), json!({}), A).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        let new_id = uuid(&r.json["id"]);
        let (new_at, new_by): (Option<chrono::DateTime<chrono::Utc>>, Option<Uuid>) =
            sqlx::query_as("SELECT released_at, released_by FROM certificates WHERE id = $1")
                .bind(new_id)
                .fetch_one(&f.pool)
                .await
                .unwrap();
        assert!(old_at.is_some());
        assert_eq!((new_at, new_by), (old_at, old_by));
        assert_eq!(mails(&f, &[f.id(St3)]).await, 1, "the re-issue's e-mail");
        let mine = f.get("/api/certificates/mine", St3).await;
        assert_eq!(mine.json["items"][0]["id"], json!(new_id), "{}", mine.text);
    })
    .await;
}

/// Case 11. Revoked (and replaced) certificates are skipped by a hand-over.
#[tokio::test]
async fn t11_revoked_certificates_are_skipped() {
    let Some(f) = Fx::new().await else { return };
    with_switches(&f.pool, &[], async {
        let t = f.published_template(false).await;
        let keep = issue(&f, t, Some(f.r1), &[f.id(St1)], A, json!({})).await[0];
        let gone = issue(&f, t, Some(f.r1), &[f.id(St1)], A, json!({})).await[0];
        let r = f
            .post(&format!("/api/certificates/{gone}/revoke"), json!({ "reason": "مكررة" }), A)
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let r = release(&f, json!({ "room_id": f.r1, "send_email": false }), S1).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["released"], json!(1));
        assert_eq!(hand_over_state(&f, keep).await, (true, Some(f.id(S1))));
        assert_eq!(hand_over_state(&f, gone).await, (false, None));
        let r = release(&f, json!({ "ids": [keep, gone] }), A).await;
        assert_eq!(r.json, json!({ "released": 0, "skipped": 2, "emails_queued": 0 }), "{}", r.text);
        assert_eq!(hand_over_state(&f, gone).await, (false, None));
        // «بانتظار التسليم» lists what a hand-over would take: not the revoked one.
        let uri = |v: &str| format!("/api/certificates?room_id={}&released={v}", f.r1);
        let held = f.get(&uri("false"), S1).await;
        assert_eq!(held.json["total"], json!(0), "{}", held.text);
        let given = f.get(&uri("true"), S1).await;
        assert_eq!(given.json["total"], json!(1), "{}", given.text);
        assert_eq!(given.json["items"][0]["id"], json!(keep));
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// 12: the migration
// ---------------------------------------------------------------------------------------------

/// Case 12. On a database at migration 096 with certificates in it, migration 097 hands them
/// all over at their issue time (`released_by` NULL, `seen_at` kept); running its SQL again
/// leaves a later held certificate held. Runs in a database of its own.
#[tokio::test]
async fn t12_migration_hands_over_existing_certificates() {
    let Some(url) = std::env::var("TEST_DATABASE_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())
    else {
        return;
    };
    let server = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .expect("connect");
    let name = format!("af047_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {name}"))
        .execute(&server)
        .await
        .expect("create database");
    let base = url.rsplit_once('/').expect("database in the URL").0;
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&format!("{base}/{name}"))
        .await
        .expect("connect to the new database");

    let outcome = futures_util::FutureExt::catch_unwind(std::panic::AssertUnwindSafe(async {
        let mut before = sqlx::migrate!("./migrations");
        before.migrations = std::borrow::Cow::Owned(
            before
                .migrations
                .iter()
                .filter(|m| m.version < 97)
                .cloned()
                .collect(),
        );
        before.run(&pool).await.expect("migrations to 096");
        let has_column: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM information_schema.columns \
             WHERE table_name = 'certificates' AND column_name = 'released_at')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(!has_column, "096 has no released_at");

        let student = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, name, email, password_hash, role) \
             VALUES ($1, 'طالبة', 'af047-migration@example.com', 'x', 'student'::user_role)",
        )
        .bind(student)
        .execute(&pool)
        .await
        .unwrap();
        let insert = "INSERT INTO certificates (serial, student_id, kind, printed_name, issued_on, \
                      hijri_year, hijri_month, hijri_day, snapshot, status, seen_at, created_at) \
                      VALUES ($1, $2, 'completion', 'طالبة', '2026-11-01', 1448, 5, 10, '{}'::jsonb, $3, $4, $5) \
                      RETURNING id";
        let seen: chrono::DateTime<chrono::Utc> = "2026-11-03T09:00:00Z".parse().unwrap();
        let made_a: chrono::DateTime<chrono::Utc> = "2026-11-01T07:30:00Z".parse().unwrap();
        let made_b: chrono::DateTime<chrono::Utc> = "2026-11-02T08:15:00Z".parse().unwrap();
        let a: Uuid = sqlx::query_scalar(insert)
            .bind("AFMIGRATION01")
            .bind(student)
            .bind("issued")
            .bind(Some(seen))
            .bind(made_a)
            .fetch_one(&pool)
            .await
            .unwrap();
        let b: Uuid = sqlx::query_scalar(insert)
            .bind("AFMIGRATION02")
            .bind(student)
            .bind("revoked")
            .bind(None::<chrono::DateTime<chrono::Utc>>)
            .bind(made_b)
            .fetch_one(&pool)
            .await
            .unwrap();

        maqraa::run_migrations(&pool).await.expect("migration 097");
        type Row = (
            Option<chrono::DateTime<chrono::Utc>>,
            Option<Uuid>,
            Option<chrono::DateTime<chrono::Utc>>,
        );
        let get = |id: Uuid| {
            let pool = &pool;
            async move {
                sqlx::query_as::<_, Row>(
                    "SELECT released_at, released_by, seen_at FROM certificates WHERE id = $1",
                )
                .bind(id)
                .fetch_one(pool)
                .await
                .unwrap()
            }
        };
        assert_eq!(get(a).await, (Some(made_a), None, Some(seen)));
        assert_eq!(get(b).await, (Some(made_b), None, None));

        // A certificate issued after the migration, held; the migration's SQL once more.
        let c: Uuid = sqlx::query_scalar(insert)
            .bind("AFMIGRATION03")
            .bind(student)
            .bind("issued")
            .bind(None::<chrono::DateTime<chrono::Utc>>)
            .bind(chrono::Utc::now())
            .fetch_one(&pool)
            .await
            .unwrap();
        sqlx::raw_sql(include_str!("../migrations/097_certificate_release.sql"))
            .execute(&pool)
            .await
            .expect("097 again");
        assert_eq!(get(c).await, (None, None, None), "still held");
        assert_eq!(get(a).await, (Some(made_a), None, Some(seen)));
    }))
    .await;

    pool.close().await;
    sqlx::query(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"))
        .execute(&server)
        .await
        .unwrap();
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}
