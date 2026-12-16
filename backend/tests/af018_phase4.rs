// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-018 phase 4: public verification (plan section 7, 11 "Phase 4"; the contract's field
//! lists). Exact fields per status, serial normalisation, the per-client limit, the headers,
//! and the QR code of a downloaded certificate leading to a page that confirms it.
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

fn body(template: Uuid, room: Option<Uuid>, student: Uuid, grade: Option<&str>) -> Value {
    let d = today();
    let (y, m, dd) = maqraa::certificates::hijri::gregorian_to_hijri(d);
    json!({
        "template_id": template, "room_id": room, "issued_on": d, "hijri": { "y": y, "m": m, "d": dd },
        "achievement": "حفظ جزء عمّ", "grade": grade, "students": [{ "id": student }], "force": true,
    })
}

/// The public answer for `serial`, as an anonymous client at `ip`.
async fn verify(f: &Fx, serial: &str, ip: &str) -> common::Reply {
    let uri = format!("/api/public/certificates/{}", encode(serial));
    common::call(&f.app, Method::GET, &uri, None, &[("x-real-ip", ip)]).await
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn keys(v: &Value) -> Vec<String> {
    let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
    k.sort();
    k
}

fn sorted(list: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = list.iter().map(|s| s.to_string()).collect();
    v.sort();
    v
}

fn assert_private_headers(r: &common::Reply) {
    assert_eq!(r.headers["cache-control"], "no-store", "{}", r.status);
    assert_eq!(r.headers["x-robots-tag"], "noindex", "{}", r.status);
}

/// valid, revoked, replaced, unknown: exactly the documented fields, no e-mail, no id.
#[tokio::test]
async fn answers_have_exactly_the_documented_fields() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    let issue = |grade| {
        let f = &f;
        async move {
            f.post(
                "/api/certificates",
                body(t, Some(f.r1), f.id(St1), grade),
                A,
            )
            .await
        }
    };
    let c = issue(Some("ممتاز")).await;
    assert_eq!(c.status, StatusCode::CREATED, "{}", c.text);
    let cert = c.json[0].clone();
    let serial = cert["serial"].as_str().unwrap().to_string();

    let r = verify(&f, &serial, "10.40.0.1").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_private_headers(&r);
    assert_eq!(
        keys(&r.json),
        sorted(&[
            "status",
            "serial",
            "kind",
            "printed_name",
            "achievement",
            "grade",
            "room_name",
            "issued_on",
            "hijri"
        ])
    );
    assert_eq!(r.json["status"], json!("valid"));
    assert_eq!(r.json["serial"], json!(serial));
    assert_eq!(r.json["kind"], json!("completion"));
    assert_eq!(r.json["printed_name"], cert["printed_name"]);
    assert_eq!(r.json["achievement"], json!("حفظ جزء عمّ"));
    assert_eq!(r.json["grade"], json!("ممتاز"));
    assert_eq!(r.json["room_name"], json!("حلقة النور"));
    assert_eq!(r.json["issued_on"], cert["issued_on"]);
    assert_eq!(r.json["hijri"], cert["hijri"]);
    let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(f.id(St1))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    for secret in [
        email.clone(),
        f.id(St1).to_string(),
        f.id(A).to_string(),
        cert["id"].as_str().unwrap().to_string(),
        f.r1.to_string(),
    ] {
        assert!(!r.text.contains(&secret), "the answer shows {secret}");
    }

    // Replaced: points to the new serial, no personal data.
    let c2 = issue(None).await;
    let new_serial = c2.json[0]["serial"].as_str().unwrap().to_string();
    sqlx::query("UPDATE certificates SET status = 'replaced', replaced_by = $2 WHERE id = $1")
        .bind(uuid(&cert["id"]))
        .bind(uuid(&c2.json[0]["id"]))
        .execute(&f.pool)
        .await
        .unwrap();
    let r = verify(&f, &serial, "10.40.0.1").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        keys(&r.json),
        sorted(&["status", "serial", "replaced_by_serial"])
    );
    assert_eq!(r.json["status"], json!("replaced"));
    assert_eq!(r.json["replaced_by_serial"], json!(new_serial));
    assert_private_headers(&r);

    // Revoked: the status and the serial only.
    sqlx::query("UPDATE certificates SET status = 'revoked', revoked_at = now() WHERE id = $1")
        .bind(uuid(&c2.json[0]["id"]))
        .execute(&f.pool)
        .await
        .unwrap();
    let r = verify(&f, &new_serial, "10.40.0.1").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json, json!({ "status": "revoked", "serial": new_serial }));
    for secret in [email, cert["printed_name"].as_str().unwrap().to_string()] {
        assert!(!r.text.contains(&secret));
    }

    // Unknown: 404 {status: "unknown"}, for a well-formed serial and for anything else.
    for s in ["AF-00000-00000", "not a serial", "AF-SAMPL-E0000x"] {
        let r = verify(&f, s, "10.40.0.1").await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{s}");
        assert_eq!(r.json, json!({ "status": "unknown" }), "{s}");
        assert_private_headers(&r);
    }
}

/// Typed serials are normalised: case, hyphens, spaces, prefix, O/0, I/L/1, Arabic digits.
#[tokio::test]
async fn serial_normalisation() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    let c = f
        .post("/api/certificates", body(t, None, f.id(StX), None), A)
        .await;
    let serial = c.json[0]["serial"].as_str().unwrap().to_string(); // AF-XXXXX-XXXXX
    let bare = serial.replace('-', "");
    let arabic: String = serial
        .chars()
        .map(|ch| match ch.to_digit(10) {
            Some(d) => char::from_u32('٠' as u32 + d).unwrap(),
            None => ch,
        })
        .collect();
    let mut variants = vec![
        serial.clone(),
        serial.to_lowercase(),
        bare.clone(),
        bare[2..].to_string(),
        format!(" {} ", serial.replace('-', " ")),
        serial.replace('-', "–"),
        arabic,
    ];
    if bare.contains('0') {
        variants.push(serial.replace('0', "O"));
    }
    if bare[2..].contains('1') {
        variants.push(serial.replace('1', "l"));
        variants.push(serial.replace('1', "I"));
    }
    for (i, v) in variants.iter().enumerate() {
        let r = verify(&f, v, &format!("10.41.0.{i}")).await;
        assert_eq!(r.status, StatusCode::OK, "{v:?}: {}", r.text);
        assert_eq!(r.json["serial"], json!(serial), "{v:?}");
    }
}

/// 30 requests a minute per client; the 31st is 429 (with the same headers); another client
/// is not affected.
#[tokio::test]
async fn per_client_limit() {
    let Some(f) = Fx::new().await else { return };
    for i in 0..30 {
        let r = verify(&f, "AF-00000-00000", "10.42.0.1").await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "request {i}");
    }
    let r = verify(&f, "AF-00000-00000", "10.42.0.1").await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(r.error(), "too_many_requests");
    assert_private_headers(&r);
    let r = verify(&f, "AF-00000-00000", "10.42.0.2").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

fn decode_qr(png: &[u8]) -> Vec<String> {
    let gray = image::load_from_memory(png).unwrap().to_luma8();
    let mut prepared = rqrr::PreparedImage::prepare(gray);
    prepared
        .detect_grids()
        .iter()
        .filter_map(|g| g.decode().ok().map(|(_, s)| s))
        .collect()
}

/// Phase 4 "done": the QR code on a downloaded certificate opens a page that confirms it.
/// `AF018_SAVE_DIR` keeps the PNG for a look.
#[tokio::test]
async fn downloaded_qr_leads_to_a_valid_answer() {
    let Some(f) = Fx::new().await else { return };
    let t = f.published_template(false).await;
    // AF-047: handed over at once, so the student can download it.
    let mut b = body(t, Some(f.r1), f.id(St1), None);
    b["release"] = json!(true);
    let c = f.post("/api/certificates", b, A).await;
    assert_eq!(c.status, StatusCode::CREATED, "{}", c.text);
    let id = c.json[0]["id"].as_str().unwrap().to_string();
    let serial = c.json[0]["serial"].as_str().unwrap().to_string();
    let (s, _, png) = f
        .raw(
            Method::GET,
            &format!("/api/certificates/{id}/file.png"),
            vec![],
            "",
            Some(St1),
            &[],
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    if let Ok(dir) = std::env::var("AF018_SAVE_DIR") {
        std::fs::write(
            std::path::Path::new(&dir).join("issued-certificate.png"),
            &png,
        )
        .unwrap();
    }
    let codes = decode_qr(&png);
    let want = format!("{}/c/{serial}", f.cfg.public_base_url.trim_end_matches('/'));
    assert_eq!(codes, vec![want.clone()]);
    let scanned = want.rsplit('/').next().unwrap();
    let r = verify(&f, scanned, "10.43.0.1").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["status"], json!("valid"));
    assert_eq!(r.json["printed_name"], c.json[0]["printed_name"]);
}
