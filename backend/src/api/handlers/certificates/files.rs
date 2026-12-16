// SPDX-License-Identifier: AGPL-3.0-or-later

//! Certificate downloads (AF-018 plan 8.2 and 8.3): PDF, PNG (`?w=` 600 to 3508, default 2000)
//! and a thumbnail, rendered from the certificate's snapshot. The student herself, the admin,
//! the issuer and staff whose scope holds the certificate's halaqah may download; anyone else
//! gets `404`. AF-047: the student only once it is handed over (`404` while held). A revoked or
//! replaced certificate is `410`. Answers carry an `ETag` (certificate,
//! status, render version, file) and `Cache-Control: private, max-age=3600`.

use axum::{
    extract::{Path, Query, State},
    http::{
        header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, ETAG},
        HeaderMap, HeaderValue, StatusCode,
    },
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::{etag_of, not_modified, render_pdf, render_png, verify_address, ApiResult};
use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, CertificateFacts, Permission};
use crate::certificates::doc::{CertificateDoc, Values};
use crate::certificates::serial;

/// PNG download width: default and range.
pub const DEFAULT_PNG_WIDTH: u32 = 2000;
pub const MIN_PNG_WIDTH: u32 = 600;
pub const MAX_PNG_WIDTH: u32 = 3508;
/// Thumbnail width ("my certificates" cards, the staff list).
pub const THUMB_WIDTH: u32 = 480;

/// One certificate with what a download needs.
pub(crate) struct Stored {
    pub id: Uuid,
    pub serial: String,
    pub student_id: Uuid,
    pub room_id: Option<Uuid>,
    pub issued_by: Option<Uuid>,
    pub status: String,
    pub render_version: i32,
    pub replaced_by_serial: Option<String>,
    pub snapshot: Value,
    /// AF-047: handed over to the student (`released_at <= now()`, as the database's clock
    /// tells it; see [`authz::is_released`]).
    pub released: bool,
}

type StoredRow = (
    Uuid,
    String,
    Uuid,
    Option<Uuid>,
    Option<Uuid>,
    String,
    i32,
    Option<String>,
    Value,
    bool,
);

/// Loads a certificate the user may see (`404` otherwise, whether or not it exists).
pub(crate) async fn load_visible(
    state: &AppState,
    user: &AuthenticatedUser,
    id: Uuid,
) -> ApiResult<Stored> {
    let row: Option<StoredRow> = sqlx::query_as(
        "SELECT c.id, c.serial, c.student_id, c.room_id, c.issued_by, c.status, c.render_version, rb.serial, c.snapshot, \
         (c.released_at IS NOT NULL AND c.released_at <= now()) \
         FROM certificates c LEFT JOIN certificates rb ON rb.id = c.replaced_by WHERE c.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let Some((
        id,
        serial,
        student_id,
        room_id,
        issued_by,
        status,
        render_version,
        replaced_by_serial,
        snapshot,
        released,
    )) = row
    else {
        return Err(super::not_found());
    };
    let s = Stored {
        id,
        serial,
        student_id,
        room_id,
        issued_by,
        status,
        render_version,
        replaced_by_serial,
        snapshot,
        released,
    };
    let facts = facts(state, user, &s).await?;
    if !authz::sees_certificate(user.actor(), facts) {
        return Err(super::not_found());
    }
    Ok(s)
}

/// The facts `authz` decides on; the halaqah's relation is asked only when it matters.
pub(crate) async fn facts(
    state: &AppState,
    user: &AuthenticatedUser,
    s: &Stored,
) -> ApiResult<CertificateFacts> {
    let mut room_in_scope = false;
    if let Some(room) = s.room_id {
        if user.can(Permission::CertificatesIssue) && s.issued_by != Some(user.id) {
            room_in_scope = authz::room_relation(&state.db, user.actor(), room)
                .await
                .map_err(CodedError::from)?
                .is_some_and(|a| a.may(Permission::CertificatesIssue));
        }
    }
    Ok(CertificateFacts {
        student_id: s.student_id,
        issued_by: s.issued_by,
        room_in_scope,
        released: s.released,
    })
}

/// Checks [`authz::manages_certificate`] (revoke, re-issue): `403` when she sees it but did
/// not issue it (and is not the admin). AF-047: answers on what the right rests, so a change
/// allowed only while the certificate is held re-checks that in its own statement.
pub(crate) async fn check_manage(
    state: &AppState,
    user: &AuthenticatedUser,
    s: &Stored,
) -> ApiResult<authz::ManageGround> {
    let f = facts(state, user, s).await?;
    authz::manages_certificate(user.actor(), f).map_err(super::denied)
}

/// `410` for a certificate no longer in force.
fn gone(s: &Stored) -> Option<CodedError> {
    match s.status.as_str() {
        "revoked" => Some(CodedError::new(StatusCode::GONE, "certificate_revoked")),
        "replaced" => Some(
            CodedError::new(StatusCode::GONE, "certificate_replaced").with(
                "replaced_by_serial",
                s.replaced_by_serial.as_deref().map(serial::display),
            ),
        ),
        _ => None,
    }
}

/// The snapshot's document and values, and the QR address.
pub(crate) fn snapshot_parts(
    state: &AppState,
    s: &Stored,
) -> ApiResult<(CertificateDoc, Values, String)> {
    let doc = CertificateDoc::from_json(&s.snapshot["doc"]).map_err(|e| {
        tracing::error!(certificate = %s.id, error = %e, "certificate snapshot does not parse");
        CodedError::server()
    })?;
    let values: Values = serde_json::from_value(s.snapshot["values"].clone()).map_err(|e| {
        tracing::error!(certificate = %s.id, error = %e, "certificate values do not parse");
        CodedError::server()
    })?;
    let qr = verify_address(state, &serial::display(&s.serial));
    Ok((doc, values, qr))
}

enum File {
    Pdf,
    Png(u32),
    Thumb,
}

impl File {
    fn tag(&self) -> String {
        match self {
            File::Pdf => "pdf".into(),
            File::Png(w) => format!("png-{w}"),
            File::Thumb => "thumb".into(),
        }
    }
}

async fn serve(
    state: AppState,
    user: AuthenticatedUser,
    id: Uuid,
    file: File,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let s = load_visible(&state, &user, id).await?;
    if let Some(e) = gone(&s) {
        return Err(e);
    }
    let etag = etag_of(&[
        "certificate",
        &s.id.to_string(),
        &s.status,
        &s.render_version.to_string(),
        &file.tag(),
    ]);
    if not_modified(&headers, &etag) {
        return Ok(StatusCode::NOT_MODIFIED.into_response());
    }
    let (doc, values, qr) = snapshot_parts(&state, &s)?;
    let name = format!("certificate-{}", serial::display(&s.serial));
    let (body, mime, disposition) = match file {
        File::Pdf => (
            render_pdf(&state, doc, values, qr).await?,
            "application/pdf",
            Some(format!("attachment; filename=\"{name}.pdf\"")),
        ),
        File::Png(w) => (
            render_png(&state, doc, values, qr, w, false).await?.png,
            "image/png",
            Some(format!("attachment; filename=\"{name}.png\"")),
        ),
        File::Thumb => (
            render_png(&state, doc, values, qr, THUMB_WIDTH, true)
                .await?
                .png,
            "image/png",
            None,
        ),
    };
    let mut res = Response::new(body.into());
    let h = res.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(ETAG, v);
    }
    if let Some(d) = disposition.and_then(|d| HeaderValue::from_str(&d).ok()) {
        h.insert(CONTENT_DISPOSITION, d);
    }
    Ok(res)
}

/// `GET /api/certificates/{id}/file.pdf`.
pub async fn certificate_pdf(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    serve(state, user, id, File::Pdf, headers).await
}

#[derive(Deserialize)]
pub struct PngQuery {
    pub w: Option<u32>,
}

/// `GET /api/certificates/{id}/file.png?w=` (600 to 3508 px, default 2000; outside values are
/// brought into the range).
pub async fn certificate_png(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Query(q): Query<PngQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let w =
        q.w.unwrap_or(DEFAULT_PNG_WIDTH)
            .clamp(MIN_PNG_WIDTH, MAX_PNG_WIDTH);
    serve(state, user, id, File::Png(w), headers).await
}

/// `GET /api/certificates/{id}/thumb.png` (480 px wide, from scaled-down images).
pub async fn certificate_thumb(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    serve(state, user, id, File::Thumb, headers).await
}
