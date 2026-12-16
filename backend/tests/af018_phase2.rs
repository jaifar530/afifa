// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-018 phase 2: templates, images, fonts, starters and the builder preview (plan sections
//! 3, 5, 8.3 and 11 "Phase 2"; the contract's answer shapes).
//!
//! Needs `TEST_DATABASE_URL`; without it the tests pass without checking.

mod af018;
mod common;

use std::time::Instant;

use af018::*;
use axum::http::{Method, StatusCode};
use base64::Engine;
use serde_json::{json, Value};

/// Only the admin manages templates and images: teachers, supervisors and students get 403
/// on every such endpoint.
#[tokio::test]
async fn staff_endpoints_are_admin_only() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let tid = f.template_with_doc(simple_doc(), false, false).await;
        let (_, up) = f.upload(png(20, 20, [1, 2, 3]), "image", A).await;
        let aid = uuid(&up["id"]);
        let cases: Vec<(Method, String, Option<Value>)> = vec![
            (Method::GET, "/api/certificate-fonts".into(), None),
            (Method::GET, "/api/certificate-assets".into(), None),
            (Method::GET, format!("/api/certificate-assets/{aid}"), None),
            (
                Method::DELETE,
                format!("/api/certificate-assets/{aid}"),
                None,
            ),
            (
                Method::POST,
                "/api/certificate-templates".into(),
                Some(json!({"name": "x", "kind": "completion"})),
            ),
            (
                Method::GET,
                format!("/api/certificate-templates/{tid}"),
                None,
            ),
            (
                Method::PUT,
                format!("/api/certificate-templates/{tid}"),
                Some(
                    json!({"name": "x", "kind": "completion", "teachers_can_issue": false, "doc": simple_doc(), "version": 1}),
                ),
            ),
            (
                Method::DELETE,
                format!("/api/certificate-templates/{tid}"),
                None,
            ),
            (
                Method::POST,
                format!("/api/certificate-templates/{tid}/publish"),
                Some(json!({})),
            ),
            (
                Method::POST,
                format!("/api/certificate-templates/{tid}/archive"),
                Some(json!({})),
            ),
            (
                Method::POST,
                format!("/api/certificate-templates/{tid}/duplicate"),
                Some(json!({})),
            ),
            (
                Method::GET,
                format!("/api/certificate-templates/{tid}/preview.pdf"),
                None,
            ),
            (
                Method::POST,
                "/api/certificate-templates/from-starter".into(),
                Some(json!({"starter": "blank", "name": "x", "kind": "completion"})),
            ),
            (
                Method::POST,
                "/api/certificate-templates/preview".into(),
                Some(json!({"doc": simple_doc()})),
            ),
        ];
        for who in [T1, S1, St1] {
            for (m, uri, body) in &cases {
                let r = f.req(m.clone(), uri, body.clone(), who).await;
                assert_eq!(
                    r.status,
                    StatusCode::FORBIDDEN,
                    "{who:?} {m} {uri}: {}",
                    r.text
                );
            }
            // The upload as well (raw body).
            let (status, _) = f.upload(png(21, 21, [1, 2, 3]), "image", who).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{who:?} upload");
        }
        // The student may not even list templates; a teacher may (her scoped list).
        assert_eq!(
            f.get("/api/certificate-templates", St1).await.status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            f.get("/api/certificate-templates", T1).await.status,
            StatusCode::OK
        );
        // Nothing was changed by the refused calls.
        let t = f.get(&format!("/api/certificate-templates/{tid}"), A).await;
        assert_eq!(t.json["status"], json!("draft"));
        assert_eq!(t.json["version"], json!(1));
    })
    .await;
}

#[tokio::test]
async fn template_crud_shapes_and_version_conflict() {
    let Some(f) = Fx::new().await else { return };
    let r = f
        .post(
            "/api/certificate-templates",
            json!({ "name": "  شهادة الحفظ  ", "kind": "memorization", "doc": simple_doc() }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
    let keys: Vec<&str> = r
        .json
        .as_object()
        .unwrap()
        .keys()
        .map(|k| k.as_str())
        .collect();
    for k in [
        "id",
        "name",
        "kind",
        "status",
        "teachers_can_issue",
        "version",
        "doc",
        "created_at",
        "updated_at",
    ] {
        assert!(keys.contains(&k), "missing {k}: {keys:?}");
    }
    assert_eq!(r.json["name"], json!("شهادة الحفظ"));
    assert_eq!(r.json["status"], json!("draft"));
    assert_eq!(r.json["version"], json!(1));
    assert_eq!(r.json["teachers_can_issue"], json!(false));
    let id = uuid(&r.json["id"]);

    // Save: version 1 → 2; the answer is the template with the new version.
    let mut body = json!({ "name": "شهادة الحفظ", "kind": "memorization", "teachers_can_issue": true, "doc": simple_doc(), "version": 1 });
    let s = f
        .put(&format!("/api/certificate-templates/{id}"), body.clone(), A)
        .await;
    assert_eq!(s.status, StatusCode::OK, "{}", s.text);
    assert_eq!(s.json["version"], json!(2));
    assert_eq!(s.json["teachers_can_issue"], json!(true));
    // The same stale version again: 409 with the current version.
    let c = f
        .put(&format!("/api/certificate-templates/{id}"), body.clone(), A)
        .await;
    assert_eq!(c.status, StatusCode::CONFLICT, "{}", c.text);
    assert_eq!(c.error(), "certificate_template_conflict");
    assert_eq!(c.json["version"], json!(2));
    body["version"] = json!(2);
    body["name"] = json!("اسم جديد");
    assert_eq!(
        f.put(&format!("/api/certificate-templates/{id}"), body, A)
            .await
            .json["version"],
        json!(3)
    );

    // The list has no document and carries the counts and the fields used.
    let l = f.get("/api/certificate-templates", A).await;
    let item = l
        .json
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == json!(id.to_string()))
        .unwrap()
        .clone();
    assert!(item.get("doc").is_none(), "{item}");
    assert_eq!(item["issued_count"], json!(0));
    assert_eq!(
        item["placeholders"],
        json!(["student_full_name", "achievement"])
    );
    for k in [
        "id",
        "name",
        "kind",
        "status",
        "teachers_can_issue",
        "version",
        "issued_count",
        "updated_at",
    ] {
        assert!(item.get(k).is_some(), "list item lacks {k}");
    }

    // Duplicate: a draft «… (نسخة)» with the same document.
    let d = f
        .post(
            &format!("/api/certificate-templates/{id}/duplicate"),
            json!({}),
            A,
        )
        .await;
    assert_eq!(d.status, StatusCode::CREATED, "{}", d.text);
    assert_eq!(d.json["name"], json!("اسم جديد (نسخة)"));
    assert_eq!(d.json["status"], json!("draft"));
    assert_eq!(
        d.json["doc"],
        f.get(&format!("/api/certificate-templates/{id}"), A)
            .await
            .json["doc"]
    );

    // Archive and delete (no certificate was issued from it).
    let a = f
        .post(
            &format!("/api/certificate-templates/{id}/archive"),
            json!({}),
            A,
        )
        .await;
    assert_eq!(a.json["status"], json!("archived"));
    assert_eq!(
        f.delete(&format!("/api/certificate-templates/{id}"), A)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        f.get(&format!("/api/certificate-templates/{id}"), A)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // Bad kind, empty name.
    let b = f
        .post(
            "/api/certificate-templates",
            json!({ "name": "x", "kind": "ijazah" }),
            A,
        )
        .await;
    assert_eq!(
        (b.status, b.error()),
        (StatusCode::BAD_REQUEST, "invalid_kind")
    );
    let b = f
        .post(
            "/api/certificate-templates",
            json!({ "name": "  ", "kind": "completion" }),
            A,
        )
        .await;
    assert_eq!(
        (b.status, b.error()),
        (StatusCode::BAD_REQUEST, "invalid_name")
    );
}

/// Wording and document checks on save: ijazah words (name and text, with tashkeel),
/// unknown fields, ranges with their path, unknown images.
#[tokio::test]
async fn documents_are_checked_on_save() {
    let Some(f) = Fx::new().await else { return };
    let r = f
        .post(
            "/api/certificate-templates",
            json!({ "name": "شهادة إِجَازَة", "kind": "completion" }),
            A,
        )
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::BAD_REQUEST, "certificate_ijazah_wording"),
        "{}",
        r.text
    );
    assert_eq!(r.json["path"], json!("name"));

    let mut doc = simple_doc();
    doc["elements"][1]["text"] = json!("أُجيزت الطالبة {{achievement}}");
    let r = f
        .post(
            "/api/certificate-templates",
            json!({ "name": "x", "kind": "completion", "doc": doc }),
            A,
        )
        .await;
    assert_eq!(r.error(), "certificate_ijazah_wording", "{}", r.text);
    assert_eq!(r.json["path"], json!("elements[1].text"));

    let mut doc = simple_doc();
    doc["elements"][1]["text"] = json!("{{student_name}}");
    let r = f
        .post(
            "/api/certificate-templates",
            json!({ "name": "x", "kind": "completion", "doc": doc }),
            A,
        )
        .await;
    assert_eq!(r.error(), "certificate_unknown_placeholder", "{}", r.text);

    let mut doc = simple_doc();
    doc["elements"][0]["size_pt"] = json!(500);
    let r = f
        .post(
            "/api/certificate-templates",
            json!({ "name": "x", "kind": "completion", "doc": doc }),
            A,
        )
        .await;
    assert_eq!(r.error(), "certificate_invalid_doc", "{}", r.text);
    assert_eq!(r.json["path"], json!("elements[0].size_pt"));

    let mut doc = simple_doc();
    doc["elements"][0]["colour"] = json!("#000000");
    let r = f
        .post(
            "/api/certificate-templates",
            json!({ "name": "x", "kind": "completion", "doc": doc }),
            A,
        )
        .await;
    assert_eq!(
        r.error(),
        "certificate_invalid_doc",
        "unknown field: {}",
        r.text
    );

    let mut doc = simple_doc();
    doc["page"]["background"] = json!({ "asset_id": uuid::Uuid::new_v4() });
    let r = f
        .post(
            "/api/certificate-templates",
            json!({ "name": "x", "kind": "completion", "doc": doc }),
            A,
        )
        .await;
    assert_eq!(r.error(), "certificate_invalid_doc", "{}", r.text);
    assert_eq!(r.json["path"], json!("page.background.asset_id"));
}

/// Publishing needs a QR code or the serial, and no missing glyph; a published template must
/// stay publishable when saved.
#[tokio::test]
async fn publish_checks() {
    let Some(f) = Fx::new().await else { return };
    let mut no_qr = simple_doc();
    no_qr["elements"].as_array_mut().unwrap().pop();
    let id = f.template_with_doc(no_qr.clone(), false, false).await;
    let p = f
        .post(
            &format!("/api/certificate-templates/{id}/publish"),
            json!({}),
            A,
        )
        .await;
    assert_eq!(
        (p.status, p.error()),
        (StatusCode::BAD_REQUEST, "certificate_not_verifiable"),
        "{}",
        p.text
    );

    // `{{serial}}` alone is enough.
    let mut serial_only = no_qr.clone();
    serial_only["elements"][1]["text"] = json!("{{achievement}} — {{serial}}");
    let id = f.template_with_doc(serial_only, false, false).await;
    let p = f
        .post(
            &format!("/api/certificate-templates/{id}/publish"),
            json!({}),
            A,
        )
        .await;
    assert_eq!(p.status, StatusCode::OK, "{}", p.text);
    assert_eq!(p.json["status"], json!("published"));
    // Saving it without the QR and the serial is refused while it is published.
    let body = json!({ "name": "x", "kind": "completion", "teachers_can_issue": false, "doc": no_qr, "version": p.json["version"] });
    let s = f
        .put(&format!("/api/certificate-templates/{id}"), body, A)
        .await;
    assert_eq!(s.error(), "certificate_not_verifiable", "{}", s.text);

    // A character no bundled font has.
    let mut glyphs = simple_doc();
    glyphs["elements"][1]["text"] = json!("{{achievement}} 漢字");
    let id = f.template_with_doc(glyphs, false, false).await;
    let p = f
        .post(
            &format!("/api/certificate-templates/{id}/publish"),
            json!({}),
            A,
        )
        .await;
    assert_eq!(
        (p.status, p.error()),
        (StatusCode::BAD_REQUEST, "certificate_invalid_doc"),
        "{}",
        p.text
    );
    assert_eq!(p.json["path"], json!("elements[1].text"));
    assert_eq!(p.json["missing_glyphs"], json!(["漢", "字"]));
    let t = f.get(&format!("/api/certificate-templates/{id}"), A).await;
    assert_eq!(t.json["status"], json!("draft"));
}

/// Upload limits and bad files; deduplication; delete only when unused.
#[tokio::test]
async fn image_uploads() {
    let Some(f) = Fx::new().await else { return };
    // The same bytes twice: one row, same id (201 the first time unless an earlier run
    // stored them already).
    let bytes = png(64, 32, [10, 120, 200]);
    let (s1, a1) = f.upload(bytes.clone(), "image", A).await;
    assert!(
        s1 == StatusCode::CREATED || s1 == StatusCode::OK,
        "{s1} {a1}"
    );
    assert_eq!(a1["width_px"], json!(64));
    assert_eq!(a1["height_px"], json!(32));
    assert_eq!(a1["mime"], json!("image/png"));
    assert_eq!(a1["byte_size"], json!(bytes.len()));
    let (s2, a2) = f.upload(bytes.clone(), "background", A).await;
    assert_eq!(s2, StatusCode::OK);
    assert_eq!(a1["id"], a2["id"]);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM certificate_assets WHERE id = $1")
        .bind(uuid(&a1["id"]))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
    // JPEG is accepted.
    let (s, j) = f.upload(photo_jpeg(120, 80, 7), "background", A).await;
    assert!(s.is_success(), "{s} {j}");
    assert_eq!(j["mime"], json!("image/jpeg"));

    // Refusals.
    let (s, e) = f
        .upload(b"GIF89a\x01\x00\x01\x00".to_vec(), "image", A)
        .await;
    assert_eq!(
        (s, e["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("certificate_asset_invalid"))
    );
    assert_eq!(e["reason"], json!("format"));
    let full = noise_png(200, 200);
    let (s, e) = f.upload(full[..full.len() / 2].to_vec(), "image", A).await;
    assert_eq!(
        (s, e["reason"].as_str()),
        (StatusCode::BAD_REQUEST, Some("decode")),
        "{e}"
    );
    let (s, e) = f.upload(Vec::new(), "image", A).await;
    assert_eq!(
        (s, e["reason"].as_str()),
        (StatusCode::BAD_REQUEST, Some("empty"))
    );
    let (s, e) = f.upload(png(6001, 2, [0, 0, 0]), "image", A).await;
    assert_eq!(
        (s, e["error"].as_str()),
        (
            StatusCode::PAYLOAD_TOO_LARGE,
            Some("certificate_asset_too_large")
        )
    );
    assert_eq!(e["reason"], json!("dimensions"));
    // 4 MB for an image, 12 MB for a background (route body limit above that).
    let big = noise_png(1250, 1250); // about 4.7 MB
    assert!(
        big.len() > 4 * 1024 * 1024 && big.len() < 12 * 1024 * 1024,
        "{}",
        big.len()
    );
    let (s, e) = f.upload(big, "image", A).await;
    assert_eq!(
        (s, e["reason"].as_str()),
        (StatusCode::PAYLOAD_TOO_LARGE, Some("bytes")),
        "{e}"
    );
    let (s, e) = f
        .upload(vec![0x89; 13 * 1024 * 1024], "background", A)
        .await;
    assert_eq!(
        (s, e["error"].as_str()),
        (
            StatusCode::PAYLOAD_TOO_LARGE,
            Some("certificate_asset_too_large")
        ),
        "{e}"
    );
    let (s, e) = f.upload(png(2, 2, [0, 0, 0]), "frame", A).await;
    assert_eq!(
        (s, e["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_use"))
    );

    // The list, then the bytes back.
    let l = f.get("/api/certificate-assets", A).await;
    let row = l
        .json
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == a1["id"])
        .unwrap()
        .clone();
    for k in [
        "id",
        "width_px",
        "height_px",
        "mime",
        "byte_size",
        "original_name",
        "created_at",
    ] {
        assert!(row.get(k).is_some(), "{k}");
    }
    let (s, h, back) = f
        .raw(
            Method::GET,
            &format!("/api/certificate-assets/{}", a1["id"].as_str().unwrap()),
            vec![],
            "",
            Some(A),
            &[],
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(back, bytes);
    assert_eq!(h["content-type"], "image/png");

    // In use by a template: 409; unused: 204 then 404.
    let used = noise_png(30, 30);
    let (_, u) = f.upload(used, "image", A).await;
    let mut doc = simple_doc();
    doc["elements"].as_array_mut().unwrap().push(json!({
        "id": "logo", "type": "image", "asset_id": u["id"], "x": 10, "y": 10, "w": 20, "h": 20
    }));
    f.template_with_doc(doc, false, false).await;
    let d = f
        .delete(
            &format!("/api/certificate-assets/{}", u["id"].as_str().unwrap()),
            A,
        )
        .await;
    assert_eq!(
        (d.status, d.error()),
        (StatusCode::CONFLICT, "certificate_asset_in_use")
    );
    let (_, free) = f.upload(noise_png(31, 31), "image", A).await;
    let uri = format!("/api/certificate-assets/{}", free["id"].as_str().unwrap());
    assert_eq!(f.delete(&uri, A).await.status, StatusCode::NO_CONTENT);
    assert_eq!(f.get(&uri, A).await.status, StatusCode::NOT_FOUND);
}

/// `CERTIFICATE_ASSETS_MAX_TOTAL_MB`: an upload that would pass the total is refused (and not
/// stored). The cap is set at or below what the test database already holds.
#[tokio::test]
async fn total_image_cap() {
    let Some(probe) = Fx::new().await else { return };
    let used: i64 =
        sqlx::query_scalar("SELECT COALESCE(SUM(byte_size), 0)::BIGINT FROM certificate_assets")
            .fetch_one(&probe.pool)
            .await
            .unwrap();
    let mut cfg = common::default_config();
    cfg.certificates.assets_max_total_mb = ((used / (1024 * 1024)) as u64).max(1);
    let f = Fx::with_config(cfg).await.unwrap();
    let bytes = noise_png(700, 700); // about 1.5 MB, new bytes
    let (s, e) = f.upload(bytes, "background", A).await;
    assert_eq!(
        (s, e["reason"].as_str()),
        (StatusCode::PAYLOAD_TOO_LARGE, Some("total")),
        "{e}"
    );
}

/// Each starter makes a publishable draft; its images are stored once.
#[tokio::test]
async fn starters_create_publishable_drafts() {
    let Some(f) = Fx::new().await else { return };
    let mut backgrounds = Vec::new();
    for starter in ["classic", "modern", "blank"] {
        for round in 0..2 {
            let r = f
                .post(
                    "/api/certificate-templates/from-starter",
                    json!({ "starter": starter, "name": format!("{starter} {round}"), "kind": "appreciation" }),
                    A,
                )
                .await;
            assert_eq!(r.status, StatusCode::CREATED, "{}", r.text);
            assert_eq!(r.json["status"], json!("draft"));
            assert_eq!(r.json["kind"], json!("appreciation"));
            let bg = r.json["doc"]["page"]["background"]["asset_id"].clone();
            if starter == "blank" {
                assert!(bg.is_null());
            } else {
                backgrounds.push((starter, bg));
            }
            let id = uuid(&r.json["id"]);
            let p = f
                .post(
                    &format!("/api/certificate-templates/{id}/publish"),
                    json!({}),
                    A,
                )
                .await;
            assert_eq!(p.status, StatusCode::OK, "{starter}: {}", p.text);
        }
    }
    // The second use of a starter refers to the same stored background.
    for s in ["classic", "modern"] {
        let ids: Vec<&Value> = backgrounds
            .iter()
            .filter(|(k, _)| *k == s)
            .map(|(_, v)| v)
            .collect();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], ids[1], "{s}");
    }
    let r = f
        .post(
            "/api/certificate-templates/from-starter",
            json!({ "starter": "fancy", "name": "x", "kind": "completion" }),
            A,
        )
        .await;
    assert_eq!(r.error(), "invalid_starter");
}

#[tokio::test]
async fn fonts_list_with_samples() {
    let Some(f) = Fx::new().await else { return };
    let r = f.get("/api/certificate-fonts", A).await;
    assert_eq!(r.status, StatusCode::OK);
    let list = r.json.as_array().unwrap();
    let families: Vec<&str> = list.iter().map(|x| x["family"].as_str().unwrap()).collect();
    assert_eq!(
        families,
        [
            "Amiri",
            "IBM Plex Sans Arabic",
            "Noto Naskh Arabic",
            "Cairo",
            "Aref Ruqaa",
            "Amiri Quran"
        ]
    );
    for x in list {
        for k in [
            "family",
            "label_ar",
            "label_en",
            "weights",
            "sample_png_base64",
        ] {
            assert!(x.get(k).is_some(), "{k}");
        }
        let png = base64::engine::general_purpose::STANDARD
            .decode(x["sample_png_base64"].as_str().unwrap())
            .unwrap();
        assert!(png.starts_with(b"\x89PNG"), "{}", x["family"]);
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert!(
            img.pixels().any(|p| p[3] > 200),
            "{}: sample is empty",
            x["family"]
        );
    }
}

/// The preview answers the contract shape; its boxes are the document's boxes (millimetres).
#[tokio::test]
async fn preview_boxes_match_the_document() {
    let Some(f) = Fx::new().await else { return };
    let doc = simple_doc();
    let r = f
        .post(
            "/api/certificate-templates/preview",
            json!({ "doc": doc, "width_px": 700 }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(r.json["width_px"], json!(700));
    assert_eq!(r.json["height_px"], json!(495));
    assert_eq!(r.json["errors"], json!([]));
    let png = base64::engine::general_purpose::STANDARD
        .decode(r.json["png_base64"].as_str().unwrap())
        .unwrap();
    let img = image::load_from_memory(&png).unwrap();
    assert_eq!((img.width(), img.height()), (700, 495));
    let boxes = r.json["boxes"].as_array().unwrap();
    assert_eq!(boxes.len(), 3);
    for (b, e) in boxes.iter().zip(doc["elements"].as_array().unwrap()) {
        assert_eq!(b["id"], e["id"]);
        assert_eq!(b["x"].as_f64(), e["x"].as_f64());
        assert_eq!(b["y"].as_f64(), e["y"].as_f64());
        let w = e.get("w").or(e.get("size")).unwrap().as_f64();
        assert_eq!(b["w"].as_f64(), w);
        for k in ["lines", "overflow", "missing_glyphs"] {
            assert!(b.get(k).is_some(), "{k}");
        }
    }
    assert_eq!(boxes[0]["lines"], json!(1));
    assert_eq!(boxes[0]["overflow"], json!(false));
    // The long name wraps onto two lines (max_lines 2) or shrinks.
    let r = f
        .post(
            "/api/certificate-templates/preview",
            json!({ "doc": doc, "long_name": true }),
            A,
        )
        .await;
    let name = &r.json["boxes"][0];
    assert!(
        name["lines"] == json!(2) || name["shrunk"] == json!(true),
        "{name}"
    );
    // A real student's name.
    let r = f
        .post(
            "/api/certificate-templates/preview",
            json!({ "doc": doc, "sample": { "student_id": f.id(St1) } }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    // Wording problems are listed and the image is still drawn; a range error is a 400.
    let mut bad = simple_doc();
    bad["elements"][1]["text"] = json!("إجازة {{achievement}}");
    let r = f
        .post(
            "/api/certificate-templates/preview",
            json!({ "doc": bad }),
            A,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert_eq!(
        r.json["errors"][0]["code"],
        json!("certificate_ijazah_wording")
    );
    assert_eq!(r.json["errors"][0]["path"], json!("elements[1].text"));
    let mut bad = simple_doc();
    bad["elements"][2]["size"] = json!(10);
    let r = f
        .post(
            "/api/certificate-templates/preview",
            json!({ "doc": bad }),
            A,
        )
        .await;
    assert_eq!(
        (r.status, r.error()),
        (StatusCode::BAD_REQUEST, "certificate_invalid_doc")
    );
    assert_eq!(r.json["path"], json!("elements[2].size"));
}

/// The sample PDF (with the «نموذج» mark) and the thumbnail; who may fetch a thumbnail.
#[tokio::test]
async fn sample_pdf_and_thumbnails() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let open = f.published_template(true).await;
        let closed = f.published_template(false).await;
        let draft = f.template_with_doc(simple_doc(), false, true).await;

        let (s, h, pdf) = f
            .raw(
                Method::GET,
                &format!("/api/certificate-templates/{open}/preview.pdf"),
                vec![],
                "",
                Some(A),
                &[],
            )
            .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(h["content-type"], "application/pdf");
        assert!(pdf.starts_with(b"%PDF"));
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 1"));

        let uri = |id: uuid::Uuid| format!("/api/certificate-templates/{id}/thumb.png");
        let (s, h, png) = f
            .raw(Method::GET, &uri(open), vec![], "", Some(A), &[])
            .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(h["cache-control"], "private, max-age=3600");
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!(img.width(), 480);
        let etag = h["etag"].to_str().unwrap().to_string();
        let (s, _, _) = f
            .raw(
                Method::GET,
                &uri(open),
                vec![],
                "",
                Some(A),
                &[("if-none-match", &etag)],
            )
            .await;
        assert_eq!(s, StatusCode::NOT_MODIFIED);
        // A teacher: templates opened to teachers only; a supervisor: any published one.
        for (who, id, want) in [
            (T1, open, StatusCode::OK),
            (T1, closed, StatusCode::NOT_FOUND),
            (T1, draft, StatusCode::NOT_FOUND),
            (S1, closed, StatusCode::OK),
            (S1, draft, StatusCode::NOT_FOUND),
            (St1, open, StatusCode::FORBIDDEN),
        ] {
            let (s, _, _) = f
                .raw(Method::GET, &uri(id), vec![], "", Some(who), &[])
                .await;
            assert_eq!(s, want, "{who:?} {id}");
        }
    })
    .await;
}

/// The template list each issuer sees (contract): teacher — published and opened to
/// teachers; supervisor — every published one.
#[tokio::test]
async fn template_lists_per_role() {
    let Some(f) = Fx::new().await else { return };
    teachers_issue(&f.pool, async {
        let open = f.published_template(true).await.to_string();
        let closed = f.published_template(false).await.to_string();
        let draft = f
            .template_with_doc(simple_doc(), false, true)
            .await
            .to_string();
        let ids = |r: &common::Reply| -> Vec<String> {
            r.json
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["id"].as_str().unwrap().to_string())
                .collect()
        };
        let t = ids(&f.get("/api/certificate-templates", T1).await);
        assert!(t.contains(&open) && !t.contains(&closed) && !t.contains(&draft));
        let s = ids(&f.get("/api/certificate-templates", S1).await);
        assert!(s.contains(&open) && s.contains(&closed) && !s.contains(&draft));
        let a = ids(&f.get("/api/certificate-templates", A).await);
        assert!(a.contains(&open) && a.contains(&closed) && a.contains(&draft));
    })
    .await;
}

/// Preview time with a 3508×2480 background (plan section 5: under 400 ms locally). Run in a
/// release build: `cargo test --release --test af018_phase2 preview_timing -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "timing; run in a release build"]
async fn preview_timing() {
    let Some(f) = Fx::new().await else { return };
    for (label, bytes, mime) in [
        ("JPEG", photo_jpeg(3508, 2480, 42), "image/jpeg"),
        ("PNG", noise_png_big(), "image/png"),
    ] {
        let size = bytes.len();
        let (s, a) = f.upload(bytes, "background", A).await;
        assert!(s.is_success(), "{label} {s} {a}");
        assert_eq!(a["mime"], json!(mime));
        let mut doc = simple_doc();
        doc["page"]["background"] = json!({ "asset_id": a["id"], "fit": "cover" });
        let mut times = Vec::new();
        for _ in 0..6 {
            let t0 = Instant::now();
            let r = f
                .post(
                    "/api/certificate-templates/preview",
                    json!({ "doc": doc }),
                    A,
                )
                .await;
            times.push(t0.elapsed().as_millis());
            assert_eq!(r.status, StatusCode::OK, "{}", r.text);
        }
        println!(
            "{label} background 3508×2480 ({:.1} MB): first preview {} ms (makes the scaled copy), then {:?} ms",
            size as f64 / 1048576.0,
            times[0],
            &times[1..]
        );
        if !cfg!(debug_assertions) {
            assert!(times[1..].iter().all(|t| *t < 400), "{label}: {times:?}");
        }
    }
}

/// A 3508×2480 PNG under the 12 MB cap (about 9 MB, like the spike's): a smooth picture with
/// noise in the low bits, so it does not compress away.
fn noise_png_big() -> Vec<u8> {
    // Fixed bytes: a second run finds the same image (no growth of the test database).
    let seed = 0x5eed_af18u32;
    let img = image::RgbImage::from_fn(3508, 2480, |x, y| {
        let h =
            (x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ seed).wrapping_mul(2654435761);
        let n = (h >> 24) as u8;
        image::Rgb([
            (x / 14) as u8 ^ (n & 7),
            (y / 10) as u8 ^ (n >> 5),
            ((x + y) / 24) as u8,
        ])
    });
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}
