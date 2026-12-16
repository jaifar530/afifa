// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-018 certificates: the HTTP endpoints (plan section 8.3 and the shared contract).
//!
//! - [`templates`]: templates, starters, fonts, previews (`certificate_templates`, admin).
//! - [`assets`]: uploaded images (`certificate_templates`, admin).
//! - [`issue`]: issuing, candidates, lists, "my certificates", revoke, re-issue.
//! - [`files`]: PDF, PNG and thumbnail downloads.
//! - [`public`]: the public verification answer.
//! - [`release`]: AF-047, «التسليم»: handing certificates over to their students.
//!
//! Who may do what is decided in `authz` (`authz::certificates` and the room relation for
//! `CertificatesIssue`); no role is compared here. Errors are `{error, code, …}`
//! ([`CodedError`]), with `path` for document errors.

pub mod assets;
pub mod files;
pub mod issue;
pub mod public;
pub mod release;
pub mod templates;

use std::sync::Arc;

use axum::http::StatusCode;
use chrono::NaiveDate;

use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, Denial, Permission};
use crate::certificates::doc::{CertificateDoc, DocError, Element, Values};
use crate::certificates::render::{prepare, AssetMap, RenderError, RenderInput};
use crate::certificates::runtime::LoadError;
use crate::certificates::svg::ElementReport;

pub type ApiResult<T> = Result<T, CodedError>;

pub(crate) fn forbidden() -> CodedError {
    CodedError::new(StatusCode::FORBIDDEN, "forbidden")
}

pub(crate) fn not_found() -> CodedError {
    CodedError::new(StatusCode::NOT_FOUND, "not_found")
}

pub(crate) fn bad_request(code: &'static str) -> CodedError {
    CodedError::new(StatusCode::BAD_REQUEST, code)
}

/// `403` unless the user's role has `p`. AF-047: when only a role switch refuses it (the
/// certificate switches of «صلاحيات الأدوار»), `403 permission_disabled`.
pub(crate) fn require(user: &AuthenticatedUser, p: Permission) -> ApiResult<()> {
    authz::check(user.actor(), p).map_err(denied)
}

/// The answer to a refusal decided by `authz`: `404` hidden, `403 forbidden`, or `403
/// permission_disabled` (with its message) when a role switch turned it off.
pub(crate) fn denied(d: Denial) -> CodedError {
    match d {
        Denial::Hidden => not_found(),
        Denial::Forbidden => forbidden(),
        Denial::Disabled => CodedError::new(StatusCode::FORBIDDEN, authz::PERMISSION_DISABLED)
            .with("message", authz::PERMISSION_DISABLED_MESSAGE),
    }
}

/// A document error: `400 {error: code, path, message}`.
pub(crate) fn doc_error(e: &DocError) -> CodedError {
    CodedError::new(StatusCode::BAD_REQUEST, e.code)
        .with("path", e.path.clone())
        .with("message", e.message.clone())
}

/// The JSON path of the first place a document refers to `asset`.
pub(crate) fn asset_path(doc: &CertificateDoc, asset: uuid::Uuid) -> String {
    if doc.page.background.as_ref().map(|b| b.asset_id) == Some(asset) {
        return "page.background.asset_id".into();
    }
    for (i, e) in doc.elements.iter().enumerate() {
        if let Element::Image(im) = e {
            if im.asset_id == asset {
                return format!("elements[{i}].asset_id");
            }
        }
    }
    "elements".into()
}

/// A missing image is a document error; anything else is a server error.
pub(crate) fn load_error(doc: &CertificateDoc, e: LoadError) -> CodedError {
    match e {
        LoadError::Missing(id) => {
            CodedError::new(StatusCode::BAD_REQUEST, "certificate_invalid_doc")
                .with("path", asset_path(doc, id))
                .with("message", format!("unknown image {id}"))
        }
        LoadError::Db(e) => CodedError::from(e),
    }
}

pub(crate) fn render_error(doc: &CertificateDoc, e: RenderError) -> CodedError {
    match e {
        RenderError::MissingAsset(id) => load_error(doc, LoadError::Missing(id)),
        other => {
            tracing::error!(error = %other, "certificate render failed");
            CodedError::server()
        }
    }
}

/// Today in the platform's time zone (`APP_DISPLAY_TZ`, Asia/Muscat).
pub(crate) fn today(state: &AppState) -> NaiveDate {
    let tz: chrono_tz::Tz = state
        .config
        .app_display_tz
        .parse()
        .unwrap_or(chrono_tz::Asia::Muscat);
    chrono::Utc::now().with_timezone(&tz).date_naive()
}

/// The site address without scheme (`afifa.om`), for the `{{verify_url}}` text.
pub(crate) fn public_host(state: &AppState) -> String {
    let base = state.config.public_base_url.trim_end_matches('/');
    base.strip_prefix("https://")
        .or_else(|| base.strip_prefix("http://"))
        .unwrap_or(base)
        .to_string()
}

/// The verification address a QR code encodes: `https://afifa.om/c/AF-XXXXX-XXXXX`.
pub(crate) fn verify_address(state: &AppState, serial_display: &str) -> String {
    format!(
        "{}/c/{serial_display}",
        state.config.public_base_url.trim_end_matches('/')
    )
}

/// Sample values of the builder (plan section 4), with today's dates.
pub(crate) fn sample(state: &AppState, long_name: bool) -> (Values, String) {
    let values =
        crate::certificates::doc::sample_values(today(state), &public_host(state), long_name);
    let qr = verify_address(state, "AF-SAMPL-E0000");
    (values, qr)
}

/// A rendered PNG with its size and the element reports.
pub(crate) struct RenderedPng {
    pub png: Vec<u8>,
    pub width_px: u32,
    pub height_px: u32,
    pub boxes: Vec<ElementReport>,
}

/// Renders a PNG `width_px` wide on the render pool. `scaled`: draw scaled-down copies of the
/// images (previews, thumbnails); otherwise the originals (downloads).
pub(crate) async fn render_png(
    state: &AppState,
    doc: CertificateDoc,
    values: Values,
    qr_url: String,
    width_px: u32,
    scaled: bool,
) -> ApiResult<RenderedPng> {
    let assets = state
        .certificates
        .assets_for(&state.db, &doc, scaled.then_some(width_px))
        .await
        .map_err(|e| load_error(&doc, e))?;
    let doc_for_error = doc.clone();
    state
        .certificates
        .pool
        .run(move || {
            let p = prepare(&RenderInput {
                doc: &doc,
                values: &values,
                qr_url: &qr_url,
                assets,
            })?;
            let (w, h) = p.pixel_size(width_px);
            let png = p.render_png(width_px)?;
            Ok(RenderedPng {
                png,
                width_px: w,
                height_px: h,
                boxes: p.elements,
            })
        })
        .await
        .map_err(|e| render_error(&doc_for_error, e))
}

/// Renders the full-size PDF on the render pool, from the original images.
pub(crate) async fn render_pdf(
    state: &AppState,
    doc: CertificateDoc,
    values: Values,
    qr_url: String,
) -> ApiResult<Vec<u8>> {
    let assets: Arc<AssetMap> = state
        .certificates
        .assets_for(&state.db, &doc, None)
        .await
        .map_err(|e| load_error(&doc, e))?;
    let doc_for_error = doc.clone();
    state
        .certificates
        .pool
        .run(move || {
            prepare(&RenderInput {
                doc: &doc,
                values: &values,
                qr_url: &qr_url,
                assets,
            })?
            .render_pdf()
        })
        .await
        .map_err(|e| render_error(&doc_for_error, e))
}

/// Element reports with missing glyphs: a template that has any cannot be published (plan 2.4
/// rule 12). Rendered with the sample values and the long sample name.
pub(crate) async fn missing_glyphs_error(state: &AppState, doc: &CertificateDoc) -> ApiResult<()> {
    for long in [false, true] {
        let (values, qr) = sample(state, long);
        let r = render_png(state, doc.clone(), values, qr, 200, true).await?;
        if let Some(b) = r.boxes.iter().find(|b| !b.missing_glyphs.is_empty()) {
            let index = doc
                .elements
                .iter()
                .position(|e| e.id() == b.id)
                .unwrap_or(0);
            return Err(
                CodedError::new(StatusCode::BAD_REQUEST, "certificate_invalid_doc")
                    .with("path", format!("elements[{index}].text"))
                    .with("message", "characters missing from the font")
                    .with("missing_glyphs", b.missing_glyphs.clone()),
            );
        }
    }
    Ok(())
}

/// Trimmed text of at most `max` characters, without control characters (`None` when empty).
pub(crate) fn clean_line(raw: Option<&str>, max: usize) -> Result<Option<String>, ()> {
    let Some(raw) = raw else { return Ok(None) };
    let s: String = raw
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect::<String>()
        .trim()
        .to_string();
    if s.is_empty() {
        return Ok(None);
    }
    if s.chars().count() > max {
        return Err(());
    }
    Ok(Some(s))
}

/// A strong ETag from parts, quoted.
pub(crate) fn etag_of(parts: &[&str]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for p in parts {
        h.update(p.as_bytes());
        h.update([0u8]);
    }
    let d = h.finalize();
    let hex: String = d.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("\"{hex}\"")
}

/// True when the request's `If-None-Match` holds this ETag.
pub(crate) fn not_modified(headers: &axum::http::HeaderMap, etag: &str) -> bool {
    headers
        .get(axum::http::header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim() == etag || t.trim() == "*"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_line_rules() {
        assert_eq!(clean_line(None, 5), Ok(None));
        assert_eq!(clean_line(Some("  "), 5), Ok(None));
        assert_eq!(clean_line(Some(" ممتاز "), 5), Ok(Some("ممتاز".into())));
        assert_eq!(clean_line(Some("a\u{0007}b"), 5), Ok(Some("ab".into())));
        assert_eq!(clean_line(Some("abcdef"), 5), Err(()));
    }

    #[test]
    fn etags() {
        let a = etag_of(&["x", "1"]);
        assert!(a.starts_with('"') && a.ends_with('"') && a.len() == 34);
        assert_ne!(a, etag_of(&["x1"]));
        let mut h = axum::http::HeaderMap::new();
        h.insert(axum::http::header::IF_NONE_MATCH, a.parse().unwrap());
        assert!(not_modified(&h, &a));
        assert!(!not_modified(&h, &etag_of(&["y"])));
    }
}
