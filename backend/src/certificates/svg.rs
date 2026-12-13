// SPDX-License-Identifier: AGPL-3.0-or-later

//! Document + values + layout → SVG string (AF-018 plan 2.4, rules 1 to 4).
//!
//! The SVG is always built here from a validated document; SVG from a user is never accepted.
//! All text is XML-escaped. The root's user units are millimetres (`viewBox` = page size) and its
//! `width`/`height` are the page size in CSS pixels at 96 dpi, so `usvg::Tree::size()` is the
//! page at 96 dpi and the PDF page comes out at the exact paper size.

use serde::Serialize;
use uuid::Uuid;

use super::doc::{Align, BackgroundFit, CertificateDoc, Element, ImageFit, TextElement, Values};
use super::layout::{
    face_metrics, family_attr, layout_block, missing_glyphs, resolve_paragraphs, xml_escape,
    BlockSpec, Measurer, PT_TO_MM,
};

/// CSS pixels per millimetre.
pub const PX_PER_MM: f64 = 96.0 / 25.4;

/// `href` of an image asset in the generated SVG; only the certificate image resolver
/// understands it.
pub fn asset_href(id: &Uuid) -> String {
    format!("asset:{id}")
}

/// What the builder needs to know about each element after layout (`boxes` of the preview).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElementReport {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Number of laid-out lines (text only).
    pub lines: usize,
    /// Size the text was drawn at (text only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_pt: Option<f64>,
    pub shrunk: bool,
    pub overflow: bool,
    /// Characters found neither in the chosen font nor in Amiri.
    pub missing_glyphs: Vec<String>,
}

pub struct BuiltSvg {
    pub svg: String,
    pub elements: Vec<ElementReport>,
    /// The resolved text of each text element (marks included), for checks and tests.
    pub text_lines: Vec<(String, Vec<String>)>,
}

/// Inputs of [`build_svg`].
pub struct SvgInput<'a> {
    pub doc: &'a CertificateDoc,
    pub values: &'a Values,
    /// Full verification address the QR code encodes (`https://…/c/AF-…`).
    pub qr_url: &'a str,
}

fn n(v: f64) -> String {
    // Three decimals of a millimetre are far below a pixel at 600 dpi.
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

fn opacity_attr(o: f64) -> String {
    if o >= 1.0 {
        String::new()
    } else {
        format!(r#" opacity="{}""#, n(o.clamp(0.0, 1.0)))
    }
}

pub fn build_svg(input: &SvgInput, m: &mut Measurer) -> Result<BuiltSvg, String> {
    let doc = input.doc;
    let (pw, ph) = (doc.page.width_mm, doc.page.height_mm);
    let mut out = String::with_capacity(16 * 1024);
    out.push_str(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{}" height="{}" viewBox="0 0 {} {}">"#,
        n(pw * PX_PER_MM),
        n(ph * PX_PER_MM),
        n(pw),
        n(ph)
    ));
    out.push_str(&format!(
        r#"<rect width="{}" height="{}" fill="{}"/>"#,
        n(pw),
        n(ph),
        xml_escape(&doc.page.background_color)
    ));
    if let Some(bg) = &doc.page.background {
        let par = match bg.fit {
            BackgroundFit::Cover => "xMidYMid slice",
            BackgroundFit::Contain => "xMidYMid meet",
            BackgroundFit::Stretch => "none",
        };
        out.push_str(&format!(
            r#"<image id="background" x="0" y="0" width="{}" height="{}" preserveAspectRatio="{par}" xlink:href="{}"/>"#,
            n(pw),
            n(ph),
            asset_href(&bg.asset_id)
        ));
    }

    let mut reports = Vec::new();
    let mut text_lines = Vec::new();
    for e in &doc.elements {
        let id = xml_escape(e.id());
        match e {
            Element::Text(t) => {
                let (report, lines) = text_svg(&mut out, &id, t, input, m);
                text_lines.push((t.id.clone(), lines));
                reports.push(report);
            }
            Element::Image(im) => {
                let par = match im.fit {
                    ImageFit::Contain => "xMidYMid meet",
                    ImageFit::Stretch => "none",
                };
                out.push_str(&format!(
                    r#"<image id="el-{id}" x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="{par}"{} xlink:href="{}"/>"#,
                    n(im.x),
                    n(im.y),
                    n(im.w),
                    n(im.h),
                    opacity_attr(im.opacity),
                    asset_href(&im.asset_id)
                ));
                reports.push(plain_report(e));
            }
            Element::Qr(q) => {
                let path = crate::api::handlers::share_card::qr::qr_svg_path(
                    input.qr_url,
                    0.0,
                    0.0,
                    q.size,
                )?;
                out.push_str(&format!(
                    r#"<g id="el-{id}" transform="translate({} {})"><rect width="{}" height="{}" fill="{}"/><path fill="{}" shape-rendering="crispEdges" d="{path}"/></g>"#,
                    n(q.x),
                    n(q.y),
                    n(q.size),
                    n(q.size),
                    xml_escape(&q.background),
                    xml_escape(&q.color),
                ));
                reports.push(plain_report(e));
            }
            Element::Line(l) => {
                out.push_str(&format!(
                    r#"<rect id="el-{id}" x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
                    n(l.x),
                    n(l.y),
                    n(l.w),
                    n(l.thickness),
                    xml_escape(&l.color)
                ));
                reports.push(plain_report(e));
            }
        }
    }
    out.push_str("</svg>");
    Ok(BuiltSvg {
        svg: out,
        elements: reports,
        text_lines,
    })
}

fn plain_report(e: &Element) -> ElementReport {
    let (x, y, w, h) = e.bounds();
    ElementReport {
        id: e.id().to_string(),
        x,
        y,
        w,
        h,
        lines: 0,
        size_pt: None,
        shrunk: false,
        overflow: false,
        missing_glyphs: Vec::new(),
    }
}

fn text_svg(
    out: &mut String,
    id: &str,
    t: &TextElement,
    input: &SvgInput,
    m: &mut Measurer,
) -> (ElementReport, Vec<String>) {
    let paragraphs = resolve_paragraphs(&t.text, input.values, input.doc.digits);
    let spec = BlockSpec::from_element(t);
    let layout = layout_block(m, &spec, &paragraphs);
    let size_mm = layout.size_pt * PT_TO_MM;
    let line_h = layout.line_height_mm(&spec);
    let (asc, desc) = face_metrics(&t.font, t.weight);
    let content_h = (asc - desc) * size_mm;
    let half_leading = (line_h - content_h) / 2.0;
    let block_h = layout.lines.len() as f64 * line_h;
    let top = t.y + (t.h - block_h) / 2.0;
    let (anchor, ax) = match t.align {
        Align::Right => ("end", t.x + t.w),
        Align::Center => ("middle", t.x + t.w / 2.0),
        Align::Left => ("start", t.x),
    };
    out.push_str(&format!(
        r#"<g id="el-{id}" font-family="{}" font-weight="{}" font-size="{}" fill="{}" text-anchor="{anchor}"{}>"#,
        xml_escape(&family_attr(&t.font)),
        t.weight,
        n(size_mm),
        xml_escape(&t.color),
        opacity_attr(t.opacity),
    ));
    for (i, line) in layout.lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let baseline = top + i as f64 * line_h + half_leading + asc * size_mm;
        out.push_str(&format!(
            r#"<text x="{}" y="{}">{}</text>"#,
            n(ax),
            n(baseline),
            xml_escape(line)
        ));
    }
    out.push_str("</g>");
    let all_text: String = paragraphs.join("\n");
    let missing = missing_glyphs(&t.font, t.weight, &all_text)
        .into_iter()
        .map(|c| c.to_string())
        .collect();
    (
        ElementReport {
            id: t.id.clone(),
            x: t.x,
            y: t.y,
            w: t.w,
            h: t.h,
            lines: layout.lines.len(),
            size_pt: Some(layout.size_pt),
            shrunk: layout.shrunk,
            overflow: layout.overflow,
            missing_glyphs: missing,
        },
        layout.lines,
    )
}
