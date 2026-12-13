// SPDX-License-Identifier: AGPL-3.0-or-later

//! Certificate templates (AF-018 plan sections 3, 5 and 8.3): list, read, create, save with an
//! optimistic version, delete, publish, archive, duplicate, create from a starter; the fonts
//! list; the builder preview; the sample PDF and the thumbnail.

use axum::{
    extract::{Path, State},
    http::{
        header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, ETAG},
        HeaderMap, HeaderValue, StatusCode,
    },
    response::{IntoResponse, Response},
    Json,
};
use base64::Engine;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use super::{
    bad_request, doc_error, etag_of, missing_glyphs_error, not_found, not_modified, render_pdf,
    render_png, require, sample, ApiResult,
};
use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, Permission};
use crate::certificates::doc::{
    check_free_text, Align, CertificateDoc, Direction, Element, TextElement, FONT_FAMILIES,
};
use crate::certificates::kind::Kind;
use crate::certificates::starters::{self, Starter};

/// Longest template name.
pub const MAX_NAME_CHARS: usize = 120;
/// Width of a template thumbnail.
pub const THUMB_WIDTH_PX: u32 = 480;
/// Default and largest preview width.
pub const PREVIEW_WIDTH_PX: u32 = 1400;
pub const MAX_PREVIEW_WIDTH_PX: u32 = 2000;
pub const MIN_PREVIEW_WIDTH_PX: u32 = 200;

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct TemplateRow {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub teachers_can_issue: bool,
    pub doc: Value,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const TEMPLATE_COLUMNS: &str =
    "id, name, kind, status, teachers_can_issue, doc, version, created_at, updated_at";

impl TemplateRow {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "kind": self.kind,
            "status": self.status,
            "teachers_can_issue": self.teachers_can_issue,
            "version": self.version,
            "doc": self.doc,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        })
    }

    /// The stored document (always valid: it was checked when saved).
    pub fn parsed_doc(&self) -> ApiResult<CertificateDoc> {
        CertificateDoc::from_json(&self.doc).map_err(|e| {
            tracing::error!(template = %self.id, error = %e, "stored certificate document does not parse");
            CodedError::server()
        })
    }

    pub fn is_published(&self) -> bool {
        self.status == "published"
    }
}

pub(crate) async fn load_template(db: &PgPool, id: Uuid) -> ApiResult<TemplateRow> {
    sqlx::query_as::<_, TemplateRow>(&format!(
        "SELECT {TEMPLATE_COLUMNS} FROM certificate_templates WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or_else(not_found)
}

fn parse_kind(kind: &str) -> ApiResult<Kind> {
    Kind::parse(kind).ok_or_else(|| bad_request("invalid_kind").with("field", "kind"))
}

/// A template name: 1 to 120 characters, no ijazah wording.
fn check_name(state: &AppState, raw: &str) -> ApiResult<String> {
    let name = super::clean_line(Some(raw), MAX_NAME_CHARS)
        .map_err(|_| bad_request("invalid_name").with("field", "name"))?
        .ok_or_else(|| bad_request("invalid_name").with("field", "name"))?;
    check_free_text("name", &name, state.config.certificates.validate_options())
        .map_err(|e| doc_error(&e))?;
    Ok(name)
}

/// Parses and validates a document sent by the builder.
fn check_doc(state: &AppState, raw: &Value) -> ApiResult<CertificateDoc> {
    let doc = CertificateDoc::from_json(raw).map_err(|e| doc_error(&e))?;
    doc.validate(state.config.certificates.validate_options())
        .map_err(|errors| doc_error(&errors[0]))?;
    Ok(doc)
}

/// Every image the document names must exist.
async fn check_assets_exist(db: &PgPool, doc: &CertificateDoc) -> ApiResult<()> {
    let ids = doc.asset_ids();
    if ids.is_empty() {
        return Ok(());
    }
    let found: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM certificate_assets WHERE id = ANY($1)")
            .bind(&ids)
            .fetch_all(db)
            .await?;
    if let Some(missing) = ids.into_iter().find(|id| !found.contains(id)) {
        return Err(bad_request("certificate_invalid_doc")
            .with("path", super::asset_path(doc, missing))
            .with("message", format!("unknown image {missing}")));
    }
    Ok(())
}

/// The publish checks: verifiable (a QR code or `{{serial}}`) and no missing glyph.
async fn check_publishable(state: &AppState, doc: &CertificateDoc) -> ApiResult<()> {
    doc.validate_publishable(state.config.certificates.validate_options())
        .map_err(|errors| doc_error(&errors[0]))?;
    missing_glyphs_error(state, doc).await
}

/// Rewrites a template's image references from its document.
async fn write_template_refs(
    conn: &mut PgConnection,
    template: Uuid,
    doc: &CertificateDoc,
) -> ApiResult<()> {
    sqlx::query("DELETE FROM certificate_asset_refs WHERE template_id = $1")
        .bind(template)
        .execute(&mut *conn)
        .await?;
    for asset in doc.asset_ids() {
        sqlx::query("INSERT INTO certificate_asset_refs (asset_id, template_id) VALUES ($1, $2)")
            .bind(asset)
            .bind(template)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

async fn insert_template(
    state: &AppState,
    user: &AuthenticatedUser,
    name: &str,
    kind: Kind,
    teachers_can_issue: bool,
    doc: &CertificateDoc,
) -> ApiResult<TemplateRow> {
    let doc_json = serde_json::to_value(doc).map_err(|_| CodedError::server())?;
    let mut tx = state.db.begin().await?;
    let row = sqlx::query_as::<_, TemplateRow>(&format!(
        "INSERT INTO certificate_templates (name, kind, teachers_can_issue, doc, created_by) \
         VALUES ($1, $2, $3, $4, $5) RETURNING {TEMPLATE_COLUMNS}"
    ))
    .bind(name)
    .bind(kind.key())
    .bind(teachers_can_issue)
    .bind(&doc_json)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    write_template_refs(&mut tx, row.id, doc).await?;
    tx.commit().await?;
    Ok(row)
}

// ---------------------------------------------------------------------------------------------
// List and read
// ---------------------------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct ListRow {
    id: Uuid,
    name: String,
    kind: String,
    status: String,
    teachers_can_issue: bool,
    version: i32,
    issued_count: i64,
    doc: Value,
    updated_at: DateTime<Utc>,
}

/// `GET /api/certificate-templates`: every template for the admin; the published ones she may
/// issue from for a teacher or a supervisor. No document in the list; `placeholders` (the
/// fields the document uses) tells the issue form what is required.
pub async fn list_templates(
    State(state): State<AppState>,
    user: AuthenticatedUser,
) -> ApiResult<Json<Value>> {
    if !user.can(Permission::CertificateTemplates) {
        require(&user, Permission::CertificatesIssue)?;
    }
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        "SELECT t.id, t.name, t.kind, t.status, t.teachers_can_issue, t.version, t.doc, t.updated_at, \
         (SELECT COUNT(*) FROM certificates c WHERE c.template_id = t.id AND c.status = 'issued') AS issued_count \
         FROM certificate_templates t WHERE TRUE",
    );
    authz::push_template_scope(&mut qb, user.actor(), "t");
    qb.push(" ORDER BY t.updated_at DESC");
    let rows: Vec<ListRow> = qb.build_query_as().fetch_all(&state.db).await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let placeholders = CertificateDoc::from_json(&r.doc)
                .map(|d| d.placeholders_used())
                .unwrap_or_default();
            json!({
                "id": r.id,
                "name": r.name,
                "kind": r.kind,
                "status": r.status,
                "teachers_can_issue": r.teachers_can_issue,
                "version": r.version,
                "issued_count": r.issued_count,
                "placeholders": placeholders,
                "updated_at": r.updated_at,
            })
        })
        .collect();
    Ok(Json(Value::Array(items)))
}

/// `GET /api/certificate-templates/{id}`.
pub async fn get_template(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificateTemplates)?;
    Ok(Json(load_template(&state.db, id).await?.to_json()))
}

// ---------------------------------------------------------------------------------------------
// Create, save, delete
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct CreateBody {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub teachers_can_issue: bool,
    #[serde(default)]
    pub doc: Option<Value>,
}

/// `POST /api/certificate-templates`: a draft. Without `doc`, the blank starter (a QR code and
/// the serial).
pub async fn create_template(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Json(body): Json<CreateBody>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require(&user, Permission::CertificateTemplates)?;
    let name = check_name(&state, &body.name)?;
    let kind = parse_kind(&body.kind)?;
    let doc = match &body.doc {
        Some(raw) => check_doc(&state, raw)?,
        None => starters::starter_doc(Starter::Blank, kind, None, None),
    };
    check_assets_exist(&state.db, &doc).await?;
    let row = insert_template(&state, &user, &name, kind, body.teachers_can_issue, &doc).await?;
    Ok((StatusCode::CREATED, Json(row.to_json())))
}

#[derive(Deserialize)]
pub struct SaveBody {
    pub name: String,
    pub kind: String,
    pub teachers_can_issue: bool,
    pub doc: Value,
    pub version: i32,
}

/// `PUT /api/certificate-templates/{id}`: saves with the version the builder last read; a
/// stale version is `409 certificate_template_conflict` (with the current `version`). A
/// published template must stay publishable.
pub async fn save_template(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveBody>,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificateTemplates)?;
    let current = load_template(&state.db, id).await?;
    if current.version != body.version {
        return Err(conflict(current.version));
    }
    let name = check_name(&state, &body.name)?;
    let kind = parse_kind(&body.kind)?;
    let doc = check_doc(&state, &body.doc)?;
    check_assets_exist(&state.db, &doc).await?;
    if current.is_published() {
        check_publishable(&state, &doc).await?;
    }
    let doc_json = serde_json::to_value(&doc).map_err(|_| CodedError::server())?;
    let mut tx = state.db.begin().await?;
    let row = sqlx::query_as::<_, TemplateRow>(&format!(
        "UPDATE certificate_templates SET name = $3, kind = $4, teachers_can_issue = $5, doc = $6, \
         version = version + 1, updated_at = now() WHERE id = $1 AND version = $2 \
         RETURNING {TEMPLATE_COLUMNS}"
    ))
    .bind(id)
    .bind(body.version)
    .bind(&name)
    .bind(kind.key())
    .bind(body.teachers_can_issue)
    .bind(&doc_json)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        // Saved by someone else between the read and the write.
        let now: Option<i32> =
            sqlx::query_scalar("SELECT version FROM certificate_templates WHERE id = $1")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        return Err(match now {
            Some(v) => conflict(v),
            None => not_found(),
        });
    };
    write_template_refs(&mut tx, id, &doc).await?;
    tx.commit().await?;
    Ok(Json(row.to_json()))
}

fn conflict(version: i32) -> CodedError {
    CodedError::new(StatusCode::CONFLICT, "certificate_template_conflict").with("version", version)
}

/// `DELETE /api/certificate-templates/{id}`: only a template no certificate was issued from
/// (`409 certificate_template_in_use` otherwise; archive it instead).
pub async fn delete_template(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    require(&user, Permission::CertificateTemplates)?;
    load_template(&state.db, id).await?;
    let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM certificates WHERE template_id = $1")
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    if used > 0 {
        return Err(
            CodedError::new(StatusCode::CONFLICT, "certificate_template_in_use")
                .with("count", used),
        );
    }
    sqlx::query("DELETE FROM certificate_templates WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------------------------
// Status changes and copies
// ---------------------------------------------------------------------------------------------

async fn set_status(state: &AppState, id: Uuid, status: &str) -> ApiResult<TemplateRow> {
    Ok(sqlx::query_as::<_, TemplateRow>(&format!(
        "UPDATE certificate_templates SET status = $2, updated_at = now() WHERE id = $1 RETURNING {TEMPLATE_COLUMNS}"
    ))
    .bind(id)
    .bind(status)
    .fetch_one(&state.db)
    .await?)
}

/// `POST /api/certificate-templates/{id}/publish`: refused when the certificate could not be
/// verified (`certificate_not_verifiable`), a glyph is missing, or the wording is refused. The
/// version does not change, so the builder keeps saving.
pub async fn publish_template(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificateTemplates)?;
    let row = load_template(&state.db, id).await?;
    check_free_text(
        "name",
        &row.name,
        state.config.certificates.validate_options(),
    )
    .map_err(|e| doc_error(&e))?;
    let doc = row.parsed_doc()?;
    check_publishable(&state, &doc).await?;
    Ok(Json(set_status(&state, id, "published").await?.to_json()))
}

/// `POST /api/certificate-templates/{id}/archive`: hidden from issuing; certificates already
/// issued are not touched. Publishing again brings it back.
pub async fn archive_template(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificateTemplates)?;
    load_template(&state.db, id).await?;
    Ok(Json(set_status(&state, id, "archived").await?.to_json()))
}

/// `POST /api/certificate-templates/{id}/duplicate`: a draft copy named «… (نسخة)».
pub async fn duplicate_template(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require(&user, Permission::CertificateTemplates)?;
    let src = load_template(&state.db, id).await?;
    let doc = src.parsed_doc()?;
    let kind = parse_kind(&src.kind)?;
    let mut name = format!("{} (نسخة)", src.name);
    if name.chars().count() > MAX_NAME_CHARS {
        name = src.name.clone();
    }
    let row = insert_template(&state, &user, &name, kind, src.teachers_can_issue, &doc).await?;
    Ok((StatusCode::CREATED, Json(row.to_json())))
}

#[derive(Deserialize)]
pub struct FromStarterBody {
    pub starter: String,
    pub name: String,
    pub kind: String,
}

/// `POST /api/certificate-templates/from-starter`: stores the starter's background and the
/// Afifa logo as images (deduplicated: a second use adds nothing) and creates a draft.
pub async fn from_starter(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Json(body): Json<FromStarterBody>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require(&user, Permission::CertificateTemplates)?;
    let starter = Starter::parse(&body.starter)
        .ok_or_else(|| bad_request("invalid_starter").with("field", "starter"))?;
    let name = check_name(&state, &body.name)?;
    let kind = parse_kind(&body.kind)?;
    let background = match starter.has_background() {
        true => {
            let png = state
                .certificates
                .pool
                .run(move || Ok(starters::background_png(starter).map(<[u8]>::to_vec)))
                .await
                .map_err(|_| CodedError::server())?;
            match png {
                Some(png) => Some(
                    super::assets::store_builtin(
                        &state,
                        &user,
                        &png,
                        &format!("starter-{}.png", starter.key()),
                    )
                    .await?,
                ),
                None => None,
            }
        }
        false => None,
    };
    let logo = match starter.has_logo() {
        true => Some(
            super::assets::store_builtin(&state, &user, starters::logo_png(), "afifa-logo.png")
                .await?,
        ),
        false => None,
    };
    let doc = starters::starter_doc(starter, kind, background, logo);
    let row = insert_template(&state, &user, &name, kind, false, &doc).await?;
    Ok((StatusCode::CREATED, Json(row.to_json())))
}

// ---------------------------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------------------------

/// The family's Arabic label drawn in the family itself (the font menu shows it).
fn font_sample_png(family: &str, label: &str) -> Option<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let text = crate::certificates::layout::xml_escape(label);
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="64" viewBox="0 0 320 64"><text x="310" y="42" font-family="{}" font-size="30" text-anchor="end" fill="#1A1A1A">&#x202B;{text}&#x202C;</text></svg>"##,
        crate::certificates::layout::family_attr(family)
    );
    let tree = usvg::Tree::from_str(&svg, &crate::fonts::usvg_options()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(320, 64)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().ok()
}

/// `GET /api/certificate-fonts`: `[{family, label_ar, label_en, weights, sample_png_base64}]`.
pub async fn list_fonts(
    State(state): State<AppState>,
    user: AuthenticatedUser,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificateTemplates)?;
    let pool = state.certificates.pool.clone();
    let samples = state
        .certificates
        .font_samples
        .get_or_try_init(|| async move {
            pool.run(|| {
                Ok(FONT_FAMILIES
                    .iter()
                    .map(|f| {
                        let png = font_sample_png(f.family, f.label_ar).unwrap_or_default();
                        (
                            f.family,
                            base64::engine::general_purpose::STANDARD.encode(png),
                        )
                    })
                    .collect::<Vec<_>>())
            })
            .await
        })
        .await
        .map_err(|_| CodedError::server())?;
    let items: Vec<Value> = FONT_FAMILIES
        .iter()
        .map(|f| {
            let sample = samples
                .iter()
                .find(|(fam, _)| *fam == f.family)
                .map(|(_, b64)| b64.as_str())
                .unwrap_or("");
            json!({
                "family": f.family,
                "label_ar": f.label_ar,
                "label_en": f.label_en,
                "weights": f.weights,
                "usage": f.usage,
                "sample_png_base64": sample,
            })
        })
        .collect();
    Ok(Json(Value::Array(items)))
}

// ---------------------------------------------------------------------------------------------
// Preview, sample PDF, thumbnail
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct SampleStudent {
    #[serde(default)]
    pub student_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub struct PreviewBody {
    pub doc: Value,
    #[serde(default)]
    pub sample: Option<SampleStudent>,
    #[serde(default)]
    pub long_name: bool,
    #[serde(default)]
    pub width_px: Option<u32>,
}

/// The name values of a real student (the builder's «طالبة حقيقية»).
async fn student_names(db: &PgPool, student: Uuid) -> ApiResult<(String, String)> {
    let full = crate::name_parts::sql_full_name("u.");
    sqlx::query_as::<_, (String, String)>(&format!(
        "SELECT {full}, u.name FROM users u WHERE u.id = $1"
    ))
    .bind(student)
    .fetch_optional(db)
    .await?
    .ok_or_else(not_found)
}

/// `POST /api/certificate-templates/preview`: renders the posted document with sample values
/// (or a chosen student's name) at `width_px` (default 1400) from scaled-down images. Nothing
/// is stored. A document that cannot be drawn (a value out of range, an unknown image) is a
/// `400`; wording and unknown fields are listed in `errors` and the image is still drawn.
pub async fn preview(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Json(body): Json<PreviewBody>,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificateTemplates)?;
    let doc = CertificateDoc::from_json(&body.doc).map_err(|e| doc_error(&e))?;
    let mut errors: Vec<Value> = Vec::new();
    if let Err(list) = doc.validate(state.config.certificates.validate_options()) {
        let structural: Vec<_> = list
            .iter()
            .filter(|e| e.code == "certificate_invalid_doc")
            .collect();
        if let Some(first) = structural.first() {
            let all: Vec<Value> = list
                .iter()
                .map(|e| json!({ "path": e.path, "code": e.code }))
                .collect();
            return Err(doc_error(first).with("errors", all));
        }
        errors = list
            .iter()
            .map(|e| json!({ "path": e.path, "code": e.code, "message": e.message }))
            .collect();
    }
    let width = body
        .width_px
        .unwrap_or(PREVIEW_WIDTH_PX)
        .clamp(MIN_PREVIEW_WIDTH_PX, MAX_PREVIEW_WIDTH_PX);
    let (mut values, qr) = sample(&state, body.long_name);
    if let Some(student) = body.sample.and_then(|s| s.student_id) {
        let (full, short) = student_names(&state.db, student).await?;
        values.set("student_full_name", full);
        values.set("student_short_name", short);
    }
    let r = render_png(&state, doc, values, qr, width, true).await?;
    Ok(Json(json!({
        "png_base64": base64::engine::general_purpose::STANDARD.encode(&r.png),
        "width_px": r.width_px,
        "height_px": r.height_px,
        "boxes": r.boxes,
        "errors": errors,
    })))
}

/// The «نموذج» mark drawn over the sample PDF.
fn with_watermark(mut doc: CertificateDoc) -> CertificateDoc {
    let (w, h) = (doc.page.width_mm, doc.page.height_mm);
    doc.elements.push(Element::Text(TextElement {
        id: "sample-watermark".into(),
        x: 0.0,
        y: h * 0.3,
        w,
        h: h * 0.4,
        text: "نموذج".into(),
        font: "Amiri".into(),
        weight: 700,
        size_pt: (w * 0.45).clamp(40.0, 200.0),
        min_size_pt: Some(20.0),
        color: "#C0392B".into(),
        align: Align::Center,
        direction: Direction::Rtl,
        line_height: 1.2,
        max_lines: 1,
        shrink: Some(true),
        opacity: 0.18,
    }));
    doc
}

fn binary(
    body: Vec<u8>,
    mime: &'static str,
    cache: &'static str,
    extra: &[(axum::http::HeaderName, String)],
) -> Response {
    let mut res = Response::new(body.into());
    let h = res.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    for (k, v) in extra {
        if let Ok(v) = HeaderValue::from_str(v) {
            h.insert(k.clone(), v);
        }
    }
    res
}

/// `GET /api/certificate-templates/{id}/preview.pdf`: the full-size PDF with sample values and
/// a «نموذج» watermark.
pub async fn preview_pdf(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    require(&user, Permission::CertificateTemplates)?;
    let row = load_template(&state.db, id).await?;
    let doc = with_watermark(row.parsed_doc()?);
    let (values, qr) = sample(&state, false);
    let pdf = render_pdf(&state, doc, values, qr).await?;
    Ok(binary(
        pdf,
        "application/pdf",
        "private, no-store",
        &[(
            CONTENT_DISPOSITION,
            "inline; filename=\"certificate-sample.pdf\"".into(),
        )],
    ))
}

/// `GET /api/certificate-templates/{id}/thumb.png`: a small render with sample values. The
/// admin; also a teacher or a supervisor for a template she may issue from (others: 404).
pub async fn template_thumb(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    if !user.can(Permission::CertificateTemplates) {
        require(&user, Permission::CertificatesIssue)?;
    }
    let row = load_template(&state.db, id).await?;
    if !user.can(Permission::CertificateTemplates)
        && !(row.is_published() && authz::issues_from_template(user.role, row.teachers_can_issue))
    {
        return Err(not_found());
    }
    let etag = etag_of(&[
        "template-thumb",
        &row.id.to_string(),
        &row.version.to_string(),
        &row.updated_at.to_rfc3339(),
    ]);
    if not_modified(&headers, &etag) {
        return Ok(StatusCode::NOT_MODIFIED.into_response());
    }
    let (values, qr) = sample(&state, false);
    let r = render_png(&state, row.parsed_doc()?, values, qr, THUMB_WIDTH_PX, true).await?;
    Ok(binary(
        r.png,
        "image/png",
        "private, max-age=3600",
        &[(ETAG, etag)],
    ))
}
