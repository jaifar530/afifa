// SPDX-License-Identifier: AGPL-3.0-or-later

//! Public verification (AF-018 plan section 7): `GET /api/public/certificates/{serial}`, no
//! sign-in. The page `/c/:serial` of the website reads it.
//!
//! | status | fields |
//! |---|---|
//! | `valid` | `status, serial, kind, printed_name, achievement, grade, room_name, issued_on, hijri` |
//! | `replaced` | `status, serial, replaced_by_serial` |
//! | `revoked` | `status, serial` |
//! | `unknown` (404) | `status` |
//!
//! Never: e-mail, short name, teacher, issuer, ids, the file. The typed serial is normalised
//! (case, hyphens, spaces, O→0, I/L→1, Arabic-Indic digits). 30 requests a minute per client
//! address, `429` beyond. Every answer carries `Cache-Control: no-store` and
//! `X-Robots-Tag: noindex`.

use axum::{
    extract::{Path, State},
    http::{header::CACHE_CONTROL, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::NaiveDate;
use serde_json::{json, Value};

use crate::api::extractors::ClientIp;
use crate::api::AppState;
use crate::certificates::serial;

fn answer(status: StatusCode, body: Value) -> Response {
    let mut res = (status, Json(body)).into_response();
    let h = res.headers_mut();
    h.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        HeaderName::from_static("x-robots-tag"),
        HeaderValue::from_static("noindex"),
    );
    res
}

fn unknown() -> Response {
    answer(StatusCode::NOT_FOUND, json!({ "status": "unknown" }))
}

type PublicRow = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    NaiveDate,
    i32,
    i32,
    i32,
    Option<String>,
    String,
);

/// `GET /api/public/certificates/{serial}`.
pub async fn verify_certificate(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Path(raw): Path<String>,
) -> Response {
    if !state.certificates.allow_verify(ip) {
        return answer(
            StatusCode::TOO_MANY_REQUESTS,
            json!({ "error": "too_many_requests", "code": "too_many_requests" }),
        );
    }
    let Some(stored) = serial::normalize(&raw) else {
        return unknown();
    };
    let row: Result<Option<PublicRow>, sqlx::Error> = sqlx::query_as(
        "SELECT c.status, c.serial, c.kind, c.achievement, c.grade, c.snapshot->'values'->>'room_name', \
         c.issued_on, c.hijri_year, c.hijri_month, c.hijri_day, rb.serial, c.printed_name \
         FROM certificates c LEFT JOIN certificates rb ON rb.id = c.replaced_by WHERE c.serial = $1",
    )
    .bind(&stored)
    .fetch_optional(&state.db)
    .await;
    let row = match row {
        Ok(Some(row)) => row,
        Ok(None) => return unknown(),
        Err(e) => {
            tracing::error!(error = %e, "certificate verification query failed");
            return answer(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "server_error", "code": "server_error" }),
            );
        }
    };
    let (
        status,
        serial_stored,
        kind,
        achievement,
        grade,
        room_name,
        issued_on,
        hy,
        hm,
        hd,
        replaced_by,
        printed,
    ) = row;
    let shown = serial::display(&serial_stored);
    let body = match status.as_str() {
        "issued" => json!({
            "status": "valid",
            "serial": shown,
            "kind": kind,
            "printed_name": printed,
            "achievement": achievement,
            "grade": grade,
            "room_name": room_name,
            "issued_on": issued_on,
            "hijri": { "y": hy, "m": hm, "d": hd },
        }),
        "replaced" => json!({
            "status": "replaced",
            "serial": shown,
            "replaced_by_serial": replaced_by.as_deref().map(serial::display),
        }),
        "revoked" => json!({ "status": "revoked", "serial": shown }),
        other => {
            tracing::error!(status = other, "unexpected certificate status");
            return unknown();
        }
    };
    answer(StatusCode::OK, body)
}
