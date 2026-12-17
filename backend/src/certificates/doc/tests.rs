use super::*;
use serde_json::json;

fn sample_json() -> serde_json::Value {
    json!({
        "v": 1,
        "page": { "width_mm": 297, "height_mm": 210, "background_color": "#FFFFFF",
                  "background": { "asset_id": "6f1c2a52-8a43-4d2e-9c1e-3c4b5a6d7e8f", "fit": "cover" } },
        "digits": "arabic_indic",
        "elements": [
            { "id": "t1", "type": "text", "x": 20, "y": 78, "w": 257, "h": 22,
              "text": "{{student_full_name}}", "font": "Amiri", "weight": 700, "size_pt": 34, "min_size_pt": 16,
              "color": "#8A6200", "align": "center", "direction": "rtl", "line_height": 1.5,
              "max_lines": 1, "shrink": true, "opacity": 1 },
            { "id": "i1", "type": "image", "role": "signature", "asset_id": "0b8f8f3e-1d2c-4b5a-8e7f-9a0b1c2d3e4f",
              "x": 40, "y": 160, "w": 50, "h": 22, "fit": "contain", "opacity": 1 },
            { "id": "q1", "type": "qr", "x": 255, "y": 168, "size": 26, "color": "#1A1A1A", "background": "#FFFFFF" },
            { "id": "l1", "type": "line", "x": 40, "y": 184, "w": 50, "thickness": 0.4, "color": "#1A1A1A" }
        ]
    })
}

fn sample() -> CertificateDoc {
    CertificateDoc::from_json(&sample_json()).expect("plan example parses")
}

fn errors_of(doc: &CertificateDoc) -> Vec<DocError> {
    doc.validate(ValidateOptions::default())
        .err()
        .unwrap_or_default()
}

fn has_error(doc: &CertificateDoc, code: &str, path: &str) -> bool {
    errors_of(doc)
        .iter()
        .any(|e| e.code == code && e.path == path)
}

fn text_mut(doc: &mut CertificateDoc, i: usize) -> &mut TextElement {
    match &mut doc.elements[i] {
        Element::Text(t) => t,
        _ => panic!("not text"),
    }
}

#[test]
fn the_plan_example_document_is_valid_and_round_trips() {
    let doc = sample();
    assert_eq!(doc.validate(ValidateOptions::default()), Ok(()));
    assert_eq!(doc.validate_publishable(ValidateOptions::default()), Ok(()));
    let back: CertificateDoc = serde_json::from_value(serde_json::to_value(&doc).unwrap()).unwrap();
    assert_eq!(back, doc);
    assert_eq!(doc.asset_ids().len(), 2);
}

#[test]
fn defaults_fill_omitted_fields() {
    let doc = CertificateDoc::from_json(&json!({
        "v": 1,
        "page": { "width_mm": 297, "height_mm": 210 },
        "elements": [ { "id": "t", "type": "text", "x": 10, "y": 10, "w": 277, "h": 20,
                        "text": "شهادة", "size_pt": 30 } ]
    }))
    .unwrap();
    assert_eq!(doc.digits, Digits::ArabicIndic);
    assert_eq!(doc.page.background_color, "#FFFFFF");
    let Element::Text(t) = &doc.elements[0] else {
        panic!()
    };
    assert_eq!(t.align, Align::Center, "centred by default");
    assert_eq!(t.direction, Direction::Rtl, "right-to-left by default");
    assert_eq!(t.font, "Amiri");
    assert_eq!(t.weight, 400);
    assert_eq!(t.max_lines, 1);
    assert_eq!(t.effective_min_size_pt(), 15.0);
    assert!(
        !t.effective_shrink(),
        "no name placeholder: no shrink by default"
    );
    assert_eq!(doc.validate(ValidateOptions::default()), Ok(()));
}

#[test]
fn shrink_is_on_by_default_for_name_blocks() {
    let mut doc = sample();
    let t = text_mut(&mut doc, 0);
    t.shrink = None;
    assert!(t.effective_shrink());
    t.text = "{{room_name}}".into();
    assert!(!t.effective_shrink());
    t.text = "الطالبة {{teacher_name}}".into();
    assert!(t.effective_shrink());
}

#[test]
fn unknown_fields_are_refused_everywhere() {
    for path in [
        "/extra",
        "/page/extra",
        "/page/background/extra",
        "/elements/0/extra",
        "/elements/1/extra",
        "/elements/2/extra",
        "/elements/3/extra",
    ] {
        let mut v = sample_json();
        let (parent, _) = path.rsplit_once('/').unwrap();
        let target = if parent.is_empty() {
            &mut v
        } else {
            v.pointer_mut(parent).unwrap()
        };
        target
            .as_object_mut()
            .unwrap()
            .insert("extra".into(), json!(1));
        assert!(CertificateDoc::from_json(&v).is_err(), "{path} accepted");
    }
    let mut v = sample_json();
    v["elements"][0]["type"] = json!("video");
    assert!(CertificateDoc::from_json(&v).is_err());
    let mut v = sample_json();
    v["digits"] = json!("roman");
    assert!(CertificateDoc::from_json(&v).is_err());
}

/// A change applied to the sample document.
type Change = Box<dyn Fn(&mut CertificateDoc)>;

#[test]
fn ranges_are_checked() {
    let cases: Vec<(&str, Change)> = vec![
        ("v", Box::new(|d| d.v = 2)),
        ("page.width_mm", Box::new(|d| d.page.width_mm = 99.0)),
        ("page.height_mm", Box::new(|d| d.page.height_mm = 601.0)),
        ("page.width_mm", Box::new(|d| d.page.width_mm = f64::NAN)),
        (
            "page.background_color",
            Box::new(|d| d.page.background_color = "#FFF".into()),
        ),
        (
            "elements[0].size_pt",
            Box::new(|d| text_mut(d, 0).size_pt = 5.9),
        ),
        (
            "elements[0].size_pt",
            Box::new(|d| text_mut(d, 0).size_pt = 201.0),
        ),
        (
            "elements[0].min_size_pt",
            Box::new(|d| text_mut(d, 0).min_size_pt = Some(40.0)),
        ),
        (
            "elements[0].min_size_pt",
            Box::new(|d| text_mut(d, 0).min_size_pt = Some(5.0)),
        ),
        (
            "elements[0].line_height",
            Box::new(|d| text_mut(d, 0).line_height = 0.9),
        ),
        (
            "elements[0].line_height",
            Box::new(|d| text_mut(d, 0).line_height = 3.1),
        ),
        (
            "elements[0].max_lines",
            Box::new(|d| text_mut(d, 0).max_lines = 0),
        ),
        (
            "elements[0].max_lines",
            Box::new(|d| text_mut(d, 0).max_lines = 13),
        ),
        (
            "elements[0].opacity",
            Box::new(|d| text_mut(d, 0).opacity = 1.01),
        ),
        (
            "elements[0].color",
            Box::new(|d| text_mut(d, 0).color = "red".into()),
        ),
        (
            "elements[0].font",
            Box::new(|d| text_mut(d, 0).font = "Arial".into()),
        ),
        (
            "elements[0].weight",
            Box::new(|d| text_mut(d, 0).weight = 600),
        ),
        ("elements[0].w", Box::new(|d| text_mut(d, 0).w = 0.0)),
        ("elements[0].x", Box::new(|d| text_mut(d, 0).x = 5000.0)),
        (
            "elements[0].text",
            Box::new(|d| text_mut(d, 0).text = "ب".repeat(2001)),
        ),
        (
            "elements[0].id",
            Box::new(|d| text_mut(d, 0).id = "a b".into()),
        ),
        (
            "elements[1].id",
            Box::new(|d| {
                if let Element::Image(i) = &mut d.elements[1] {
                    i.id = "t1".into()
                }
            }),
        ),
        (
            "elements[1].opacity",
            Box::new(|d| {
                if let Element::Image(i) = &mut d.elements[1] {
                    i.opacity = -0.1
                }
            }),
        ),
        (
            "elements[2].size",
            Box::new(|d| {
                if let Element::Qr(q) = &mut d.elements[2] {
                    q.size = 17.9
                }
            }),
        ),
        (
            "elements[2].color",
            Box::new(|d| {
                // Gold on cream: too little contrast for phones.
                if let Element::Qr(q) = &mut d.elements[2] {
                    q.color = "#C8A951".into();
                    q.background = "#FFF8E7".into()
                }
            }),
        ),
        (
            "elements[2].color",
            Box::new(|d| {
                // Inverted (light modules on dark) is refused too.
                if let Element::Qr(q) = &mut d.elements[2] {
                    q.color = "#FFFFFF".into();
                    q.background = "#000000".into()
                }
            }),
        ),
        (
            "elements[3].thickness",
            Box::new(|d| {
                if let Element::Line(l) = &mut d.elements[3] {
                    l.thickness = 0.05
                }
            }),
        ),
        (
            "elements[3].thickness",
            Box::new(|d| {
                if let Element::Line(l) = &mut d.elements[3] {
                    l.thickness = 5.5
                }
            }),
        ),
    ];
    for (path, change) in cases {
        let mut doc = sample();
        change(&mut doc);
        assert!(
            has_error(&doc, "certificate_invalid_doc", path),
            "{path}: {:?}",
            errors_of(&doc)
        );
    }
    // Boundary values are accepted.
    let mut doc = sample();
    doc.page.width_mm = 100.0;
    doc.page.height_mm = 600.0;
    text_mut(&mut doc, 0).size_pt = 6.0;
    text_mut(&mut doc, 0).min_size_pt = Some(6.0);
    text_mut(&mut doc, 0).max_lines = 12;
    text_mut(&mut doc, 0).line_height = 3.0;
    if let Element::Qr(q) = &mut doc.elements[2] {
        q.size = 18.0;
    }
    assert_eq!(doc.validate(ValidateOptions::default()), Ok(()));
}

#[test]
fn at_most_sixty_elements() {
    let mut doc = sample();
    let Element::Line(line) = doc.elements[3].clone() else {
        panic!()
    };
    doc.elements.clear();
    for i in 0..60 {
        let mut l = line.clone();
        l.id = format!("l{i}");
        doc.elements.push(Element::Line(l));
    }
    assert_eq!(doc.validate(ValidateOptions::default()), Ok(()));
    let mut l = line;
    l.id = "l60".into();
    doc.elements.push(Element::Line(l));
    assert!(has_error(&doc, "certificate_invalid_doc", "elements"));
}

#[test]
fn placeholders_are_parsed_and_unknown_ones_refused() {
    let segs = parse_template("الطالبة {{student_full_name}} رقم {{ serial }}.");
    assert_eq!(
        segs,
        vec![
            Segment::Literal("الطالبة "),
            Segment::Placeholder(placeholder("student_full_name").unwrap()),
            Segment::Literal(" رقم "),
            Segment::Placeholder(placeholder("serial").unwrap()),
            Segment::Literal("."),
        ]
    );
    assert_eq!(parse_template("بلا حقول"), vec![Segment::Literal("بلا حقول")]);
    // A lone `{{` is plain text.
    assert_eq!(parse_template("a {{ b"), vec![Segment::Literal("a {{ b")]);

    let mut doc = sample();
    text_mut(&mut doc, 0).text = "{{student_name}}".into();
    assert!(has_error(
        &doc,
        "certificate_unknown_placeholder",
        "elements[0].text"
    ));
    text_mut(&mut doc, 0).text = "{{Serial}}".into();
    assert!(has_error(
        &doc,
        "certificate_unknown_placeholder",
        "elements[0].text"
    ));
    text_mut(&mut doc, 0).text = "{{ serial }}".into();
    assert_eq!(doc.validate(ValidateOptions::default()), Ok(()));
}

#[test]
fn every_documented_placeholder_is_listed() {
    let keys: Vec<&str> = PLACEHOLDERS.iter().map(|p| p.key).collect();
    assert_eq!(
        keys,
        [
            "student_full_name",
            "student_short_name",
            "teacher_full_name",
            "teacher_name",
            "room_name",
            "course_name",
            "course_surah",
            "academic_year",
            "achievement",
            "grade",
            "date_hijri",
            "date_gregorian",
            "date_gregorian_numeric",
            "serial",
            "verify_url"
        ]
    );
    // Digits-and-Latin values use LRI, names and free text FSI (rule 4).
    for key in ["serial", "date_gregorian_numeric", "verify_url"] {
        assert_eq!(placeholder(key).unwrap().isolation, Isolation::Ltr, "{key}");
    }
    for key in [
        "student_full_name",
        "room_name",
        "achievement",
        "date_hijri",
    ] {
        assert_eq!(
            placeholder(key).unwrap().isolation,
            Isolation::FirstStrong,
            "{key}"
        );
    }
}

#[test]
fn registries_serialise_as_plain_data() {
    let v = serde_json::to_value(PLACEHOLDERS).unwrap();
    assert_eq!(v[0]["key"], "student_full_name");
    assert_eq!(v[0]["isolation"], "first_strong");
    assert_eq!(v[2]["requires"], "room");
    assert!(v[0].get("requires").is_none());
    // AF-049 phase B3 (A5): the مقرر's three fields need a course series.
    for key in ["course_name", "course_surah", "academic_year"] {
        let p = v
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["key"] == key)
            .unwrap();
        assert_eq!(p["requires"], "course", "{key}");
        assert_eq!(p["isolation"], "first_strong", "{key}");
    }
    let f = serde_json::to_value(FONT_FAMILIES).unwrap();
    assert_eq!(f[0]["family"], "Amiri");
    assert_eq!(f[0]["weights"], json!([400, 700]));
    assert_eq!(f.as_array().unwrap().len(), 6);
}

#[test]
fn every_registry_font_resolves_to_its_bundled_face() {
    for fam in FONT_FAMILIES {
        for &w in fam.weights {
            let face = crate::fonts::bundled_face(fam.family, w)
                .unwrap_or_else(|| panic!("{} {w} not bundled", fam.family));
            let id = crate::fonts::query_face(fam.family, w).unwrap();
            assert_eq!(
                crate::fonts::font_db().face(id).unwrap().post_script_name,
                face.post_script_name
            );
        }
    }
}

#[test]
fn ijazah_words_are_refused_with_and_without_tashkeel() {
    let refused = [
        "إجازة في التجويد",
        "شهادة إِجَازَة",
        "إجـــازة", // tatweel
        "اجازة",
        "إجازه",
        "الإجازة القرآنية",
        "والإجازة",
        "طالبة مجازة",
        "مُجَازٌ",
        "أُجيزت الطالبة",
        "أجزت فلانة",
        "بالسند المتصل",
        "قرأت بالسند",
        "السَّنَد المتّصل",
        "Ijazah in Tajweed",
        "an IJAZA",
        "idjaza",
        "with sanad",
    ];
    for text in refused {
        assert!(find_ijazah_word(text).is_some(), "{text} passed");
        let mut doc = sample();
        text_mut(&mut doc, 0).text = text.into();
        assert!(
            has_error(&doc, "certificate_ijazah_wording", "elements[0].text"),
            "{text}"
        );
        assert!(check_free_text("name", text, ValidateOptions::default()).is_err());
    }
    let allowed = [
        "شهادة إتمام",
        "تشهد منصة عفيفة بأن الطالبة أتمّت حفظ جزء عمّ",
        "سند",          // the word alone is not on the list
        "مجازي",        // not a whole-word match
        "إجازات الصيف", // plural of holiday, not on the list
        "Sanadiya",
    ];
    for text in allowed {
        assert_eq!(find_ijazah_word(text), None, "{text} refused");
    }
}

#[test]
fn ijazah_check_ignores_names_and_can_be_switched_off() {
    // Placeholders are not checked, only the fixed text around them.
    let mut doc = sample();
    text_mut(&mut doc, 0).text = "{{student_full_name}} — {{achievement}}".into();
    assert_eq!(doc.validate(ValidateOptions::default()), Ok(()));
    text_mut(&mut doc, 0).text = "إجازة {{student_full_name}}".into();
    assert!(doc.validate(ValidateOptions::default()).is_err());
    assert_eq!(
        doc.validate(ValidateOptions {
            block_ijazah_words: false
        }),
        Ok(())
    );
    assert!(check_free_text(
        "achievement",
        "إجازة",
        ValidateOptions {
            block_ijazah_words: false
        }
    )
    .is_ok());
}

#[test]
fn a_template_without_qr_or_serial_cannot_be_published() {
    let mut doc = sample();
    doc.elements.retain(|e| !matches!(e, Element::Qr(_)));
    assert_eq!(
        doc.validate(ValidateOptions::default()),
        Ok(()),
        "a draft may be saved"
    );
    let err = doc
        .validate_publishable(ValidateOptions::default())
        .unwrap_err();
    assert_eq!(err[0].code, "certificate_not_verifiable");
    // The serial printed as text is enough.
    text_mut(&mut doc, 0).text = "{{student_full_name}} {{serial}}".into();
    assert_eq!(doc.validate_publishable(ValidateOptions::default()), Ok(()));
}

#[test]
fn contrast_ratio_formula() {
    let r = contrast_ratio("#000000", "#FFFFFF").unwrap();
    assert!((r - 21.0).abs() < 0.01);
    assert!((contrast_ratio("#777777", "#777777").unwrap() - 1.0).abs() < 1e-9);
    assert!(contrast_ratio("#1A1A1A", "#FFFFFF").unwrap() > 15.0);
}

#[test]
fn sample_values_cover_every_placeholder() {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    let v = sample_values(today, "afifa.om", false);
    for p in PLACEHOLDERS {
        assert!(!v.get(p.key).is_empty(), "{}", p.key);
    }
    // Previews use the arithmetic calendar (one day before Umm al-Qura's 3 Rajab here); the
    // date printed on an issued certificate comes from the issue form.
    assert_eq!(v.get("date_hijri"), "2 رجب 1448 هـ");
    assert_eq!(v.get("date_gregorian"), "12 ديسمبر 2026 م");
    assert_eq!(v.get("date_gregorian_numeric"), "2026-12-12");
    assert_eq!(v.get("verify_url"), "afifa.om/c/AF-SAMPL-E0000");
    let long = sample_values(today, "afifa.om", true);
    assert_eq!(long.get("student_full_name").chars().count(), 83);
}
