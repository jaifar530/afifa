// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-018 phase 5: the `certificate_issued` e-mail, revoking and re-issuing, and the
//! permission matrix with the supervisor (plan sections 6, 8.3, 10 and 11 "Phase 5").
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod af018;
mod common;

use af018::*;
use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;

fn today() -> chrono::NaiveDate {
    chrono::Utc::now()
        .with_timezone(&chrono_tz::Asia::Muscat)
        .date_naive()
}

fn hijri_of(d: chrono::NaiveDate) -> Value {
    let (y, m, dd) = maqraa::certificates::hijri::gregorian_to_hijri(d);
    json!({ "y": y, "m": m, "d": dd })
}

/// An issue body; `extra` is merged in (e.g. `force`, `send_email`).
fn body(template: Uuid, room: Option<Uuid>, students: &[Uuid], extra: Value) -> Value {
    let d = today();
    let mut b = json!({
        "template_id": template,
        "room_id": room,
        "issued_on": d,
        "hijri": hijri_of(d),
        "achievement": "حفظ جزء عمّ",
        "students": students.iter().map(|s| json!({ "id": s })).collect::<Vec<_>>(),
    });
    for (k, v) in extra.as_object().unwrap() {
        b[k] = v.clone();
    }
    b
}

/// Issues one certificate, handed over to its student, and returns `(id, serial)`. AF-047: a
/// teacher cannot hand over, so the admin does it after her (these tests are about a
/// certificate the student has).
async fn issue(
    f: &Fx,
    template: Uuid,
    room: Option<Uuid>,
    student: Who,
    by: Who,
) -> (Uuid, String) {
    let teacher = matches!(by, T1 | T2 | T3 | T4);
    let r = f
        .post(
            "/api/certificates",
            body(
                template,
                room,
                &[f.id(student)],
                json!({ "force": true, "release": !teacher }),
            ),
            by,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{by:?}: {}", r.text);
    let id = uuid(&r.json[0]["id"]);
    if teacher {
        let h = f
            .post("/api/certificates/release", json!({ "ids": [id] }), A)
            .await;
        assert_eq!(h.status, StatusCode::OK, "{}", h.text);
    }
    (id, r.json[0]["serial"].as_str().unwrap().to_string())
}

/// AF-047: certificate e-mails wait in the shared test database (no worker sends them), and
/// at most 40 may wait; a test that queues some first marks the old ones sent.
async fn clear_mail_backlog(f: &Fx) {
    sqlx::query(
        "UPDATE notifications SET status = 'sent', sent_at = now() \
         WHERE template_key = 'certificate_issued' AND status IN ('queued', 'sending')",
    )
    .execute(&f.pool)
    .await
    .unwrap();
}

/// `certificate_issued` e-mails queued for `student`.
async fn mails(f: &Fx, student: Who) -> Vec<(String, String, String, String)> {
    sqlx::query_as(
        "SELECT locale, subject, body_text, body_html FROM notifications \
         WHERE template_key = 'certificate_issued' AND recipient_user_id = $1 ORDER BY created_at",
    )
    .bind(f.id(student))
    .fetch_all(&f.pool)
    .await
    .unwrap()
}

async fn verify(f: &Fx, serial: &str) -> common::Reply {
    let uri = format!("/api/public/certificates/{serial}");
    common::call(
        &f.app,
        Method::GET,
        &uri,
        None,
        &[("x-real-ip", "10.18.5.9")],
    )
    .await
}

fn revoke_uri(id: Uuid) -> String {
    format!("/api/certificates/{id}/revoke")
}

fn reissue_uri(id: Uuid) -> String {
    format!("/api/certificates/{id}/reissue")
}

async fn status_of(f: &Fx, id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM certificates WHERE id = $1")
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap()
}

// ---------------------------------------------------------------------------------------------
// The e-mail
// ---------------------------------------------------------------------------------------------

/// One e-mail per certificate (in the student's language, with the link to "my
/// certificates"); none when her "other e-mails" switch is off; none with `send_email: false`;
/// none when mail is off.
#[tokio::test]
async fn certificate_email_once_per_certificate() {
    let mut cfg = common::default_config();
    cfg.notifications_enabled = true;
    let Some(f) = Fx::with_config(cfg).await else {
        return;
    };
    sqlx::query("UPDATE users SET preferred_language = 'en' WHERE id = $1")
        .bind(f.id(StX))
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO notification_preferences (user_id, other_emails) VALUES ($1, FALSE)")
        .bind(f.id(St4))
        .execute(&f.pool)
        .await
        .unwrap();
    let t = f.published_template(false).await;
    clear_mail_backlog(&f).await;

    // AF-047: issued and held, no e-mail; the e-mail goes with the hand-over.
    let r = f
        .post("/api/certificates", body(t, None, &[f.id(St1)], json!({})), A)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert!(mails(&f, St1).await.is_empty(), "held: no e-mail");
    sqlx::query("DELETE FROM certificates WHERE id = $1")
        .bind(uuid(&r.json[0]["id"]))
        .execute(&f.pool)
        .await
        .unwrap();

    // Three students at once (the admin needs no halaqah): St4 has switched other e-mails off.
    let r = f
        .post(
            "/api/certificates",
            body(
                t,
                None,
                &[f.id(St1), f.id(StX), f.id(St4)],
                json!({ "release": true }),
            ),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let ar = mails(&f, St1).await;
    assert_eq!(ar.len(), 1, "one e-mail per certificate");
    let (locale, subject, text, html) = &ar[0];
    assert_eq!(locale, "ar");
    assert!(subject.contains("شهادة إتمام"), "{subject}");
    assert!(text.contains("حفظ جزء عمّ"), "{text}");
    assert!(text.contains("/certificates"), "{text}");
    assert!(
        html.contains("dir=\"rtl\""),
        "the Arabic layout is right to left"
    );
    let en = mails(&f, StX).await;
    assert_eq!(en.len(), 1);
    assert_eq!(en[0].0, "en");
    assert!(en[0].1.contains("certificate of completion"), "{}", en[0].1);
    assert!(
        mails(&f, St4).await.is_empty(),
        "other e-mails switched off"
    );

    // Again (forced): one more, for the new certificate only.
    let r = f
        .post(
            "/api/certificates",
            body(t, None, &[f.id(St1)], json!({ "force": true, "release": true })),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(mails(&f, St1).await.len(), 2);

    // `send_email: false`.
    let r = f
        .post(
            "/api/certificates",
            body(
                t,
                None,
                &[f.id(St6)],
                json!({ "send_email": false, "release": true }),
            ),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert!(mails(&f, St6).await.is_empty());

    // Re-issuing sends one for the new certificate, unless told not to.
    let id = uuid(&r.json[0]["id"]);
    let r = f.post(&reissue_uri(id), json!({}), A).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(mails(&f, St6).await.len(), 1);
    let id = uuid(&r.json["id"]);
    let r = f
        .post(&reissue_uri(id), json!({ "send_email": false }), A)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(mails(&f, St6).await.len(), 1);
}

/// Mail off (the default test configuration): issuing works and queues nothing.
#[tokio::test]
async fn no_email_when_mail_is_off() {
    let Some(f) = Fx::new().await else { return };
    assert!(!f.cfg.notifications_enabled);
    let t = f.published_template(false).await;
    issue(&f, t, Some(f.r1), St1, A).await;
    assert!(mails(&f, St1).await.is_empty());
}

// ---------------------------------------------------------------------------------------------
// The supervisor, the teacher, the student
// ---------------------------------------------------------------------------------------------

/// A supervisor issues from any published template (also one closed to teachers) for students
/// of her teachers' halaqat and of her own; outside her scope she gets `404`.
#[tokio::test]
async fn supervisor_issues_within_her_scope() {
    let Some(f) = Fx::new().await else { return };
    let closed = f.published_template(false).await;

    // The template list: published ones, closed ones included.
    let r = f.get("/api/certificate-templates", S1).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        r.json
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == json!(closed)),
        "{}",
        r.text
    );

    // Her teacher's halaqah, and her own.
    let r = f
        .post(
            "/api/certificates",
            body(closed, Some(f.r1), &[f.id(St1)], json!({})),
            S1,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json[0]["issued_by"], json!(f.id(S1)));
    assert_eq!(r.json[0]["room_id"], json!(f.r1));
    let r = f
        .post(
            "/api/certificates",
            body(closed, Some(f.rs), &[f.id(St5)], json!({})),
            S1,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);

    // Another supervisor's teacher (R3), a teacher without a supervisor (R4): 404.
    for (room, st) in [(f.r3, St4), (f.r4, St6)] {
        let r = f
            .post(
                "/api/certificates",
                body(closed, Some(room), &[f.id(st)], json!({})),
                S1,
            )
            .await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{st:?}: {}", r.text);
        let r = f
            .get(
                &format!("/api/certificates/issue-candidates?template_id={closed}&room_id={room}"),
                S1,
            )
            .await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "candidates {st:?}");
        let r = f
            .post(
                "/api/certificates/preview",
                body(closed, Some(room), &[f.id(st)], json!({})),
                S1,
            )
            .await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "preview {st:?}");
    }
    // A student of her teacher's halaqah sent with another halaqah: refused.
    let r = f
        .post(
            "/api/certificates",
            body(closed, Some(f.r2), &[f.id(St1)], json!({})),
            S1,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    // A halaqah is required of her.
    let r = f
        .post(
            "/api/certificates",
            body(closed, None, &[f.id(St1)], json!({})),
            S1,
        )
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::BAD_REQUEST, "room_required")
    );
    // The candidates of her teacher's halaqah, without e-mail addresses.
    let r = f
        .get(
            &format!(
                "/api/certificates/issue-candidates?template_id={closed}&room_id={}",
                f.r2
            ),
            S1,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json[0]["id"], json!(f.id(St3)));
    assert!(r.json[0].get("email").is_none());

    // The list: hers and her scope's; S2 sees none of them.
    let (by_admin, _) = issue(&f, closed, Some(f.r2), St3, A).await;
    let (out_of_scope, _) = issue(&f, closed, Some(f.r3), St4, A).await;
    let r = f.get("/api/certificates?per_page=100", S1).await;
    let ids: Vec<Value> = r.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].clone())
        .collect();
    assert_eq!(r.json["total"], json!(3), "{}", r.text);
    assert!(ids.contains(&json!(by_admin)));
    assert!(!ids.contains(&json!(out_of_scope)));
    let r = f.get("/api/certificates?per_page=100", S2).await;
    let ids: Vec<Value> = r.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].clone())
        .collect();
    assert_eq!(ids, vec![json!(out_of_scope)], "{}", r.text);
}

/// Templates in draft or archived are not issued from, by anyone.
#[tokio::test]
async fn only_published_templates_issue() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let draft = f.template_with_doc(simple_doc(), false, true).await;
        for who in [A, S1, T1] {
            let r = f
                .post(
                    "/api/certificates",
                    body(draft, Some(f.r1), &[f.id(St1)], json!({})),
                    who,
                )
                .await;
            assert_ne!(r.status, StatusCode::CREATED, "{who:?}");
            assert!(r.status.is_client_error(), "{who:?}: {}", r.status);
        }
        let r = f
            .post(
                "/api/certificates",
                body(draft, Some(f.r1), &[f.id(St1)], json!({})),
                A,
            )
            .await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::CONFLICT, "certificate_template_not_published")
        );
    })
    .await;
}

/// A teacher: refused for a template without `teachers_can_issue` (403 on issue, preview,
/// candidates are still hers), it is not in her list and its thumbnail is hidden from her.
#[tokio::test]
async fn teacher_refused_for_a_closed_template() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let closed = f.published_template(false).await;
        let open = f.published_template(true).await;
        for uri in ["/api/certificates", "/api/certificates/preview"] {
            let r = f
                .post(uri, body(closed, Some(f.r1), &[f.id(St1)], json!({})), T1)
                .await;
            assert_eq!(r.status, StatusCode::FORBIDDEN, "{uri}: {}", r.text);
        }
        let r = f.get("/api/certificate-templates", T1).await;
        assert_eq!(r.status, StatusCode::OK);
        let ids: Vec<Value> = r
            .json
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].clone())
            .collect();
        assert!(ids.contains(&json!(open)) && !ids.contains(&json!(closed)));
        let thumb = |t: Uuid| format!("/api/certificate-templates/{t}/thumb.png");
        assert_eq!(
            f.get(&thumb(closed), T1).await.status,
            StatusCode::NOT_FOUND
        );
        assert_eq!(f.get(&thumb(open), T1).await.status, StatusCode::OK);
        // The open one, in her halaqah: issued.
        let r = f
            .post(
                "/api/certificates",
                body(open, Some(f.r1), &[f.id(St1)], json!({})),
                T1,
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    })
    .await;
}

/// A student gets `403` on every staff endpoint, her own certificate included.
#[tokio::test]
async fn student_gets_403_on_every_staff_endpoint() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(true).await;
    let (cert, _) = issue(&f, t, Some(f.r1), St1, A).await;
    let (asset_status, asset) = f.upload(png(40, 30, [10, 20, 30]), "image", A).await;
    assert!(asset_status.is_success());
    let asset = uuid(&asset["id"]);
    let issue_body = body(t, Some(f.r1), &[f.id(St1)], json!({}));
    let template = f
        .get(&format!("/api/certificate-templates/{t}"), A)
        .await
        .json;
    let calls: Vec<(Method, String, Option<Value>)> = vec![
        (Method::GET, "/api/certificate-fonts".into(), None),
        (Method::GET, "/api/certificate-assets".into(), None),
        (
            Method::GET,
            format!("/api/certificate-assets/{asset}"),
            None,
        ),
        (
            Method::DELETE,
            format!("/api/certificate-assets/{asset}"),
            None,
        ),
        (Method::GET, "/api/certificate-templates".into(), None),
        (
            Method::POST,
            "/api/certificate-templates".into(),
            Some(json!({ "name": "x", "kind": "completion" })),
        ),
        (
            Method::POST,
            "/api/certificate-templates/from-starter".into(),
            Some(json!({ "starter": "blank", "name": "x", "kind": "completion" })),
        ),
        (
            Method::POST,
            "/api/certificate-templates/preview".into(),
            Some(json!({ "doc": simple_doc() })),
        ),
        (Method::GET, format!("/api/certificate-templates/{t}"), None),
        (
            Method::PUT,
            format!("/api/certificate-templates/{t}"),
            Some(template.clone()),
        ),
        (
            Method::DELETE,
            format!("/api/certificate-templates/{t}"),
            None,
        ),
        (
            Method::POST,
            format!("/api/certificate-templates/{t}/publish"),
            Some(json!({})),
        ),
        (
            Method::POST,
            format!("/api/certificate-templates/{t}/archive"),
            Some(json!({})),
        ),
        (
            Method::POST,
            format!("/api/certificate-templates/{t}/duplicate"),
            Some(json!({})),
        ),
        (
            Method::GET,
            format!("/api/certificate-templates/{t}/preview.pdf"),
            None,
        ),
        (
            Method::GET,
            format!("/api/certificate-templates/{t}/thumb.png"),
            None,
        ),
        (Method::GET, "/api/certificates".into(), None),
        (
            Method::POST,
            "/api/certificates".into(),
            Some(issue_body.clone()),
        ),
        (
            Method::GET,
            format!(
                "/api/certificates/issue-candidates?template_id={t}&room_id={}",
                f.r1
            ),
            None,
        ),
        (
            Method::POST,
            "/api/certificates/preview".into(),
            Some(issue_body),
        ),
        (
            Method::POST,
            revoke_uri(cert),
            Some(json!({ "reason": "خطأ" })),
        ),
        (Method::POST, revoke_uri(cert), None),
        (Method::POST, reissue_uri(cert), Some(json!({}))),
        (Method::POST, reissue_uri(cert), None),
    ];
    for who in [St1, St3, StX] {
        for (m, uri, b) in &calls {
            let r = f.req(m.clone(), uri, b.clone(), who).await;
            assert_eq!(
                r.status,
                StatusCode::FORBIDDEN,
                "{who:?} {m} {uri}: {}",
                r.text
            );
        }
    }
    // An image upload as well.
    let (s, _) = f.upload(noise_png(20, 20), "image", St1).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // Nothing changed.
    assert_eq!(status_of(&f, cert).await, "issued");
    let r = f.get(&format!("/api/certificate-templates/{t}"), A).await;
    assert_eq!(r.json["status"], json!("published"));
    // Her own pages still work.
    assert_eq!(
        f.get("/api/certificates/mine", St1).await.status,
        StatusCode::OK
    );
}

// ---------------------------------------------------------------------------------------------
// Revoke
// ---------------------------------------------------------------------------------------------

/// Revoking: reason required; only the admin or the issuer; not twice; then 410 on download,
/// `revoked` publicly (the reason never shown), gone from "my certificates".
#[tokio::test]
async fn revoke_rules() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let open = f.published_template(true).await;
        let (by_admin, _) = issue(&f, open, Some(f.r1), St1, A).await;
        let (by_t1, serial) = issue(&f, open, Some(f.r1), St1, T1).await;

        // The reason: required, not blank, not too long.
        for b in [
            None,
            Some(json!({})),
            Some(json!({ "reason": null })),
            Some(json!({ "reason": "   " })),
        ] {
            let r = f.req(Method::POST, &revoke_uri(by_t1), b.clone(), T1).await;
            assert_eq!(
                (r.status, r.error()),
                (
                    StatusCode::BAD_REQUEST,
                    "certificate_revoke_reason_required"
                ),
                "{b:?}"
            );
        }
        let r = f
            .post(&revoke_uri(by_t1), json!({ "reason": "ا".repeat(501) }), T1)
            .await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::BAD_REQUEST, "certificate_field_too_long")
        );
        assert_eq!(status_of(&f, by_t1).await, "issued");

        let reason = json!({ "reason": "صدرت بالخطأ" });
        // Who may not: the halaqah's teacher on the admin's certificate (403), the supervisor on
        // her teacher's certificate (403), those who do not see it (404), the student (403).
        for (id, who, want) in [
            (by_admin, T1, StatusCode::FORBIDDEN),
            (by_t1, S1, StatusCode::FORBIDDEN),
            (by_t1, S2, StatusCode::NOT_FOUND),
            (by_t1, T2, StatusCode::NOT_FOUND),
            (by_t1, T3, StatusCode::NOT_FOUND),
            (by_t1, St1, StatusCode::FORBIDDEN),
            (Uuid::new_v4(), A, StatusCode::NOT_FOUND),
        ] {
            let r = f.post(&revoke_uri(id), reason.clone(), who).await;
            assert_eq!(r.status, want, "{who:?}: {}", r.text);
        }
        assert_eq!(status_of(&f, by_t1).await, "issued");
        assert_eq!(status_of(&f, by_admin).await, "issued");

        // The issuer revokes hers.
        let r = f.post(&revoke_uri(by_t1), reason.clone(), T1).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["status"], json!("revoked"));
        assert!(r.json["revoked_at"].is_string());
        assert!(r.json.get("revoke_reason").is_none(), "{}", r.json);
        let (by, why): (Uuid, String) =
            sqlx::query_as("SELECT revoked_by, revoke_reason FROM certificates WHERE id = $1")
                .bind(by_t1)
                .fetch_one(&f.pool)
                .await
                .unwrap();
        assert_eq!((by, why.as_str()), (f.id(T1), "صدرت بالخطأ"));
        // Not twice, not re-issued, not by the admin either.
        for who in [T1, A] {
            let r = f.post(&revoke_uri(by_t1), reason.clone(), who).await;
            assert_eq!(
                (r.status, r.error()),
                (StatusCode::CONFLICT, "certificate_not_issued"),
                "{who:?}"
            );
            let r = f.post(&reissue_uri(by_t1), json!({}), who).await;
            assert_eq!(
                (r.status, r.error()),
                (StatusCode::CONFLICT, "certificate_not_issued"),
                "{who:?}"
            );
        }
        // Download 410, public `revoked` with no reason, gone from "my certificates".
        let r = f
            .get(&format!("/api/certificates/{by_t1}/file.pdf"), St1)
            .await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::GONE, "certificate_revoked")
        );
        let p = verify(&f, &serial).await;
        assert_eq!(p.status, StatusCode::OK);
        assert_eq!(p.json, json!({ "status": "revoked", "serial": serial }));
        assert!(!p.text.contains("صدرت بالخطأ"));
        let mine = f.get("/api/certificates/mine", St1).await;
        let ids: Vec<Value> = mine.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].clone())
            .collect();
        assert_eq!(ids, vec![json!(by_admin)], "{}", mine.text);
        // The staff list still shows it, as revoked.
        let r = f.get("/api/certificates?status=revoked", T1).await;
        assert_eq!(r.json["total"], json!(1), "{}", r.text);
        assert_eq!(r.json["items"][0]["id"], json!(by_t1));

        // The admin revokes any certificate: her own and a teacher's.
        let (by_t1_again, _) = issue(&f, open, Some(f.r1), St1, T1).await;
        for id in [by_admin, by_t1_again] {
            let r = f.post(&revoke_uri(id), reason.clone(), A).await;
            assert_eq!(r.status, StatusCode::OK, "{}", r.text);
            assert_eq!(status_of(&f, id).await, "revoked");
        }
        // A supervisor revokes the one she issued.
        let (by_s1, _) = issue(&f, open, Some(f.r2), St3, S1).await;
        let r = f.post(&revoke_uri(by_s1), reason, S1).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    })
    .await;
}

// ---------------------------------------------------------------------------------------------
// Re-issue
// ---------------------------------------------------------------------------------------------

/// Re-issuing: a new serial with the student's current name and the same texts and dates;
/// the old one becomes `replaced` and points to the new one, everywhere.
#[tokio::test]
async fn reissue_with_the_current_name() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    let d = today();
    let r = f
        .post(
            "/api/certificates",
            body(
                t,
                Some(f.r1),
                &[f.id(St1)],
                json!({ "grade": "ممتاز", "achievement": "حفظ جزء تبارك", "release": true }),
            ),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let old = r.json[0].clone();
    let old_id = uuid(&old["id"]);
    let old_serial = old["serial"].as_str().unwrap().to_string();

    // The template changes and is archived; the student corrects her name.
    sqlx::query("UPDATE certificate_templates SET name = 'اسم آخر' WHERE id = $1")
        .bind(t)
        .execute(&f.pool)
        .await
        .unwrap();
    let a = f
        .post(
            &format!("/api/certificate-templates/{t}/archive"),
            json!({}),
            A,
        )
        .await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text);
    set_name(&f.pool, f.id(St1), "مريم", &f.tag).await;
    let r = f.get("/api/certificates/mine", St1).await;
    assert_eq!(r.json["items"][0]["name_changed"], json!(true));

    let r = f.req(Method::POST, &reissue_uri(old_id), None, A).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let new = r.json.clone();
    let new_id = uuid(&new["id"]);
    let new_serial = new["serial"].as_str().unwrap().to_string();
    assert_ne!(new_id, old_id);
    assert_ne!(new_serial, old_serial);
    assert!(new["printed_name"].as_str().unwrap().starts_with("مريم "));
    assert_eq!(new["printed_name"], new["current_full_name"]);
    assert_eq!(new["name_changed"], json!(false));
    assert_eq!(new["status"], json!("issued"));
    // Lists show the template's current name; the snapshot keeps the one at issue time.
    assert_eq!(new["template_name"], json!("اسم آخر"));
    for k in [
        "template_id",
        "kind",
        "student_id",
        "room_id",
        "room_name",
        "achievement",
        "grade",
        "issued_on",
        "hijri",
    ] {
        assert_eq!(new[k], old[k], "{k}");
    }
    assert_eq!(new["issued_on"], json!(d));
    assert_eq!(new["issued_by"], json!(f.id(A)));
    assert_eq!(new["seen_at"], Value::Null);

    // The new snapshot: the same document, the new name, serial and address.
    let (old_snap, new_snap): (Value, Value) = sqlx::query_as(
        "SELECT o.snapshot, n.snapshot FROM certificates o, certificates n WHERE o.id = $1 AND n.id = $2",
    )
    .bind(old_id)
    .bind(new_id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(new_snap["doc"], old_snap["doc"]);
    assert_eq!(new_snap["template_name"], old_snap["template_name"]);
    let v = &new_snap["values"];
    assert_eq!(v["student_full_name"], new["printed_name"]);
    assert_eq!(v["student_short_name"], json!(format!("مريم {}", f.tag)));
    assert_eq!(v["serial"], json!(new_serial));
    assert!(v["verify_url"].as_str().unwrap().ends_with(&new_serial));
    assert_eq!(v["grade"], json!("ممتاز"));
    assert_eq!(v["date_hijri"], old_snap["values"]["date_hijri"]);
    assert_eq!(v["room_name"], json!("حلقة النور"));

    // The old one: replaced, pointing to the new one.
    assert_eq!(status_of(&f, old_id).await, "replaced");
    let r = f.get("/api/certificates?status=replaced", A).await;
    let listed = r.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == json!(old_id))
        .unwrap_or_else(|| panic!("{}", r.text))
        .clone();
    assert_eq!(listed["replaced_by_serial"], json!(new_serial));
    let r = f
        .get(&format!("/api/certificates/{old_id}/file.png"), St1)
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::GONE, "certificate_replaced")
    );
    assert_eq!(r.json["replaced_by_serial"], json!(new_serial));
    let p = verify(&f, &old_serial).await;
    assert_eq!(
        p.json,
        json!({ "status": "replaced", "serial": old_serial, "replaced_by_serial": new_serial })
    );
    let p = verify(&f, &new_serial).await;
    assert_eq!(p.json["status"], json!("valid"));
    assert_eq!(p.json["printed_name"], new["printed_name"]);
    assert_eq!(p.json["grade"], json!("ممتاز"));
    // "My certificates": the new one only, unseen.
    let r = f.get("/api/certificates/mine", St1).await;
    assert_eq!(r.json["items"].as_array().unwrap().len(), 1);
    assert_eq!(r.json["items"][0]["id"], json!(new_id));
    assert_eq!(r.json["unseen_count"], json!(1));
    // The new file renders with the new name's serial in its QR code.
    let (s, _, png) = f
        .raw(
            Method::GET,
            &format!("/api/certificates/{new_id}/file.png"),
            vec![],
            "",
            Some(St1),
            &[],
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let img = image::load_from_memory(&png).unwrap().to_luma8();
    let mut prepared = rqrr::PreparedImage::prepare(img);
    let grids = prepared.detect_grids();
    let found: Vec<String> = grids
        .iter()
        .filter_map(|g| g.decode().ok().map(|(_, s)| s))
        .collect();
    assert!(
        found.iter().any(|s| s.ends_with(&new_serial)),
        "{found:?} vs {new_serial}"
    );

    // Not twice.
    let r = f.post(&reissue_uri(old_id), json!({}), A).await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::CONFLICT, "certificate_not_issued")
    );
}

/// Re-issuing: same permission rule as revoking; refused while the name is incomplete; a
/// teacher re-issues hers (and the new one is hers).
#[tokio::test]
async fn reissue_rules() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let open = f.published_template(true).await;
        let (by_admin, _) = issue(&f, open, Some(f.r1), St1, A).await;
        let (by_t1, _) = issue(&f, open, Some(f.r1), St1, T1).await;
        for (id, who, want) in [
            (by_admin, T1, StatusCode::FORBIDDEN),
            (by_t1, S1, StatusCode::FORBIDDEN),
            (by_t1, S2, StatusCode::NOT_FOUND),
            (by_t1, T2, StatusCode::NOT_FOUND),
            (by_t1, St1, StatusCode::FORBIDDEN),
        ] {
            let r = f.post(&reissue_uri(id), json!({}), who).await;
            assert_eq!(r.status, want, "{who:?}: {}", r.text);
        }
        let r = f.req(Method::POST, &reissue_uri(by_t1), None, T1).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        assert_eq!(r.json["issued_by"], json!(f.id(T1)));
        assert_eq!(status_of(&f, by_t1).await, "replaced");
        // A body that is not JSON.
        let (s, _, _) = f
            .raw(
                Method::POST,
                &reissue_uri(by_admin),
                b"not json".to_vec(),
                "application/json",
                Some(A),
                &[],
            )
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // The name lost a part since: 409 with the student.
        sqlx::query("UPDATE users SET third_name = NULL WHERE id = $1")
            .bind(f.id(St1))
            .execute(&f.pool)
            .await
            .unwrap();
        let r = f.post(&reissue_uri(by_admin), json!({}), A).await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::CONFLICT, "certificate_name_incomplete")
        );
        assert_eq!(r.json["students"], json!([f.id(St1)]));
        assert_eq!(status_of(&f, by_admin).await, "issued");
    })
    .await;
}
