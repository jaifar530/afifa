// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019 phase 2: how a refusal is answered.
//!
//! A refusal caused by an admin switch is `403 {"code": "permission_disabled",
//! "message": …}`, so the website can say "the administration turned this
//! off" instead of a bare "not allowed". Every other refusal keeps the answer
//! its handler gave before (a bare `403`, or the handler's own body with
//! `code: "forbidden"` / `"not_owner"`). Only the admin's switches produce
//! `permission_disabled`, and only for someone the action would otherwise be
//! open to (the halaqah's own teacher): another teacher learns nothing about
//! the switches.
//!
//! Phase 4: an object outside a supervisor's scope is [`Denial::Hidden`],
//! answered `404` (study 6.3: she cannot learn that it exists). Teachers and
//! students keep their `403`.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

/// The refusal code of a switched-off permission.
pub const PERMISSION_DISABLED: &str = "permission_disabled";

/// The text sent with it (the website shows its own translation of the code).
pub const PERMISSION_DISABLED_MESSAGE: &str = "أوقفت الإدارة هذا الإجراء";

/// Why a permission check failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denial {
    /// The role, or the actor's relation to the halaqah, never allows it.
    Forbidden,
    /// An admin switch turned it off for this role.
    Disabled,
    /// Outside a supervisor's scope: answered as if it did not exist (404).
    Hidden,
}

impl Denial {
    /// `forbidden` or `permission_disabled`.
    pub fn code(self) -> &'static str {
        match self {
            Denial::Forbidden => "forbidden",
            Denial::Disabled => PERMISSION_DISABLED,
            Denial::Hidden => "not_found",
        }
    }

    /// `403`, or `404` for [`Denial::Hidden`].
    pub fn status(self) -> StatusCode {
        match self {
            Denial::Forbidden | Denial::Disabled => StatusCode::FORBIDDEN,
            Denial::Hidden => StatusCode::NOT_FOUND,
        }
    }

    /// The body of a `403` in the `{"code": …}` style of the sessions and
    /// schedules handlers: unchanged `{"code": "forbidden"}`, or the switch
    /// refusal.
    pub fn json_body(self) -> Value {
        match self {
            Denial::Forbidden => json!({ "code": "forbidden" }),
            Denial::Disabled => disabled_body(),
            Denial::Hidden => json!({ "code": "not_found" }),
        }
    }
}

/// `{"error", "code", "message"}` of a switch refusal.
pub fn disabled_body() -> Value {
    json!({
        "error": PERMISSION_DISABLED,
        "code": PERMISSION_DISABLED,
        "message": PERMISSION_DISABLED_MESSAGE,
    })
}

/// The error type of handlers that answered with a bare status before phase
/// 2: a bare status still answers exactly as before, a switch refusal gets
/// the `permission_disabled` body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Status(StatusCode),
    Disabled,
}

impl From<StatusCode> for Refused {
    fn from(status: StatusCode) -> Self {
        Refused::Status(status)
    }
}

impl From<Denial> for Refused {
    fn from(d: Denial) -> Self {
        match d {
            Denial::Forbidden => Refused::Status(StatusCode::FORBIDDEN),
            Denial::Disabled => Refused::Disabled,
            Denial::Hidden => Refused::Status(StatusCode::NOT_FOUND),
        }
    }
}

impl Refused {
    /// The bare status (a switch refusal is a `403`), for handlers whose
    /// answer was a bare status before phase 2.
    pub fn status(self) -> StatusCode {
        match self {
            Refused::Status(status) => status,
            Refused::Disabled => StatusCode::FORBIDDEN,
        }
    }

    /// The `{"code": …}` body of the sessions and schedules handlers:
    /// `forbidden`, `not_found`, `server_error`, or the switch refusal.
    pub fn json(self) -> (StatusCode, Json<Value>) {
        match self {
            Refused::Disabled => (StatusCode::FORBIDDEN, Json(disabled_body())),
            Refused::Status(status) => (status, Json(json!({ "code": status_code(status) }))),
        }
    }

    /// The code of a refusal (`forbidden`, `not_found`, `server_error`,
    /// `permission_disabled`), for handlers with their own body shape.
    pub fn code(self) -> &'static str {
        match self {
            Refused::Disabled => PERMISSION_DISABLED,
            Refused::Status(status) => status_code(status),
        }
    }
}

fn status_code(status: StatusCode) -> &'static str {
    match status {
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::FORBIDDEN => "forbidden",
        StatusCode::INTERNAL_SERVER_ERROR => "server_error",
        _ => "error",
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        match self {
            Refused::Status(status) => status.into_response(),
            Refused::Disabled => (StatusCode::FORBIDDEN, Json(disabled_body())).into_response(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bodies() {
        assert_eq!(
            Denial::Forbidden.json_body(),
            json!({ "code": "forbidden" })
        );
        assert_eq!(
            Denial::Disabled.json_body()["code"],
            json!("permission_disabled")
        );
        assert_eq!(
            Refused::from(Denial::Forbidden),
            Refused::Status(StatusCode::FORBIDDEN)
        );
        assert_eq!(Refused::from(Denial::Disabled), Refused::Disabled);
        assert_eq!(Refused::from(Denial::Hidden), Refused::Status(StatusCode::NOT_FOUND));
        assert_eq!(Denial::Hidden.status(), StatusCode::NOT_FOUND);
        assert_eq!(Denial::Disabled.status(), StatusCode::FORBIDDEN);
        assert_eq!(Refused::Status(StatusCode::NOT_FOUND).json().1 .0, json!({ "code": "not_found" }));
        assert_eq!(Refused::Status(StatusCode::FORBIDDEN).json().1 .0, json!({ "code": "forbidden" }));
        assert_eq!(Refused::Disabled.json().1 .0["code"], json!("permission_disabled"));
        assert_eq!(Refused::Disabled.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            Refused::Disabled.into_response().status(),
            StatusCode::FORBIDDEN
        );
    }
}
