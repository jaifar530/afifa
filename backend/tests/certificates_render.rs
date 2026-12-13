// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-018 phase 1: the certificate renderer end to end (no database).
//!
//! Golden images: `UPDATE_CERT_GOLDEN=1 cargo test --test certificates_render` rewrites them.
//! On a mismatch the actual image is written to `target/cert-golden-actual/`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use maqraa::certificates::doc::{sample_values, CertificateDoc, ValidateOptions, Values};
use maqraa::certificates::layout::{FONT_ACCEPTANCE_SAMPLE, FSI, LRE, LRI, PDF, PDI, RLE};
use maqraa::certificates::render::{
    certificate_options, image_href_resolver, parse_concurrency, prepare, render_png_pooled, Asset,
    AssetMap, Prepared, RenderError, RenderInput, RenderPool, PDF_EMBED_TEXT,
};
use resvg::{tiny_skia, usvg};
use serde_json::json;
use uuid::Uuid;

const BG: &str = "6f1c2a52-8a43-4d2e-9c1e-3c4b5a6d7e8f";
const QR_URL: &str = "https://afifa.om/c/AF-K7QXM-2PD4T";

fn bg_id() -> Uuid {
    Uuid::parse_str(BG).unwrap()
}

fn manifest(p: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(p)
}

/// The four quadrant colours of the test backgrounds.
const RED: [u8; 3] = [200, 40, 40];
const GREEN: [u8; 3] = [40, 150, 70];
const BLUE: [u8; 3] = [40, 70, 190];
const YELLOW: [u8; 3] = [230, 190, 40];

fn quadrants(w: u32, h: u32) -> image::RgbImage {
    image::RgbImage::from_fn(w, h, |x, y| {
        let c = match (x < w / 2, y < h / 2) {
            (true, true) => RED,
            (false, true) => GREEN,
            (true, false) => BLUE,
            (false, false) => YELLOW,
        };
        image::Rgb(c)
    })
}

fn baseline_jpeg() -> Vec<u8> {
    let img = quadrants(480, 340);
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&img)
        .unwrap();
    out
}

fn png_bytes() -> Vec<u8> {
    let img = quadrants(480, 340);
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn assets_with(bytes: Vec<u8>) -> Arc<AssetMap> {
    let mut map = AssetMap::new();
    map.insert(bg_id(), Asset::from_bytes(bytes).expect("png or jpeg"));
    Arc::new(map)
}

/// A page with a background and one line of text in the middle (away from the sample points).
fn background_doc() -> CertificateDoc {
    CertificateDoc::from_json(&json!({
        "v": 1,
        "page": { "width_mm": 297, "height_mm": 210, "background_color": "#FFFFFF",
                  "background": { "asset_id": BG, "fit": "cover" } },
        "elements": [
            { "id": "t", "type": "text", "x": 20, "y": 95, "w": 257, "h": 20,
              "text": "شهادة إتمام", "font": "Amiri", "weight": 700, "size_pt": 30, "color": "#FFFFFF" },
            { "id": "q", "type": "qr", "x": 135.5, "y": 150, "size": 26 }
        ]
    }))
    .unwrap()
}

fn render(doc: &CertificateDoc, values: &Values, assets: Arc<AssetMap>) -> Prepared {
    prepare(&RenderInput {
        doc,
        values,
        qr_url: QR_URL,
        assets,
    })
    .expect("prepare")
}

fn rgb_at(pm: &tiny_skia::Pixmap, fx: f32, fy: f32) -> [u8; 3] {
    let x = (pm.width() as f32 * fx) as u32;
    let y = (pm.height() as f32 * fy) as u32;
    let p = pm.pixel(x, y).unwrap().demultiply();
    [p.red(), p.green(), p.blue()]
}

fn close(a: [u8; 3], b: [u8; 3], tol: i32) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| (*x as i32 - y as i32).abs() <= tol)
}

fn assert_quadrants(pm: &tiny_skia::Pixmap, what: &str) {
    for (fx, fy, want) in [
        (0.25, 0.25, RED),
        (0.75, 0.25, GREEN),
        (0.25, 0.75, BLUE),
        (0.75, 0.75, YELLOW),
    ] {
        let got = rgb_at(pm, fx, fy);
        assert!(
            close(got, want, 16),
            "{what}: at ({fx},{fy}) got {got:?}, want {want:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Gate 2: JPEG backgrounds
// ---------------------------------------------------------------------------------------------

#[test]
fn jpeg_background_pixels_are_present_in_the_png() {
    let p = render(
        &background_doc(),
        &Values::new(),
        assets_with(baseline_jpeg()),
    );
    let pm = p.render_pixmap(1123).unwrap();
    assert_eq!((pm.width(), pm.height()), (1123, 794));
    assert_quadrants(&pm, "baseline JPEG");
    // Decoded from the PNG bytes too (what a user downloads).
    let png = p.render_png(1123).unwrap();
    let decoded = image::load_from_memory(&png).unwrap().to_rgb8();
    let px = decoded.get_pixel(280, 198).0;
    assert!(close(px, RED, 16), "{px:?}");
}

#[test]
fn progressive_jpeg_background_pixels_are_present() {
    let bytes = std::fs::read(manifest(
        "tests/fixtures/certificates/quadrants-progressive.jpg",
    ))
    .unwrap();
    let p = render(&background_doc(), &Values::new(), assets_with(bytes));
    assert_quadrants(&p.render_pixmap(1123).unwrap(), "progressive JPEG");
}

#[test]
fn png_background_pixels_are_present() {
    let p = render(&background_doc(), &Values::new(), assets_with(png_bytes()));
    assert_quadrants(&p.render_pixmap(1123).unwrap(), "PNG");
}

/// usvg drops an image it cannot decode without an error: a truncated JPEG leaves the page
/// colour. This is why the checks above sample pixels instead of trusting "an image came out".
#[test]
fn an_undecodable_jpeg_is_silently_dropped() {
    let mut bytes = baseline_jpeg();
    bytes.truncate(40);
    let p = render(&background_doc(), &Values::new(), assets_with(bytes));
    let pm = p.render_pixmap(600).unwrap();
    assert_eq!(rgb_at(&pm, 0.25, 0.25), [255, 255, 255]);
}

#[test]
fn background_fit_cover_contain_stretch() {
    // A square image on a landscape page: cover fills it, contain leaves side bands.
    let img = image::RgbImage::from_pixel(300, 300, image::Rgb(RED));
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95)
        .encode_image(&img)
        .unwrap();
    for (fit, edge_is_red) in [("cover", true), ("contain", false), ("stretch", true)] {
        let mut doc = background_doc();
        doc.elements.clear();
        doc.page.background.as_mut().unwrap().fit = serde_json::from_value(json!(fit)).unwrap();
        let p = render(&doc, &Values::new(), assets_with(out.clone()));
        let pm = p.render_pixmap(600).unwrap();
        assert!(close(rgb_at(&pm, 0.5, 0.5), RED, 16), "{fit} centre");
        let edge = rgb_at(&pm, 0.03, 0.5);
        assert_eq!(close(edge, RED, 16), edge_is_red, "{fit} edge {edge:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Gate 3: PDF
// ---------------------------------------------------------------------------------------------

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn media_box(pdf: &[u8]) -> (f64, f64) {
    let s = String::from_utf8_lossy(pdf);
    let i = s.find("/MediaBox [").expect("MediaBox");
    let rest = &s[i + "/MediaBox [".len()..];
    let nums: Vec<f64> = rest[..rest.find(']').unwrap()]
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    (nums[2] - nums[0], nums[3] - nums[1])
}

#[test]
fn pdf_is_one_a4_page_with_the_jpeg_embedded_and_text_as_outlines() {
    const { assert!(!PDF_EMBED_TEXT) };
    let jpeg = baseline_jpeg();
    let p = render(&background_doc(), &Values::new(), assets_with(jpeg.clone()));
    let pdf = p.render_pdf().unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    assert!(contains(&pdf, b"/Count 1"), "one page");
    let (w, h) = media_box(&pdf);
    let mm = |pt: f64| pt * 25.4 / 72.0;
    assert!(
        (mm(w) - 297.0).abs() < 0.05 && (mm(h) - 210.0).abs() < 0.05,
        "{w} x {h} pt"
    );
    // The JPEG goes in as-is (DCTDecode), not re-encoded.
    assert!(contains(&pdf, b"/DCTDecode"));
    assert!(contains(&pdf, &jpeg[..64]) && contains(&pdf, &jpeg[jpeg.len() - 64..]));
    // Text as outlines: no font is embedded.
    assert!(!contains(&pdf, b"/FontFile"), "a font was embedded");
    assert!(!contains(&pdf, b"/Type /Font"), "a font was embedded");
    // Control: the same tree with embed_text on does embed a font, so the check above bites.
    let with_text = svg2pdf::to_pdf(
        &p.tree,
        svg2pdf::ConversionOptions {
            embed_text: true,
            ..Default::default()
        },
        maqraa::certificates::render::pdf_page_options(),
    )
    .unwrap();
    assert!(contains(&with_text, b"/FontFile2"));
}

#[test]
fn pdf_page_follows_the_document_size() {
    let mut doc = background_doc();
    doc.page.width_mm = 210.0;
    doc.page.height_mm = 297.0;
    let pdf = render(&doc, &Values::new(), assets_with(png_bytes()))
        .render_pdf()
        .unwrap();
    let (w, h) = media_box(&pdf);
    assert!((w * 25.4 / 72.0 - 210.0).abs() < 0.05 && (h * 25.4 / 72.0 - 297.0).abs() < 0.05);
    // A PNG background goes in as a Flate image, not DCT.
    assert!(!contains(&pdf, b"/DCTDecode"));
}

// ---------------------------------------------------------------------------------------------
// QR code
// ---------------------------------------------------------------------------------------------

fn decode_qr(pm: &tiny_skia::Pixmap) -> Vec<String> {
    let gray = image::GrayImage::from_fn(pm.width(), pm.height(), |x, y| {
        let p = pm.pixel(x, y).unwrap().demultiply();
        image::Luma([
            ((p.red() as u32 * 299 + p.green() as u32 * 587 + p.blue() as u32 * 114) / 1000) as u8,
        ])
    });
    let mut prepared = rqrr::PreparedImage::prepare(gray);
    prepared
        .detect_grids()
        .iter()
        .filter_map(|g| g.decode().ok().map(|(_, s)| s))
        .collect()
}

#[test]
fn qr_in_the_rendered_png_decodes_to_the_verification_address() {
    // The download widths: 2000 px (default) and 3508 px (A4 at 300 dpi). Previews (1123 to
    // 1400 px, 2 to 3 px per module) are not meant to be scanned and rqrr is erratic there.
    let p = render(
        &background_doc(),
        &Values::new(),
        assets_with(baseline_jpeg()),
    );
    for width in [2000, 3508] {
        let pm = p.render_pixmap(width).unwrap();
        assert_eq!(decode_qr(&pm), vec![QR_URL.to_string()], "at {width} px");
    }
    // The smallest QR the document allows (18 mm) still decodes at the default width.
    let mut doc = background_doc();
    if let maqraa::certificates::doc::Element::Qr(q) = &mut doc.elements[1] {
        q.size = 18.0;
    }
    let p = render(&doc, &Values::new(), assets_with(baseline_jpeg()));
    assert_eq!(
        decode_qr(&p.render_pixmap(2000).unwrap()),
        vec![QR_URL.to_string()]
    );
}

// ---------------------------------------------------------------------------------------------
// Image resolver
// ---------------------------------------------------------------------------------------------

#[test]
fn the_string_resolver_refuses_file_paths_urls_and_unknown_ids() {
    let assets = assets_with(png_bytes());
    let resolver = image_href_resolver(assets.clone());
    let opt = usvg::Options::default();
    let real_png = manifest("assets/card/preview-square.png");
    assert!(real_png.exists());
    let refused = [
        real_png.to_string_lossy().to_string(),
        "assets/card/preview-square.png".to_string(),
        "Cargo.toml".to_string(),
        format!("file:///{}", real_png.to_string_lossy().replace('\\', "/")),
        "https://example.com/x.png".to_string(),
        format!("asset:{}", Uuid::nil()),
        "asset:../../etc/passwd".to_string(),
        format!("asset:{BG}/../x"),
        BG.to_string(),
    ];
    for href in &refused {
        assert!(
            (resolver.resolve_string)(href, &opt).is_none(),
            "{href} resolved"
        );
    }
    assert!((resolver.resolve_string)(&format!("asset:{BG}"), &opt).is_some());
    // Data URLs are refused too (the SVG never carries them).
    assert!((resolver.resolve_data)("image/png", Arc::new(png_bytes()), &opt).is_none());

    // End to end: an <image> pointing at a real file draws nothing.
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="100"><image width="100" height="100" xlink:href="{}"/></svg>"#,
        real_png.to_string_lossy()
    );
    let tree = usvg::Tree::from_str(&svg, &certificate_options(assets)).unwrap();
    assert!(!tree.root().has_children(), "the file was loaded");
    // Control: the usvg default resolver would have loaded it.
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).unwrap();
    assert!(tree.root().has_children());
}

#[test]
fn a_missing_asset_is_an_error() {
    let err = prepare(&RenderInput {
        doc: &background_doc(),
        values: &Values::new(),
        qr_url: QR_URL,
        assets: Arc::new(AssetMap::new()),
    })
    .err()
    .expect("error");
    assert!(matches!(err, RenderError::MissingAsset(id) if id == bg_id()));
}

#[test]
fn only_png_and_jpeg_are_assets() {
    assert!(Asset::from_bytes(b"GIF89a....".to_vec()).is_none());
    assert!(Asset::from_bytes(b"<svg xmlns=".to_vec()).is_none());
    assert!(Asset::from_bytes(png_bytes()).is_some());
    assert!(Asset::from_bytes(baseline_jpeg()).is_some());
}

// ---------------------------------------------------------------------------------------------
// Bidi rules on the generated SVG (plan 2.4, rules 2, 4, 5)
// ---------------------------------------------------------------------------------------------

/// Text content of every `<text>` element of an SVG string, unescaped.
fn svg_texts(svg: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = svg;
    while let Some(i) = rest.find("<text ") {
        let after = &rest[i..];
        let open_end = after.find('>').unwrap() + 1;
        let close = after.find("</text>").unwrap();
        out.push(
            after[open_end..close]
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&amp;", "&"),
        );
        rest = &after[close..];
    }
    out
}

#[test]
fn generated_svg_follows_the_bidi_rules() {
    let doc = CertificateDoc::from_json(&json!({
        "v": 1,
        "page": { "width_mm": 297, "height_mm": 210 },
        "elements": [
            { "id": "a", "type": "text", "x": 20, "y": 20, "w": 257, "h": 60, "max_lines": 4,
              "text": "تشهد\u{202E} منصة عفيفة بأن الطالبة {{student_full_name}} أتمّت {{achievement}} في «{{room_name}}» برقم {{serial}} بتاريخ {{date_gregorian_numeric}}\u{200F}",
              "font": "IBM Plex Sans Arabic", "size_pt": 16, "align": "right" },
            { "id": "b", "type": "text", "x": 20, "y": 100, "w": 257, "h": 20,
              "text": "Issued on {{date_gregorian_numeric}} to {{student_full_name}}",
              "font": "IBM Plex Sans Arabic", "size_pt": 14, "direction": "ltr", "align": "left" },
            { "id": "c", "type": "text", "x": 20, "y": 130, "w": 60, "h": 40, "max_lines": 3,
              "text": "{{student_full_name}}", "font": "Amiri", "size_pt": 20, "shrink": false }
        ]
    }))
    .unwrap();
    let values = Values::new()
        .with(
            "student_full_name",
            "Fatima \u{202E}bint Salim\u{2069} Al-Busaidi",
        )
        .with("achievement", "حفظ جزء عمّ\u{200E}")
        .with("room_name", "حلقة نور البيان")
        .with("serial", "AF-K7QXM-2PD4T")
        .with("date_gregorian_numeric", "2026-12-12");
    let p = render(&doc, &values, Arc::new(AssetMap::new()));
    let texts = svg_texts(&p.svg);
    assert!(texts.len() >= 5, "{texts:?}");
    let typed_controls = [
        '\u{202E}', '\u{202D}', '\u{200E}', '\u{200F}', '\u{061C}', '\u{2067}',
    ];
    for t in &texts {
        // Rule 2: one embedding per line, opened first and closed last.
        assert!(t.starts_with(RLE) || t.starts_with(LRE), "{t:?}");
        assert!(t.ends_with(PDF), "{t:?}");
        assert_eq!(t.matches([RLE, LRE]).count(), 1, "{t:?}");
        // Rule 5: nothing typed survives.
        assert!(!t.contains(typed_controls), "{t:?}");
        // Isolates are balanced on every line.
        assert_eq!(
            t.matches([LRI, FSI]).count(),
            t.matches(PDI).count(),
            "{t:?}"
        );
    }
    let block_a: String = p.text_lines[0].1.concat();
    // Rule 4: names and free text in FSI, serial and numeric date in LRI.
    assert!(
        block_a.contains(&format!("{FSI}Fatima bint Salim Al-Busaidi{PDI}"))
            || block_a.contains(&format!("{FSI}Fatima")),
        "{block_a:?}"
    );
    assert!(
        block_a.contains(&format!("{FSI}حفظ جزء عمّ{PDI}")),
        "{block_a:?}"
    );
    assert!(
        block_a.contains(&format!("«{FSI}حلقة نور البيان{PDI}»")),
        "{block_a:?}"
    );
    assert!(
        block_a.contains(&format!("{LRI}AF-K7QXM-2PD4T{PDI}")),
        "{block_a:?}"
    );
    assert!(
        block_a.contains(&format!("{LRI}2026-12-12{PDI}")),
        "{block_a:?}"
    );
    // The LTR block uses LRE.
    for line in &p.text_lines[1].1 {
        assert!(line.starts_with(LRE), "{line:?}");
    }
    // The name wrapped over several lines re-opens its isolate on each line.
    let c = &p.text_lines[2].1;
    assert!(c.len() >= 2, "{c:?}");
    for line in c {
        assert!(line.starts_with(&format!("{RLE}{FSI}")), "{line:?}");
        assert!(line.ends_with(&format!("{PDI}{PDF}")), "{line:?}");
    }
}

/// Rule 3: alignment is physical. Right-aligned text ends at the box's right edge, left-aligned
/// starts at its left edge, centred is centred, in RTL and LTR blocks alike.
///
/// Edges are read from the glyph positions: the embedding marks are zero-advance glyphs at the
/// two ends of each line. (usvg's reported text box widens a zero-advance glyph to one user
/// unit, here 1 mm, so the box is checked only loosely.)
#[test]
fn alignment_is_physical() {
    for font in ["IBM Plex Sans Arabic", "Amiri"] {
        for (align, direction) in [
            ("right", "rtl"),
            ("left", "rtl"),
            ("center", "rtl"),
            ("right", "ltr"),
            ("left", "ltr"),
            ("center", "ltr"),
        ] {
            let doc = CertificateDoc::from_json(&json!({
                "v": 1,
                "page": { "width_mm": 297, "height_mm": 210 },
                "elements": [ { "id": "t", "type": "text", "x": 40, "y": 50, "w": 200, "h": 20,
                    "text": "شهادة Certificate", "font": font, "size_pt": 24,
                    "align": align, "direction": direction } ]
            }))
            .unwrap();
            let p = render(&doc, &Values::new(), Arc::new(AssetMap::new()));
            let text = first_text(p.tree.root()).expect("text");
            let xs: Vec<f64> = text
                .layouted()
                .iter()
                .flat_map(|s| s.positioned_glyphs.iter().map(|g| g.transform().tx as f64))
                .collect();
            let left = xs.iter().cloned().fold(f64::MAX, f64::min);
            let right = xs.iter().cloned().fold(f64::MIN, f64::max);
            let (edge, want) = match align {
                "right" => (right, 240.0),
                "left" => (left, 40.0),
                _ => ((left + right) / 2.0, 140.0),
            };
            assert!(
                (edge - want).abs() < 0.01,
                "{font} {align}/{direction}: {edge} instead of {want}"
            );
            assert!(right - left > 30.0, "{font}: text too narrow");
            let bb = text.abs_bounding_box();
            let px = 96.0 / 25.4;
            assert!((bb.left() as f64 / px - left).abs() < 1.02);
            assert!((bb.right() as f64 / px - right).abs() < 1.02);
        }
    }
}

fn first_text(group: &usvg::Group) -> Option<&usvg::Text> {
    maqraa::certificates::layout::first_text(group)
}

#[test]
fn element_reports_match_the_document() {
    let doc = background_doc();
    let p = render(&doc, &Values::new(), assets_with(png_bytes()));
    assert_eq!(p.elements.len(), 2);
    assert_eq!(p.elements[0].id, "t");
    assert_eq!(
        (
            p.elements[0].x,
            p.elements[0].y,
            p.elements[0].w,
            p.elements[0].h
        ),
        (20.0, 95.0, 257.0, 20.0)
    );
    assert_eq!(p.elements[0].lines, 1);
    assert_eq!(p.elements[0].size_pt, Some(30.0));
    assert!(!p.elements[0].overflow && p.elements[0].missing_glyphs.is_empty());
    assert_eq!(p.elements[1].id, "q");
    assert_eq!(p.elements[1].w, 26.0);
}

#[test]
fn missing_glyphs_are_reported_per_element() {
    let doc = CertificateDoc::from_json(&json!({
        "v": 1, "page": { "width_mm": 297, "height_mm": 210 },
        "elements": [ { "id": "t", "type": "text", "x": 20, "y": 20, "w": 257, "h": 20,
            "text": "شهادة 😀 {{achievement}}", "font": "Cairo", "size_pt": 20 } ]
    }))
    .unwrap();
    let values = Values::new().with("achievement", "ༀ");
    let p = render(&doc, &values, Arc::new(AssetMap::new()));
    assert_eq!(
        p.elements[0].missing_glyphs,
        vec!["😀".to_string(), "ༀ".to_string()]
    );
}

// ---------------------------------------------------------------------------------------------
// Golden images (1123 × 794): one document per font family and a mixed-direction document
// ---------------------------------------------------------------------------------------------

fn golden_values() -> Values {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    let mut v = sample_values(today, "afifa.om", false);
    v.set("serial", "AF-K7QXM-2PD4T");
    v.set("verify_url", "afifa.om/c/AF-K7QXM-2PD4T");
    v
}

fn family_doc(family: &str, bold: u16) -> CertificateDoc {
    let sample = FONT_ACCEPTANCE_SAMPLE.join("\n");
    CertificateDoc::from_json(&json!({
        "v": 1,
        "page": { "width_mm": 297, "height_mm": 210, "background_color": "#FFFDF7" },
        "digits": "arabic_indic",
        "elements": [
            { "id": "top", "type": "line", "x": 12, "y": 12, "w": 273, "thickness": 1.2, "color": "#8A6200" },
            { "id": "title", "type": "text", "x": 20, "y": 18, "w": 257, "h": 22,
              "text": "شهادة إتمام", "font": family, "weight": bold, "size_pt": 40, "color": "#8A6200" },
            { "id": "name", "type": "text", "x": 20, "y": 42, "w": 257, "h": 20,
              "text": "{{student_full_name}}", "font": family, "weight": bold, "size_pt": 30, "min_size_pt": 16 },
            { "id": "sample", "type": "text", "x": 20, "y": 66, "w": 257, "h": 84, "max_lines": 4,
              "text": sample, "font": family, "size_pt": 24, "line_height": 1.6 },
            { "id": "date", "type": "text", "x": 60, "y": 158, "w": 177, "h": 12,
              "text": "{{date_hijri}} — {{date_gregorian}}", "font": family, "size_pt": 16 },
            { "id": "serial", "type": "text", "x": 180, "y": 178, "w": 97, "h": 10,
              "text": "رقم الشهادة: {{serial}}", "font": "IBM Plex Sans Arabic", "size_pt": 11, "align": "right" },
            { "id": "qr", "type": "qr", "x": 20, "y": 162, "size": 26 },
            { "id": "bottom", "type": "line", "x": 12, "y": 196.8, "w": 273, "thickness": 1.2, "color": "#8A6200" }
        ]
    }))
    .unwrap()
}

fn mixed_doc() -> CertificateDoc {
    CertificateDoc::from_json(&json!({
        "v": 1,
        "page": { "width_mm": 297, "height_mm": 210, "background_color": "#FFFFFF" },
        "digits": "latin",
        "elements": [
            { "id": "en", "type": "text", "x": 20, "y": 14, "w": 257, "h": 12,
              "text": "Afifa — Certificate of completion", "font": "IBM Plex Sans Arabic", "weight": 600,
              "size_pt": 18, "direction": "ltr", "align": "left", "color": "#00399E" },
            { "id": "ar", "type": "text", "x": 20, "y": 14, "w": 257, "h": 12,
              "text": "منصة عفيفة — شهادة إتمام", "font": "IBM Plex Sans Arabic", "weight": 600,
              "size_pt": 18, "align": "right", "color": "#00399E" },
            { "id": "body", "type": "text", "x": 30, "y": 40, "w": 237, "h": 60, "max_lines": 4,
              "text": "تشهد منصة عفيفة بأن الطالبة {{student_full_name}} قد أتمّت {{achievement}} في «{{room_name}}» بتقدير {{grade}}، وذلك بتاريخ {{date_gregorian_numeric}} (100%) وفق برنامج Tajweed Level 3، الموافق {{date_hijri}}.",
              "font": "Noto Naskh Arabic", "size_pt": 20, "align": "right", "line_height": 1.7 },
            { "id": "name", "type": "text", "x": 20, "y": 104, "w": 257, "h": 22,
              "text": "{{student_full_name}}", "font": "Amiri", "weight": 700, "size_pt": 34, "min_size_pt": 16 },
            { "id": "ltr", "type": "text", "x": 30, "y": 130, "w": 237, "h": 24, "max_lines": 2,
              "text": "This certificate was issued by Afifa to {{student_full_name}} on {{date_gregorian_numeric}}; serial {{serial}} («{{room_name}}»).",
              "font": "IBM Plex Sans Arabic", "size_pt": 13, "direction": "ltr", "align": "center" },
            { "id": "sig", "type": "line", "x": 30, "y": 182, "w": 60, "thickness": 0.4 },
            { "id": "sigl", "type": "text", "x": 30, "y": 184, "w": 60, "h": 10,
              "text": "المعلّمة {{teacher_name}}", "font": "Amiri", "size_pt": 13 },
            { "id": "verify", "type": "text", "x": 150, "y": 186, "w": 100, "h": 10,
              "text": "تحقّقي: {{verify_url}}", "font": "IBM Plex Sans Arabic", "size_pt": 10, "align": "right" },
            { "id": "qr", "type": "qr", "x": 253, "y": 164, "size": 26 }
        ]
    }))
    .unwrap()
}

fn golden_cases() -> Vec<(&'static str, CertificateDoc, Values)> {
    let mixed_values = golden_values()
        .with("student_full_name", "Fatima Salim Al-Busaidi")
        .with("grade", "ممتاز (A+)");
    vec![
        ("amiri", family_doc("Amiri", 700), golden_values()),
        (
            "ibm-plex-sans-arabic",
            family_doc("IBM Plex Sans Arabic", 600),
            golden_values(),
        ),
        (
            "noto-naskh-arabic",
            family_doc("Noto Naskh Arabic", 700),
            golden_values(),
        ),
        ("cairo", family_doc("Cairo", 700), golden_values()),
        ("aref-ruqaa", family_doc("Aref Ruqaa", 700), golden_values()),
        (
            "amiri-quran",
            family_doc("Amiri Quran", 400),
            golden_values(),
        ),
        ("mixed-direction", mixed_doc(), mixed_values),
    ]
}

/// Fails on any visible change: more than 0.1 % of pixels off by more than 8, or one pixel off
/// by more than 64. Allows the tiny anti-aliasing differences of another CPU.
fn compare(actual: &image::RgbaImage, golden: &image::RgbaImage) -> Result<(), String> {
    if actual.dimensions() != golden.dimensions() {
        return Err(format!(
            "size {:?} vs {:?}",
            actual.dimensions(),
            golden.dimensions()
        ));
    }
    let mut off = 0usize;
    let mut worst = 0i32;
    for (a, g) in actual.pixels().zip(golden.pixels()) {
        let d =
            a.0.iter()
                .zip(g.0)
                .map(|(x, y)| (*x as i32 - y as i32).abs())
                .max()
                .unwrap();
        worst = worst.max(d);
        if d > 8 {
            off += 1;
        }
    }
    let limit = (actual.width() * actual.height()) as usize / 1000;
    if off > limit || worst > 64 {
        return Err(format!(
            "{off} pixels differ (limit {limit}), worst channel diff {worst}"
        ));
    }
    Ok(())
}

#[test]
fn golden_images_match() {
    let dir = manifest("tests/golden/certificates");
    let update = std::env::var("UPDATE_CERT_GOLDEN").is_ok_and(|v| v == "1");
    let mut failures = Vec::new();
    for (name, doc, values) in golden_cases() {
        assert_eq!(doc.validate(ValidateOptions::default()), Ok(()), "{name}");
        let p = render(&doc, &values, Arc::new(AssetMap::new()));
        for e in &p.elements {
            assert!(!e.overflow && e.missing_glyphs.is_empty(), "{name}: {e:?}");
        }
        let png = p.render_png(1123).unwrap();
        let actual = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(actual.dimensions(), (1123, 794));
        assert_eq!(
            decode_qr(&p.render_pixmap(2000).unwrap()),
            vec![QR_URL.to_string()],
            "{name}"
        );
        let path = dir.join(format!("{name}.png"));
        if update {
            std::fs::write(&path, &png).unwrap();
            continue;
        }
        let golden = image::open(&path)
            .unwrap_or_else(|e| panic!("{name}: {e}; run with UPDATE_CERT_GOLDEN=1"))
            .to_rgba8();
        if let Err(e) = compare(&actual, &golden) {
            let out = manifest("target/cert-golden-actual");
            std::fs::create_dir_all(&out).unwrap();
            std::fs::write(out.join(format!("{name}.png")), &png).unwrap();
            failures.push(format!("{name}: {e}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The comparison is strict enough: moving one text block by half a millimetre fails it.
#[test]
fn golden_comparison_catches_a_small_shift() {
    let (_, doc, values) = golden_cases().into_iter().next().unwrap();
    let base = render(&doc, &values, Arc::new(AssetMap::new()))
        .render_png(1123)
        .unwrap();
    let mut moved = doc.clone();
    if let maqraa::certificates::doc::Element::Text(t) = &mut moved.elements[2] {
        t.x += 0.5;
    }
    let shifted = render(&moved, &values, Arc::new(AssetMap::new()))
        .render_png(1123)
        .unwrap();
    let a = image::load_from_memory(&base).unwrap().to_rgba8();
    let b = image::load_from_memory(&shifted).unwrap().to_rgba8();
    assert!(compare(&a, &a).is_ok());
    assert!(compare(&b, &a).is_err());
}

// ---------------------------------------------------------------------------------------------
// Concurrency
// ---------------------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_render_pool_runs_at_most_n_jobs_at_once() {
    let pool = RenderPool::new(2);
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for _ in 0..8 {
        let pool = pool.clone();
        let active = active.clone();
        let peak = peak.clone();
        handles.push(tokio::spawn(async move {
            pool.run(move || {
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(40));
                active.fetch_sub(1, Ordering::SeqCst);
                Ok(())
            })
            .await
        }));
    }
    for h in handles {
        h.await.unwrap().unwrap();
    }
    assert_eq!(peak.load(Ordering::SeqCst), 2);

    // A real render through the pool.
    let (png, boxes) = render_png_pooled(
        &pool,
        background_doc(),
        Values::new(),
        QR_URL.to_string(),
        assets_with(png_bytes()),
        800,
    )
    .await
    .unwrap();
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    assert_eq!(boxes.len(), 2);
}

#[test]
fn render_concurrency_setting() {
    assert_eq!(parse_concurrency(None), 2);
    assert_eq!(parse_concurrency(Some("4")), 4);
    assert_eq!(parse_concurrency(Some(" 1 ")), 1);
    assert_eq!(parse_concurrency(Some("0")), 2);
    assert_eq!(parse_concurrency(Some("99")), 2);
    assert_eq!(parse_concurrency(Some("two")), 2);
    assert_eq!(RenderPool::new(3).permits(), 3);
}
