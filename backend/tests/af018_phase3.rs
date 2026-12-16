// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-018 phase 3: issuing, the issue candidates, the staff list, "my certificates" and the
//! downloads (plan sections 6, 8.2, 8.3 and 11 "Phase 3"; the contract's answer shapes).
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod af018;
mod common;

use af018::*;
use axum::http::{Method, StatusCode};
use chrono::NaiveDate;
use serde_json::{json, Value};
use uuid::Uuid;

fn today() -> NaiveDate {
    chrono::Utc::now()
        .with_timezone(&chrono_tz::Asia::Muscat)
        .date_naive()
}

fn hijri_of(d: NaiveDate) -> Value {
    let (y, m, dd) = maqraa::certificates::hijri::gregorian_to_hijri(d);
    json!({ "y": y, "m": m, "d": dd })
}

fn body(template: Uuid, room: Option<Uuid>, students: &[Uuid]) -> Value {
    let d = today();
    json!({
        "template_id": template,
        "room_id": room,
        "issued_on": d,
        "hijri": hijri_of(d),
        "achievement": "حفظ جزء عمّ",
        "students": students.iter().map(|s| json!({ "id": s })).collect::<Vec<_>>(),
    })
}

/// AF-047: the body of a certificate handed over at once (by the admin or a supervisor).
fn released(mut b: Value) -> Value {
    b["release"] = json!(true);
    b
}

const CERT_KEYS: [&str; 25] = [
    "id",
    "serial",
    "template_id",
    "template_name",
    "kind",
    "student_id",
    "printed_name",
    "current_full_name",
    "name_changed",
    "room_id",
    "room_name",
    "achievement",
    "grade",
    "issued_on",
    "hijri",
    "status",
    "issued_by",
    "issued_by_name",
    "revoked_at",
    "replaced_by_serial",
    "created_at",
    "seen_at",
    "released_at",
    "released_by",
    "released_by_name",
];

fn assert_cert_shape(c: &Value) {
    let keys: Vec<&str> = c.as_object().unwrap().keys().map(|k| k.as_str()).collect();
    let mut want = CERT_KEYS.to_vec();
    let mut got = keys.clone();
    want.sort();
    got.sort();
    assert_eq!(got, want, "{c}");
    let serial = c["serial"].as_str().unwrap();
    assert!(
        serial.len() == 14 && serial.starts_with("AF-") && &serial[8..9] == "-",
        "{serial}"
    );
}

/// Issue as the admin to two students of a halaqah: the answer, the snapshot, the values.
#[tokio::test]
async fn admin_issues_to_a_room() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    let r = f
        .post("/api/certificates", body(t, Some(f.r1), &[f.id(St1)]), A)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let list = r.json.as_array().unwrap();
    assert_eq!(list.len(), 1);
    let c = &list[0];
    assert_cert_shape(c);
    assert_eq!(c["status"], json!("issued"));
    assert_eq!(c["kind"], json!("completion"));
    assert_eq!(c["student_id"], json!(f.id(St1)));
    assert_eq!(c["room_id"], json!(f.r1));
    assert_eq!(c["room_name"], json!("حلقة النور"));
    assert_eq!(c["achievement"], json!("حفظ جزء عمّ"));
    assert_eq!(c["grade"], Value::Null);
    assert_eq!(c["issued_by"], json!(f.id(A)));
    assert_eq!(c["name_changed"], json!(false));
    assert_eq!(c["printed_name"], c["current_full_name"]);
    assert!(c["printed_name"].as_str().unwrap().ends_with(&f.tag));
    assert_eq!(c["hijri"], hijri_of(today()));
    assert_eq!(c["seen_at"], Value::Null);

    // The snapshot holds the document and every value, serial and address included.
    let id = uuid(&c["id"]);
    let (snapshot, stored): (Value, String) =
        sqlx::query_as("SELECT snapshot, serial FROM certificates WHERE id = $1")
            .bind(id)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(stored.len(), 12);
    let v = &snapshot["values"];
    assert_eq!(v["serial"], c["serial"]);
    assert_eq!(
        v["verify_url"],
        json!(format!(
            "localhost:5173/c/{}",
            c["serial"].as_str().unwrap()
        ))
    );
    assert_eq!(v["student_full_name"], c["printed_name"]);
    assert_eq!(v["room_name"], json!("حلقة النور"));
    assert!(v["teacher_full_name"].as_str().unwrap().ends_with(&f.tag));
    assert_eq!(
        v["date_gregorian_numeric"],
        json!(today().format("%Y-%m-%d").to_string())
    );
    assert!(v["date_hijri"].as_str().unwrap().ends_with(" هـ"));
    assert!(snapshot["doc"]["elements"].as_array().unwrap().len() > 3);
    // The images of the template are referenced by the certificate.
    let refs: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM certificate_asset_refs WHERE certificate_id = $1")
            .bind(id)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(refs, 2, "background and logo");
    // The template list counts it; the template cannot be deleted any more.
    let l = f.get("/api/certificate-templates", A).await;
    let item = l
        .json
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == json!(t))
        .unwrap()
        .clone();
    assert_eq!(item["issued_count"], json!(1));
    let d = f
        .delete(&format!("/api/certificate-templates/{t}"), A)
        .await;
    assert_eq!(
        (d.status, d.error()),
        (StatusCode::CONFLICT, "certificate_template_in_use")
    );
}

/// Editing (or archiving) the template later changes nothing on issued certificates.
#[tokio::test]
async fn snapshot_survives_template_edits() {
    let Some(f) = Fx::new().await else { return };
    let t = f.template_with_doc(simple_doc(), true, false).await;
    let r = f
        .post("/api/certificates", released(body(t, None, &[f.id(StX)])), A)
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let id = uuid(&r.json[0]["id"]);
    let before: Value = sqlx::query_scalar("SELECT snapshot FROM certificates WHERE id = $1")
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let (_, _, png_before) = f
        .raw(
            Method::GET,
            &format!("/api/certificates/{id}/file.png?w=600"),
            vec![],
            "",
            Some(A),
            &[],
        )
        .await;

    let tpl = f
        .get(&format!("/api/certificate-templates/{t}"), A)
        .await
        .json;
    let mut doc = tpl["doc"].clone();
    doc["elements"][1]["text"] = json!("نصّ آخر تمامًا {{achievement}}");
    doc["elements"][0]["color"] = json!("#FF0000");
    let s = f
        .put(
            &format!("/api/certificate-templates/{t}"),
            json!({ "name": "اسم آخر", "kind": "attendance", "teachers_can_issue": true, "doc": doc, "version": tpl["version"] }),
            A,
        )
        .await;
    assert_eq!(s.status, StatusCode::OK, "{}", s.text);
    f.post(
        &format!("/api/certificate-templates/{t}/archive"),
        json!({}),
        A,
    )
    .await;

    let after: Value = sqlx::query_scalar("SELECT snapshot FROM certificates WHERE id = $1")
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(before, after);
    let (_, _, png_after) = f
        .raw(
            Method::GET,
            &format!("/api/certificates/{id}/file.png?w=600"),
            vec![],
            "",
            Some(A),
            &[],
        )
        .await;
    assert_eq!(png_before, png_after, "the file is drawn from the snapshot");
    // The kind stays the one issued; the name in the answer follows the template.
    let mine = f.get("/api/certificates/mine", StX).await;
    assert_eq!(mine.json["items"][0]["kind"], json!("memorization"), "{} {}", mine.status, mine.text);
    assert_eq!(mine.json["items"][0]["template_name"], json!("اسم آخر"));
}

/// Plan section 6 refusals: name not complete, students outside the halaqah, too many, dates,
/// Hijri, required fields, room-only templates, wording, unpublished templates.
#[tokio::test]
async fn issue_refusals() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    // St2 has not given her four-part name.
    let r = f
        .post(
            "/api/certificates",
            body(t, Some(f.r1), &[f.id(St1), f.id(St2)]),
            A,
        )
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::CONFLICT, "certificate_name_incomplete"),
        "{}",
        r.text
    );
    assert_eq!(r.json["students"], json!([f.id(St2)]));
    // Not approved in that halaqah (pending, other halaqah): 404 with the ids.
    let r = f
        .post(
            "/api/certificates",
            body(t, Some(f.r1), &[f.id(StP), f.id(St3)]),
            A,
        )
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::NOT_FOUND, "not_found"),
        "{}",
        r.text
    );
    assert_eq!(r.json["students"], json!([f.id(StP), f.id(St3)]));
    // Not a student at all.
    let r = f
        .post("/api/certificates", body(t, None, &[f.id(T1)]), A)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.text);
    // 201 students.
    let many: Vec<Uuid> = (0..201).map(|_| Uuid::new_v4()).collect();
    let r = f.post("/api/certificates", body(t, None, &many), A).await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::BAD_REQUEST, "certificate_too_many_students")
    );
    let r = f.post("/api/certificates", body(t, None, &[]), A).await;
    assert_eq!(r.error(), "certificate_students_required");
    // Dates.
    let mut b = body(t, None, &[f.id(StX)]);
    let tomorrow = today().succ_opt().unwrap();
    b["issued_on"] = json!(tomorrow);
    b["hijri"] = hijri_of(tomorrow);
    let r = f.post("/api/certificates", b, A).await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::BAD_REQUEST, "certificate_invalid_date")
    );
    let mut b = body(t, None, &[f.id(StX)]);
    let old = today() - chrono::Duration::days(800);
    b["issued_on"] = json!(old);
    b["hijri"] = hijri_of(old);
    assert_eq!(
        f.post("/api/certificates", b, A).await.error(),
        "certificate_invalid_date"
    );
    // Hijri: out of range, and a month away from the computed date.
    let mut b = body(t, None, &[f.id(StX)]);
    b["hijri"]["m"] = json!(13);
    let r = f.post("/api/certificates", b, A).await;
    assert_eq!(
        (r.error(), r.json["field"].as_str()),
        ("certificate_invalid_hijri", Some("month"))
    );
    let mut b = body(t, None, &[f.id(StX)]);
    b["hijri"]["y"] = json!(1399);
    assert_eq!(
        f.post("/api/certificates", b, A).await.json["field"],
        json!("year")
    );
    let mut b = body(t, None, &[f.id(StX)]);
    let h = hijri_of(today());
    let m = h["m"].as_u64().unwrap();
    b["hijri"]["m"] = json!(if m == 1 { 2 } else { m - 1 });
    let r = f.post("/api/certificates", b, A).await;
    assert_eq!(
        (r.error(), r.json["field"].as_str()),
        ("certificate_invalid_hijri", Some("hijri"))
    );
    // One day off is accepted (Oman's month start may differ).
    let mut b = body(t, None, &[f.id(StX)]);
    let d = h["d"].as_u64().unwrap();
    b["hijri"]["d"] = json!(if d >= 29 { d - 1 } else { d + 1 });
    assert_eq!(
        f.post("/api/certificates", b, A).await.status,
        StatusCode::CREATED
    );
    // The template prints {{achievement}}: required.
    let mut b = body(t, None, &[f.id(St3)]);
    b["achievement"] = Value::Null;
    let r = f.post("/api/certificates", b, A).await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::BAD_REQUEST, "certificate_field_required")
    );
    assert_eq!(r.json["field"], json!("achievement"));
    // A per-student achievement fills it.
    let mut b = body(t, None, &[f.id(St3)]);
    b["achievement"] = Value::Null;
    b["students"][0]["achievement"] = json!("حفظ سورة البقرة");
    let r = f.post("/api/certificates", b, A).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_eq!(r.json[0]["achievement"], json!("حفظ سورة البقرة"));
    // Ijazah wording in the achievement; too long a grade.
    let mut b = body(t, None, &[f.id(St4)]);
    b["achievement"] = json!("إجازة برواية حفص");
    let r = f.post("/api/certificates", b, A).await;
    assert_eq!(
        (r.error(), r.json["path"].as_str()),
        ("certificate_ijazah_wording", Some("achievement"))
    );
    let mut b = body(t, None, &[f.id(St4)]);
    b["grade"] = json!("م".repeat(41));
    assert_eq!(
        f.post("/api/certificates", b, A).await.error(),
        "certificate_field_too_long"
    );
    // A template printing the halaqah needs one.
    let mut doc = simple_doc();
    doc["elements"][1]["text"] = json!("{{achievement}} في {{room_name}}");
    let room_tpl = f.template_with_doc(doc, true, false).await;
    let r = f
        .post("/api/certificates", body(room_tpl, None, &[f.id(St4)]), A)
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::BAD_REQUEST, "room_required")
    );
    // Draft and archived templates cannot be issued from.
    let draft = f.template_with_doc(simple_doc(), false, false).await;
    let r = f
        .post("/api/certificates", body(draft, None, &[f.id(St4)]), A)
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::CONFLICT, "certificate_template_not_published")
    );
    f.post(
        &format!("/api/certificate-templates/{room_tpl}/archive"),
        json!({}),
        A,
    )
    .await;
    let r = f
        .post(
            "/api/certificates",
            body(room_tpl, Some(f.r3), &[f.id(St4)]),
            A,
        )
        .await;
    assert_eq!(r.error(), "certificate_template_not_published");
}

/// The same certificate again within 24 hours: 409 with the students, unless `force`.
#[tokio::test]
async fn duplicate_guard_and_force() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    let first = f
        .post("/api/certificates", body(t, Some(f.r1), &[f.id(St1)]), A)
        .await;
    assert_eq!(first.status, StatusCode::CREATED);
    let again = f
        .post("/api/certificates", body(t, Some(f.r1), &[f.id(St1)]), A)
        .await;
    assert_eq!(
        (again.status, again.error()),
        (StatusCode::CONFLICT, "certificate_duplicate"),
        "{}",
        again.text
    );
    assert_eq!(again.json["students"], json!([f.id(St1)]));
    // Another achievement is not a duplicate; neither is another halaqah.
    let mut other = body(t, Some(f.r1), &[f.id(St1)]);
    other["achievement"] = json!("حفظ جزء تبارك");
    assert_eq!(
        f.post("/api/certificates", other, A).await.status,
        StatusCode::CREATED
    );
    let mut forced = body(t, Some(f.r1), &[f.id(St1)]);
    forced["force"] = json!(true);
    let r = f.post("/api/certificates", forced, A).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    assert_ne!(r.json[0]["serial"], first.json[0]["serial"]);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM certificates WHERE student_id = $1")
        .bind(f.id(St1))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(n, 3);
}

/// A teacher: only templates opened to teachers, only her halaqat (the full matrix with the
/// supervisor is in phase 5).
#[tokio::test]
async fn teacher_needs_an_open_template_and_her_room() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let closed = f.published_template(false).await;
        let open = f.published_template(true).await;
        let r = f
            .post(
                "/api/certificates",
                body(closed, Some(f.r1), &[f.id(St1)]),
                T1,
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{}", r.text);
        let r = f
            .post(
                "/api/certificates",
                body(open, Some(f.r2), &[f.id(St3)]),
                T1,
            )
            .await;
        assert_eq!(
            r.status,
            StatusCode::FORBIDDEN,
            "another teacher's halaqah: {}",
            r.text
        );
        let r = f
            .post("/api/certificates", body(open, None, &[f.id(St1)]), T1)
            .await;
        assert_eq!(
            (r.status, r.error()),
            (StatusCode::BAD_REQUEST, "room_required")
        );
        let r = f
            .post(
                "/api/certificates",
                body(open, Some(f.r1), &[f.id(St1)]),
                T1,
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        assert_eq!(r.json[0]["issued_by"], json!(f.id(T1)));
        let r = f
            .post(
                "/api/certificates",
                body(open, Some(f.r1), &[f.id(St1)]),
                St1,
            )
            .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN);
    })
    .await;
}

/// The candidates of a halaqah, and the admin's search without one.
#[tokio::test]
async fn issue_candidates() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let t = f.published_template(true).await;
        f.post("/api/certificates", body(t, Some(f.r1), &[f.id(St1)]), A)
            .await;
        let uri = format!(
            "/api/certificates/issue-candidates?template_id={t}&room_id={}",
            f.r1
        );
        let r = f.get(&uri, A).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        let list = r.json.as_array().unwrap();
        let ids: Vec<Value> = list.iter().map(|c| c["id"].clone()).collect();
        assert_eq!(ids.len(), 2, "approved only: {ids:?}");
        assert!(ids.contains(&json!(f.id(St1))) && ids.contains(&json!(f.id(St2))));
        let st1 = list.iter().find(|c| c["id"] == json!(f.id(St1))).unwrap();
        let st2 = list.iter().find(|c| c["id"] == json!(f.id(St2))).unwrap();
        assert_eq!(st1["name_parts_pending"], json!(false));
        assert_eq!(st2["name_parts_pending"], json!(true));
        assert!(st1["email"].as_str().unwrap().contains('@'));
        assert_eq!(st1["existing"].as_array().unwrap().len(), 1);
        assert_eq!(st1["existing"][0]["status"], json!("issued"));
        for k in ["id", "serial", "issued_on", "status"] {
            assert!(st1["existing"][0].get(k).is_some(), "{k}");
        }
        assert!(st1["full_name"].as_str().unwrap().ends_with(&f.tag));
        assert!(st1["short_name"].as_str().is_some());
        // The teacher: no e-mail addresses.
        let r = f.get(&uri, T1).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert!(r.json[0].get("email").is_none(), "{}", r.json);
        // Another teacher's halaqah, no halaqah, a student.
        assert_eq!(
            f.get(
                &format!("/api/certificates/issue-candidates?room_id={}", f.r2),
                T1
            )
            .await
            .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            f.get("/api/certificates/issue-candidates", T1)
                .await
                .error(),
            "room_required"
        );
        assert_eq!(f.get(&uri, St1).await.status, StatusCode::FORBIDDEN);
        // The admin's search by name.
        let r = f
            .get(
                &format!("/api/certificates/issue-candidates?q={}", urlencode(&f.tag)),
                A,
            )
            .await;
        let found: Vec<Value> = r
            .json
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].clone())
            .collect();
        assert!(found.contains(&json!(f.id(StX))), "{}", r.text);
        assert!(!found.contains(&json!(f.id(T1))), "students only");
        assert_eq!(
            f.get("/api/certificates/issue-candidates?q=a", A)
                .await
                .json,
            json!([])
        );
    })
    .await;
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// `GET /certificates`: paged; the admin sees all, a teacher what she issued and her halaqat.
#[tokio::test]
async fn staff_list_paging_filters_and_scope() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let t = f.published_template(true).await;
        f.post("/api/certificates", body(t, Some(f.r1), &[f.id(St1)]), A)
            .await;
        f.post("/api/certificates", body(t, Some(f.r2), &[f.id(St3)]), A)
            .await;
        f.post("/api/certificates", body(t, Some(f.r4), &[f.id(St6)]), A)
            .await;
        let all = f
            .get(
                &format!("/api/certificates?template_id={t}&per_page=2&page=1"),
                A,
            )
            .await;
        assert_eq!(all.status, StatusCode::OK, "{}", all.text);
        assert_eq!(all.json["total"], json!(3));
        assert_eq!(all.json["page"], json!(1));
        assert_eq!(all.json["per_page"], json!(2));
        assert_eq!(all.json["items"].as_array().unwrap().len(), 2);
        assert_cert_shape(&all.json["items"][0]);
        let p2 = f
            .get(
                &format!("/api/certificates?template_id={t}&per_page=2&page=2"),
                A,
            )
            .await;
        assert_eq!(p2.json["items"].as_array().unwrap().len(), 1);
        // Filters.
        let by_room = f
            .get(
                &format!("/api/certificates?template_id={t}&room_id={}", f.r2),
                A,
            )
            .await;
        assert_eq!(by_room.json["total"], json!(1));
        let serial = all.json["items"][0]["serial"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .replace('-', "");
        let by_serial = f.get(&format!("/api/certificates?q={serial}"), A).await;
        assert_eq!(by_serial.json["total"], json!(1));
        assert_eq!(
            f.get("/api/certificates?status=lost", A).await.error(),
            "invalid_status"
        );
        // T1 sees R1's (her halaqah); S1 sees R1's and R2's (her teachers'); T4 only R4's.
        let count = |who| {
            let f = &f;
            async move {
                f.get(&format!("/api/certificates?template_id={t}"), who)
                    .await
                    .json["total"]
                    .clone()
            }
        };
        assert_eq!(count(T1).await, json!(1));
        assert_eq!(count(S1).await, json!(2));
        assert_eq!(count(S2).await, json!(0));
        assert_eq!(count(T4).await, json!(1));
        assert_eq!(
            f.get("/api/certificates", St1).await.status,
            StatusCode::FORBIDDEN
        );
    })
    .await;
}

/// "My certificates": in-force ones only, the unseen count, and marking them seen.
#[tokio::test]
async fn my_certificates_and_seen() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    let a = f
        .post(
            "/api/certificates",
            released(body(t, Some(f.r1), &[f.id(St1)])),
            A,
        )
        .await;
    let mut b2 = released(body(t, Some(f.r1), &[f.id(St1)]));
    b2["achievement"] = json!("حفظ جزء تبارك");
    f.post("/api/certificates", b2, A).await;
    let r = f.get("/api/certificates/mine", St1).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json["items"].as_array().unwrap().len(), 2);
    assert_eq!(r.json["unseen_count"], json!(2));
    assert_cert_shape(&r.json["items"][0]);
    // Reading does not clear the badge; POST seen does.
    assert_eq!(
        f.get("/api/certificates/mine", St1).await.json["unseen_count"],
        json!(2)
    );
    let s = f.post("/api/certificates/mine/seen", json!({}), St1).await;
    assert_eq!(s.status, StatusCode::OK);
    let r = f.get("/api/certificates/mine", St1).await;
    assert_eq!(r.json["unseen_count"], json!(0));
    assert!(r.json["items"][0]["seen_at"].is_string());
    // A revoked one is not listed.
    sqlx::query("UPDATE certificates SET status = 'revoked', revoked_at = now() WHERE id = $1")
        .bind(uuid(&a.json[0]["id"]))
        .execute(&f.pool)
        .await
        .unwrap();
    assert_eq!(
        f.get("/api/certificates/mine", St1).await.json["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Someone else's list is empty.
    assert_eq!(
        f.get("/api/certificates/mine", St3).await.json["items"],
        json!([])
    );
}

/// Downloads: who may, the files, the caching headers, 410 when revoked.
#[tokio::test]
async fn downloads() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let t = f.published_template(true).await;
        let r = f
            .post("/api/certificates", body(t, Some(f.r1), &[f.id(St1)]), T1)
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
        let id = uuid(&r.json[0]["id"]);
        let serial = r.json[0]["serial"].as_str().unwrap().to_string();
        // AF-047: a teacher cannot hand over; until the admin does, the student does not see it.
        let (s, _, _) = f
            .raw(
                Method::GET,
                &format!("/api/certificates/{id}/thumb.png"),
                vec![],
                "",
                Some(St1),
                &[],
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "held");
        let h = f
            .post("/api/certificates/release", json!({ "ids": [id] }), A)
            .await;
        assert_eq!(h.status, StatusCode::OK, "{}", h.text);
        let get = |uri: String, who: Who| {
            let f = &f;
            async move { f.raw(Method::GET, &uri, vec![], "", Some(who), &[]).await }
        };
        let pdf_uri = format!("/api/certificates/{id}/file.pdf");
        let (s, h, pdf) = get(pdf_uri.clone(), St1).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(h["content-type"], "application/pdf");
        assert_eq!(h["cache-control"], "private, max-age=3600");
        assert_eq!(
            h["content-disposition"].to_str().unwrap(),
            format!("attachment; filename=\"certificate-{serial}.pdf\"")
        );
        assert!(pdf.starts_with(b"%PDF"));
        let etag = h["etag"].to_str().unwrap().to_string();
        let (s, _, _) = f
            .raw(
                Method::GET,
                &pdf_uri,
                vec![],
                "",
                Some(St1),
                &[("if-none-match", &etag)],
            )
            .await;
        assert_eq!(s, StatusCode::NOT_MODIFIED);

        for (w, want) in [
            (None, 2000),
            (Some(1000), 1000),
            (Some(100), 600),
            (Some(9000), 3508),
        ] {
            let uri = match w {
                Some(w) => format!("/api/certificates/{id}/file.png?w={w}"),
                None => format!("/api/certificates/{id}/file.png"),
            };
            let (s, h, png) = get(uri, St1).await;
            assert_eq!(s, StatusCode::OK);
            assert_eq!(h["content-type"], "image/png");
            assert_eq!(
                image::load_from_memory(&png).unwrap().width(),
                want,
                "w={w:?}"
            );
        }
        let (s, _, thumb) = get(format!("/api/certificates/{id}/thumb.png"), St1).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(image::load_from_memory(&thumb).unwrap().width(), 480);

        // Who: the student, the admin, the issuer, her supervisor (scope); nobody else (404).
        for (who, want) in [
            (St1, StatusCode::OK),
            (A, StatusCode::OK),
            (T1, StatusCode::OK),
            (S1, StatusCode::OK),
            (St3, StatusCode::NOT_FOUND),
            (T2, StatusCode::NOT_FOUND),
            (S2, StatusCode::NOT_FOUND),
        ] {
            let (s, _, _) = get(format!("/api/certificates/{id}/thumb.png"), who).await;
            assert_eq!(s, want, "{who:?}");
        }
        let (s, _, _) = get(format!("/api/certificates/{}/file.pdf", Uuid::new_v4()), A).await;
        assert_eq!(s, StatusCode::NOT_FOUND);

        // Revoked: 410 for those who may see it, still 404 for the others.
        sqlx::query("UPDATE certificates SET status = 'revoked', revoked_at = now() WHERE id = $1")
            .bind(id)
            .execute(&f.pool)
            .await
            .unwrap();
        let (s, _, body) = get(pdf_uri.clone(), St1).await;
        assert_eq!(s, StatusCode::GONE);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["error"],
            json!("certificate_revoked")
        );
        let (s, _, _) = get(format!("/api/certificates/{id}/file.png"), A).await;
        assert_eq!(s, StatusCode::GONE);
        let (s, _, _) = get(pdf_uri, St3).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    })
    .await;
}

/// A student's certificates go with her account (ON DELETE CASCADE).
#[tokio::test]
async fn certificates_are_deleted_with_the_account() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    let r = f
        .post("/api/certificates", body(t, None, &[f.id(StX)]), A)
        .await;
    let id = uuid(&r.json[0]["id"]);
    let d = f.delete(&format!("/api/users/{}", f.id(StX)), A).await;
    assert!(d.status.is_success(), "{}", d.text);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM certificates WHERE id = $1")
        .bind(id)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    let refs: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM certificate_asset_refs WHERE certificate_id = $1")
            .bind(id)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(refs, 0);
}

/// `name_changed` when the student's current full name differs from the printed one.
#[tokio::test]
async fn name_changed_flag() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    f.post("/api/certificates", body(t, Some(f.r1), &[f.id(St1)]), A)
        .await;
    set_name(&f.pool, f.id(St1), "فاطمة", &f.tag).await;
    let r = f
        .get(&format!("/api/certificates?student_id={}", f.id(St1)), A)
        .await;
    let c = &r.json["items"][0];
    assert_eq!(c["name_changed"], json!(true));
    assert_ne!(c["printed_name"], c["current_full_name"]);
    assert!(c["current_full_name"]
        .as_str()
        .unwrap()
        .starts_with("فاطمة "));
}

/// The confirm step's preview: the issue body with one student, checked like issuing.
#[tokio::test]
async fn issue_preview() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let t = f.published_template(true).await;
        let r = f
            .post(
                "/api/certificates/preview",
                body(t, Some(f.r1), &[f.id(St1)]),
                T1,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        assert_eq!(r.json["width_px"], json!(1400));
        assert!(r.json["png_base64"].as_str().unwrap().len() > 1000);
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM certificates WHERE student_id = $1")
            .bind(f.id(St1))
            .fetch_one(&f.pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "nothing stored");
        assert_eq!(
            f.post(
                "/api/certificates/preview",
                body(t, Some(f.r2), &[f.id(St3)]),
                T1
            )
            .await
            .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            f.post(
                "/api/certificates/preview",
                body(t, Some(f.r1), &[f.id(St2)]),
                T1
            )
            .await
            .error(),
            "certificate_name_incomplete"
        );
    })
    .await;
}
