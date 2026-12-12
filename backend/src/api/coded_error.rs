// SPDX-License-Identifier: AGPL-3.0-or-later

//! The error answer of the AF-019 phase-2 admin endpoints (role switches, role
//! change, staff invitation, audit log): `{"error": code, "code": code}`,
//! plus fields that help the screen (`409 email_exists` carries the existing
//! account's `id` and `role`). `error` matches the older admin endpoints
//! (`StatusError`), `code` the rest of the API and the website's message map.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{Map, Value};

use crate::api::handlers::auth::{status_code_name, StatusError};

#[derive(Debug)]
pub struct CodedError {
    pub status: StatusCode,
    pub code: &'static str,
    pub extra: Map<String, Value>,
}

impl CodedError {
    pub fn new(status: StatusCode, code: &'static str) -> Self {
        CodedError {
            status,
            code,
            extra: Map::new(),
        }
    }

    /// Adds a field to the body.
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.extra.insert(key.to_string(), value.into());
        self
    }

    pub fn server() -> Self {
        CodedError::new(StatusCode::INTERNAL_SERVER_ERROR, "server_error")
    }
}

impl From<StatusCode> for CodedError {
    fn from(status: StatusCode) -> Self {
        CodedError::new(status, status_code_name(status))
    }
}

impl From<StatusError> for CodedError {
    fn from(e: StatusError) -> Self {
        let mut out = CodedError::new(e.status, e.error);
        if let Some(field) = e.field {
            out = out.with("field", field);
        }
        out
    }
}

impl From<sqlx::Error> for CodedError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!(error = %e, "database error");
        CodedError::server()
    }
}

impl IntoResponse for CodedError {
    fn into_response(self) -> Response {
        let mut body = self.extra;
        body.insert("error".into(), Value::from(self.code));
        body.insert("code".into(), Value::from(self.code));
        (self.status, Json(Value::Object(body))).into_response()
    }
}
