// SPDX-License-Identifier: AGPL-3.0-or-later

//! Built-in starting points for a new template (AF-018 plan, section 5 "Starter templates").
//!
//! They are code, not database rows, so production gets no seeded data. The frame and the band
//! are background images (the document has no frame element): their SVG sources are
//! `assets/certificates/starter-*.svg`, rendered here to PNG at 3508×2480 by resvg. The Afifa
//! logo is the PNG inside `assets/card/logo-ar.svg`. `POST /api/certificate-templates/from-starter`
//! stores both as certificate images (deduplicated by hash) and creates a draft from
//! [`starter_doc`].
//!
//! Every starter is publishable as created: it has a QR code. Texts use feminine forms and no
//! ijazah wording; the name block has `max_lines: 2` and `shrink: true` (plan risk table).

use std::sync::OnceLock;

use base64::Engine;
use resvg::{tiny_skia, usvg};
use serde_json::{json, Value};
use uuid::Uuid;

use super::doc::CertificateDoc;
use super::kind::Kind;

const CLASSIC_SVG: &str = include_str!("../../assets/certificates/starter-classic.svg");
const MODERN_SVG: &str = include_str!("../../assets/certificates/starter-modern.svg");
const LOGO_SVG: &str = include_str!("../../assets/card/logo-ar.svg");

/// Width and height of a rendered starter background (A4 landscape at 300 dpi).
pub const BACKGROUND_PX: (u32, u32) = (3508, 2480);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Starter {
    /// «كلاسيكي»: gold frame and Afifa logo, centred.
    Classic,
    /// «حديث»: blue header band.
    Modern,
    /// «فارغ»: a white page with only the QR code and the serial.
    Blank,
}

impl Starter {
    pub const ALL: [Starter; 3] = [Starter::Classic, Starter::Modern, Starter::Blank];

    pub fn key(self) -> &'static str {
        match self {
            Starter::Classic => "classic",
            Starter::Modern => "modern",
            Starter::Blank => "blank",
        }
    }

    pub fn parse(s: &str) -> Option<Starter> {
        Starter::ALL.into_iter().find(|k| k.key() == s)
    }

    pub fn has_background(self) -> bool {
        !matches!(self, Starter::Blank)
    }

    pub fn has_logo(self) -> bool {
        !matches!(self, Starter::Blank)
    }

    fn svg(self) -> Option<&'static str> {
        match self {
            Starter::Classic => Some(CLASSIC_SVG),
            Starter::Modern => Some(MODERN_SVG),
            Starter::Blank => None,
        }
    }
}

/// The starter's background as PNG bytes (rendered once per process; the bytes are the same
/// on every run, so storing them twice finds the same hash).
pub fn background_png(starter: Starter) -> Option<&'static [u8]> {
    static CLASSIC: OnceLock<Vec<u8>> = OnceLock::new();
    static MODERN: OnceLock<Vec<u8>> = OnceLock::new();
    let cell = match starter {
        Starter::Classic => &CLASSIC,
        Starter::Modern => &MODERN,
        Starter::Blank => return None,
    };
    let svg = starter.svg()?;
    Some(cell.get_or_init(|| render_background(svg)).as_slice())
}

fn render_background(svg: &str) -> Vec<u8> {
    let opt = crate::fonts::usvg_options();
    let tree = usvg::Tree::from_str(svg, &opt).expect("starter background SVG parses");
    let (w, h) = BACKGROUND_PX;
    let mut pixmap = tiny_skia::Pixmap::new(w, h).expect("pixmap");
    let scale = w as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().expect("png encode")
}

/// The Afifa logo (384×384 PNG with transparency), taken from the share card's lockup.
pub fn logo_png() -> &'static [u8] {
    static LOGO: OnceLock<Vec<u8>> = OnceLock::new();
    LOGO.get_or_init(|| {
        let start = LOGO_SVG
            .find("data:image/png;base64,")
            .map(|i| i + "data:image/png;base64,".len())
            .expect("logo-ar.svg holds a PNG");
        let end = start + LOGO_SVG[start..].find('"').expect("end of the data URL");
        base64::engine::general_purpose::STANDARD
            .decode(&LOGO_SVG[start..end])
            .expect("logo base64")
    })
    .as_slice()
}

/// The title printed for a kind.
fn title(kind: Kind) -> &'static str {
    kind.label("ar")
}

/// The opening line and the sentence after the name, per kind.
fn wording(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Completion => (
            "تشهد منصة عفيفة لتعليم القرآن الكريم بأن الطالبة",
            "قد أتمّت {{achievement}}، سائلين الله لها التوفيق والسداد.",
        ),
        Kind::Memorization => (
            "تشهد منصة عفيفة لتعليم القرآن الكريم بأن الطالبة",
            "قد أتمّت {{achievement}}، جعل الله القرآن ربيع قلبها ونور صدرها.",
        ),
        Kind::Attendance => (
            "تشهد منصة عفيفة لتعليم القرآن الكريم بأن الطالبة",
            "قد حضرت {{achievement}}، سائلين الله لها النفع والبركة.",
        ),
        Kind::Appreciation => (
            "تتقدّم منصة عفيفة لتعليم القرآن الكريم بالشكر والتقدير إلى الطالبة",
            "على {{achievement}}، سائلين الله لها دوام التوفيق.",
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn text(
    id: &str,
    y: f64,
    h: f64,
    text: &str,
    font: &str,
    weight: u16,
    size_pt: f64,
    color: &str,
) -> Value {
    json!({
        "id": id, "type": "text", "x": 20, "y": y, "w": 257, "h": h, "text": text,
        "font": font, "weight": weight, "size_pt": size_pt, "color": color,
        "align": "center", "direction": "rtl", "line_height": 1.5, "max_lines": 1, "opacity": 1
    })
}

/// The name block: two lines at most, shrinks to fit (plan risk table).
fn name_block(y: f64, color: &str) -> Value {
    let mut v = text(
        "name",
        y,
        28.0,
        "{{student_full_name}}",
        "Amiri",
        700,
        34.0,
        color,
    );
    v["max_lines"] = json!(2);
    v["shrink"] = json!(true);
    v["min_size_pt"] = json!(16);
    v
}

fn body_block(y: f64, sentence: &str) -> Value {
    let mut v = text(
        "body",
        y,
        20.0,
        sentence,
        "Noto Naskh Arabic",
        400,
        17.0,
        "#2B2B2B",
    );
    v["max_lines"] = json!(2);
    v["x"] = json!(30);
    v["w"] = json!(237);
    v
}

fn qr_and_serial(x: f64, y: f64, color: &str) -> [Value; 2] {
    [
        json!({ "id": "qr", "type": "qr", "x": x, "y": y, "size": 26, "color": color, "background": "#FFFFFF" }),
        json!({
            "id": "serial", "type": "text", "x": x - 9.0, "y": y + 27.0, "w": 44, "h": 6,
            "text": "{{serial}}", "font": "IBM Plex Sans Arabic", "weight": 400, "size_pt": 8,
            "color": "#4A4A4A", "align": "center", "direction": "ltr"
        }),
    ]
}

/// The document of a starter for a kind. `background` and `logo` are the stored image ids
/// (ignored by the blank starter).
pub fn starter_doc(
    starter: Starter,
    kind: Kind,
    background: Option<Uuid>,
    logo: Option<Uuid>,
) -> CertificateDoc {
    let (intro, sentence) = wording(kind);
    let date = "حُرّرت بتاريخ {{date_hijri}} الموافق {{date_gregorian}}";
    let mut page = json!({ "width_mm": 297, "height_mm": 210, "background_color": "#FFFFFF" });
    let mut elements: Vec<Value> = Vec::new();
    match starter {
        Starter::Classic => {
            page["background_color"] = json!("#FFFDF6");
            if let Some(bg) = background {
                page["background"] = json!({ "asset_id": bg, "fit": "cover" });
            }
            if let Some(logo) = logo {
                elements.push(json!({
                    "id": "logo", "type": "image", "role": "logo", "asset_id": logo,
                    "x": 133.5, "y": 18, "w": 30, "h": 30, "fit": "contain", "opacity": 1
                }));
            }
            elements.push(text(
                "title",
                47.0,
                24.0,
                title(kind),
                "Aref Ruqaa",
                700,
                38.0,
                "#8A6200",
            ));
            elements.push(text(
                "intro",
                76.0,
                10.0,
                intro,
                "IBM Plex Sans Arabic",
                400,
                15.0,
                "#3A3A3A",
            ));
            elements.push(name_block(87.0, "#8A6200"));
            elements.push(body_block(116.0, sentence));
            elements.push(text(
                "date",
                138.0,
                9.0,
                date,
                "IBM Plex Sans Arabic",
                400,
                12.0,
                "#4A4A4A",
            ));
            elements.extend(qr_and_serial(24.0, 158.0, "#1A1A1A"));
            elements.push(json!({
                "id": "signature-line", "type": "line", "x": 207, "y": 177, "w": 60,
                "thickness": 0.4, "color": "#8A6200"
            }));
            let mut label = text(
                "signature-label",
                179.0,
                8.0,
                "إدارة منصة عفيفة",
                "IBM Plex Sans Arabic",
                400,
                11.0,
                "#3A3A3A",
            );
            label["x"] = json!(197);
            label["w"] = json!(80);
            elements.push(label);
        }
        Starter::Modern => {
            if let Some(bg) = background {
                page["background"] = json!({ "asset_id": bg, "fit": "cover" });
            }
            elements.push(text(
                "title",
                9.0,
                18.0,
                title(kind),
                "Cairo",
                700,
                32.0,
                "#FFFFFF",
            ));
            if let Some(logo) = logo {
                elements.push(json!({
                    "id": "logo", "type": "image", "role": "logo", "asset_id": logo,
                    "x": 136, "y": 34.3, "w": 25, "h": 25, "fit": "contain", "opacity": 1
                }));
            }
            elements.push(text(
                "intro",
                70.0,
                10.0,
                intro,
                "IBM Plex Sans Arabic",
                400,
                15.0,
                "#3A3A3A",
            ));
            elements.push(name_block(81.0, "#1F3B8C"));
            elements.push(body_block(110.0, sentence));
            elements.push(text(
                "date",
                132.0,
                9.0,
                date,
                "IBM Plex Sans Arabic",
                400,
                12.0,
                "#4A4A4A",
            ));
            elements.extend(qr_and_serial(24.0, 160.0, "#1F3B8C"));
            elements.push(json!({
                "id": "signature-line", "type": "line", "x": 207, "y": 178, "w": 60,
                "thickness": 0.4, "color": "#1F3B8C"
            }));
            let mut label = text(
                "signature-label",
                180.0,
                8.0,
                "إدارة منصة عفيفة",
                "IBM Plex Sans Arabic",
                400,
                11.0,
                "#3A3A3A",
            );
            label["x"] = json!(197);
            label["w"] = json!(80);
            elements.push(label);
        }
        Starter::Blank => {
            elements.extend(qr_and_serial(24.0, 160.0, "#1A1A1A"));
        }
    }
    let doc = json!({ "v": 1, "page": page, "digits": "arabic_indic", "elements": elements });
    CertificateDoc::from_json(&doc).expect("starter documents are valid")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::certificates::doc::{sample_values, ValidateOptions};
    use crate::certificates::render::{prepare, Asset, AssetMap, RenderInput};
    use std::sync::Arc;

    #[test]
    fn every_starter_is_valid_and_publishable_for_every_kind() {
        let bg = Uuid::from_u128(1);
        let logo = Uuid::from_u128(2);
        for s in Starter::ALL {
            assert_eq!(Starter::parse(s.key()), Some(s));
            for k in Kind::ALL {
                let doc = starter_doc(s, k, Some(bg), Some(logo));
                doc.validate_publishable(ValidateOptions::default())
                    .unwrap_or_else(|e| panic!("{s:?} {k:?}: {e:?}"));
                // The name block wraps to two lines and shrinks.
                if s != Starter::Blank {
                    let name = doc.elements.iter().find(|e| e.id() == "name").unwrap();
                    let crate::certificates::doc::Element::Text(t) = name else {
                        panic!("name is text")
                    };
                    assert_eq!(t.max_lines, 2);
                    assert_eq!(t.shrink, Some(true));
                    assert!(doc.placeholders_used().contains(&"student_full_name"));
                }
                // No room or teacher field: an admin can issue without a room.
                for p in ["room_name", "teacher_name", "teacher_full_name", "grade"] {
                    assert!(!doc.placeholders_used().contains(&p), "{s:?} uses {p}");
                }
                let ids = doc.asset_ids();
                if s == Starter::Blank {
                    assert!(ids.is_empty());
                } else {
                    assert_eq!(ids, vec![bg, logo]);
                }
            }
        }
        assert_eq!(Starter::parse("fancy"), None);
    }

    #[test]
    fn starter_texts_are_feminine_and_never_ijazah() {
        for k in Kind::ALL {
            let (intro, sentence) = wording(k);
            assert!(intro.contains("الطالبة"), "{k:?}");
            for t in [intro, sentence, title(k)] {
                assert!(
                    crate::certificates::doc::find_ijazah_word(t).is_none(),
                    "{t}"
                );
                assert!(!t.contains("إجاز") && !t.contains("سند"), "{t}");
            }
        }
    }

    #[test]
    fn backgrounds_and_logo_are_png_and_stable() {
        for s in [Starter::Classic, Starter::Modern] {
            let png = background_png(s).unwrap();
            let asset = Asset::from_bytes(png.to_vec()).unwrap();
            assert_eq!(asset.kind, crate::certificates::render::AssetKind::Png);
            let checked = crate::certificates::assets::check_upload(
                png,
                crate::certificates::assets::AssetUse::Background,
            )
            .unwrap();
            assert_eq!((checked.width, checked.height), BACKGROUND_PX);
            // Rendering again gives the same bytes (deduplication by hash relies on it).
            assert_eq!(render_background(s.svg().unwrap()), png);
        }
        assert!(background_png(Starter::Blank).is_none());
        let logo = crate::certificates::assets::check_upload(
            logo_png(),
            crate::certificates::assets::AssetUse::Image,
        )
        .unwrap();
        assert_eq!((logo.width, logo.height), (384, 384));
    }

    /// Each starter renders with sample values, without overflow or missing glyphs, and the
    /// long sample name fits on two lines.
    #[test]
    fn starters_render_cleanly() {
        let bg = Uuid::from_u128(1);
        let logo = Uuid::from_u128(2);
        let mut assets = AssetMap::new();
        assets.insert(
            bg,
            Asset::from_bytes(background_png(Starter::Classic).unwrap().to_vec()).unwrap(),
        );
        assets.insert(logo, Asset::from_bytes(logo_png().to_vec()).unwrap());
        let assets = Arc::new(assets);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        for s in Starter::ALL {
            for long in [false, true] {
                let doc = starter_doc(s, Kind::Completion, Some(bg), Some(logo));
                let values = sample_values(today, "afifa.om", long);
                let p = prepare(&RenderInput {
                    doc: &doc,
                    values: &values,
                    qr_url: "https://afifa.om/c/AF-SAMPL-E0000",
                    assets: assets.clone(),
                })
                .unwrap();
                let bad: Vec<String> = p
                    .elements
                    .iter()
                    .filter(|r| r.overflow || !r.missing_glyphs.is_empty())
                    .map(|r| format!("{} {:?}", r.id, r))
                    .collect();
                assert!(bad.is_empty(), "{s:?} long={long}: {bad:#?}");
            }
        }
    }
}
