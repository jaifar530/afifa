// SPDX-License-Identifier: AGPL-3.0-or-later

//! Certificate images (AF-018 plan sections 5 "Images", 8.2 and 8.3): upload (raw body, no
//! multipart), list, show, delete when unused. Images are kept in PostgreSQL, deduplicated by
//! SHA-256, immutable, and capped in total (`CERTIFICATE_ASSETS_MAX_TOTAL_MB`).

use axum::{
    body::Bytes,
    extract::{rejection::BytesRejection, Path, Query, State},
    http::{
        header::{CACHE_CONTROL, CONTENT_TYPE, ETAG},
        HeaderMap, HeaderValue, StatusCode,
    },
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{bad_request, not_found, not_modified, require, ApiResult};
use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::Permission;
use crate::certificates::assets::{check_upload, AssetCheckError, AssetUse, CheckedImage};

/// Longest kept file name.
const MAX_ORIGINAL_NAME: usize = 200;

#[derive(sqlx::FromRow)]
struct AssetRow {
    id: Uuid,
    width_px: i32,
    height_px: i32,
    mime: String,
    byte_size: i32,
    original_name: Option<String>,
    created_at: DateTime<Utc>,
}

fn upload_answer(id: Uuid, c: &CheckedImage, byte_size: usize) -> Value {
    json!({
        "id": id,
        "width_px": c.width,
        "height_px": c.height,
        "mime": c.kind.mime(),
        "byte_size": byte_size,
    })
}

fn too_large(reason: &str) -> CodedError {
    CodedError::new(StatusCode::PAYLOAD_TOO_LARGE, "certificate_asset_too_large")
        .with("reason", reason)
}

/// Stores checked bytes, or returns the row that already holds them. `Ok((id, created))`.
async fn store(
    state: &AppState,
    user: &AuthenticatedUser,
    bytes: &[u8],
    checked: &CheckedImage,
    name: Option<&str>,
    enforce_total: bool,
) -> ApiResult<(Uuid, bool)> {
    let existing: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM certificate_assets WHERE sha256 = $1")
            .bind(&checked.sha256)
            .fetch_optional(&state.db)
            .await?;
    if let Some(id) = existing {
        return Ok((id, false));
    }
    if enforce_total {
        let used: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(byte_size), 0)::BIGINT FROM certificate_assets",
        )
        .fetch_one(&state.db)
        .await?;
        if used + bytes.len() as i64 > state.config.certificates.assets_max_total_bytes() {
            return Err(
                too_large("total").with("limit_mb", state.config.certificates.assets_max_total_mb)
            );
        }
    }
    // A concurrent upload of the same bytes wins the unique hash; take its row.
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO certificate_assets (sha256, mime, width_px, height_px, byte_size, data, original_name, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (sha256) DO NOTHING RETURNING id",
    )
    .bind(&checked.sha256)
    .bind(checked.kind.mime())
    .bind(checked.width as i32)
    .bind(checked.height as i32)
    .bind(bytes.len() as i32)
    .bind(bytes)
    .bind(name)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?;
    match id {
        Some(id) => Ok((id, true)),
        None => {
            let id: Uuid =
                sqlx::query_scalar("SELECT id FROM certificate_assets WHERE sha256 = $1")
                    .bind(&checked.sha256)
                    .fetch_one(&state.db)
                    .await?;
            Ok((id, false))
        }
    }
}

/// Stores a built-in image (a starter background, the logo) the same way as an upload.
pub(crate) async fn store_builtin(
    state: &AppState,
    user: &AuthenticatedUser,
    bytes: &[u8],
    name: &str,
) -> ApiResult<Uuid> {
    let owned = bytes.to_vec();
    let checked = state
        .certificates
        .pool
        .run(move || Ok(check_upload(&owned, AssetUse::Background)))
        .await
        .map_err(|_| CodedError::server())?
        .map_err(|e| {
            tracing::error!(?e, name, "built-in certificate image refused");
            CodedError::server()
        })?;
    Ok(store(state, user, bytes, &checked, Some(name), false)
        .await?
        .0)
}

#[derive(Deserialize)]
pub struct UploadQuery {
    #[serde(rename = "use")]
    pub use_: Option<String>,
    pub name: Option<String>,
}

/// `POST /api/certificate-assets?use=background|image&name=…` with the image as the raw body.
/// Answers `201 {id, width_px, height_px, mime, byte_size}`, or `200` with the existing id
/// when the same bytes were uploaded before. Refusals: `413 certificate_asset_too_large`
/// (`reason`: `bytes`, `dimensions`, `total`), `400 certificate_asset_invalid` (`reason`:
/// `empty`, `format`, `header`, `decode`).
pub async fn upload_asset(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Query(q): Query<UploadQuery>,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require(&user, Permission::CertificateTemplates)?;
    let use_ = AssetUse::parse(q.use_.as_deref())
        .ok_or_else(|| bad_request("invalid_use").with("field", "use"))?;
    let bytes = body.map_err(|e| match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => too_large("bytes"),
        _ => CodedError::new(StatusCode::BAD_REQUEST, "certificate_asset_invalid")
            .with("reason", "body"),
    })?;
    let name = super::clean_line(q.name.as_deref(), MAX_ORIGINAL_NAME)
        .ok()
        .flatten();
    let owned = bytes.clone();
    let checked = state
        .certificates
        .pool
        .run(move || Ok(check_upload(&owned, use_)))
        .await
        .map_err(|_| CodedError::server())?
        .map_err(|e| match e {
            AssetCheckError::TooLarge(reason) => too_large(reason),
            AssetCheckError::Invalid(reason) => {
                CodedError::new(StatusCode::BAD_REQUEST, "certificate_asset_invalid")
                    .with("reason", reason)
            }
        })?;
    let (id, created) = store(&state, &user, &bytes, &checked, name.as_deref(), true).await?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(upload_answer(id, &checked, bytes.len()))))
}

/// `GET /api/certificate-assets`: every image, newest first, with `in_use`.
pub async fn list_assets(
    State(state): State<AppState>,
    user: AuthenticatedUser,
) -> ApiResult<Json<Value>> {
    require(&user, Permission::CertificateTemplates)?;
    let rows: Vec<(AssetRow, bool)> = sqlx::query_as::<_, (Uuid, i32, i32, String, i32, Option<String>, DateTime<Utc>, bool)>(
        "SELECT a.id, a.width_px, a.height_px, a.mime, a.byte_size, a.original_name, a.created_at, \
         EXISTS (SELECT 1 FROM certificate_asset_refs r WHERE r.asset_id = a.id) \
         FROM certificate_assets a ORDER BY a.created_at DESC",
    )
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|(id, width_px, height_px, mime, byte_size, original_name, created_at, in_use)| {
        (
            AssetRow { id, width_px, height_px, mime, byte_size, original_name, created_at },
            in_use,
        )
    })
    .collect();
    let items: Vec<Value> = rows
        .into_iter()
        .map(|(a, in_use)| {
            json!({
                "id": a.id,
                "width_px": a.width_px,
                "height_px": a.height_px,
                "mime": a.mime,
                "byte_size": a.byte_size,
                "original_name": a.original_name,
                "created_at": a.created_at,
                "in_use": in_use,
            })
        })
        .collect();
    Ok(Json(Value::Array(items)))
}

/// `GET /api/certificate-assets/{id}`: the image bytes (immutable, cached by the browser).
pub async fn get_asset(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    require(&user, Permission::CertificateTemplates)?;
    let row: Option<(String, String, Vec<u8>)> =
        sqlx::query_as("SELECT mime, sha256, data FROM certificate_assets WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (mime, sha, data) = row.ok_or_else(not_found)?;
    let etag = format!("\"{sha}\"");
    if not_modified(&headers, &etag) {
        return Ok(StatusCode::NOT_MODIFIED.into_response());
    }
    let mut res = Response::new(data.into());
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&mime) {
        h.insert(CONTENT_TYPE, v);
    }
    h.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400, immutable"),
    );
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(ETAG, v);
    }
    Ok(res)
}

/// `DELETE /api/certificate-assets/{id}`: only when no template or certificate uses it
/// (`409 certificate_asset_in_use`).
pub async fn delete_asset(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    require(&user, Permission::CertificateTemplates)?;
    let in_use: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM certificate_asset_refs WHERE asset_id = $1)",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    if in_use {
        return Err(CodedError::new(
            StatusCode::CONFLICT,
            "certificate_asset_in_use",
        ));
    }
    let deleted = sqlx::query("DELETE FROM certificate_assets WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await;
    match deleted {
        Ok(r) if r.rows_affected() == 0 => Err(not_found()),
        Ok(_) => {
            state.certificates.forget(id);
            Ok(StatusCode::NO_CONTENT)
        }
        // A reference written between the check and the delete (ON DELETE RESTRICT).
        Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("23503") => Err(
            CodedError::new(StatusCode::CONFLICT, "certificate_asset_in_use"),
        ),
        Err(e) => Err(e.into()),
    }
}
