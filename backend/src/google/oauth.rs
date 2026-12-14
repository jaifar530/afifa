// SPDX-License-Identifier: AGPL-3.0-or-later
//! OAuth 2.0 calls to Google's token and revoke endpoints (plan 4.2-4.4).
//!
//! The code comes from the Google Identity Services code model (popup). Access
//! tokens are never stored; only the refresh token is kept, encrypted.

use base64::Engine;
use serde::Deserialize;

use super::config::{GoogleConfig, CALENDAR_SCOPE};

#[derive(Debug, Clone, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub expires_in: i64,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// Space-separated scopes Google actually granted.
    #[serde(default)]
    pub scope: Option<String>,
    /// Present only when an OpenID scope is part of the grant.
    #[serde(default)]
    pub id_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OAuthError {
    /// `400 {"error":"invalid_grant"}`: the code or refresh token is expired,
    /// revoked or already used. The user must connect again.
    #[error("invalid_grant")]
    InvalidGrant,
    /// Any other 4xx answer (wrong client, wrong redirect URI ...). Not retried.
    #[error("google rejected the request: {0}")]
    Rejected(String),
    /// 5xx, 429 or a network problem. Worth retrying later.
    #[error("google unavailable: {0}")]
    Transient(String),
}

#[derive(Deserialize)]
struct OAuthErrorBody {
    #[serde(default)]
    error: Option<String>,
}

/// Map a token-endpoint error answer to [`OAuthError`].
pub fn classify_token_error(status: u16, body: &str) -> OAuthError {
    let code = serde_json::from_str::<OAuthErrorBody>(body)
        .ok()
        .and_then(|b| b.error)
        .unwrap_or_default();
    if status == 429 || status >= 500 {
        return OAuthError::Transient(format!("http {status}"));
    }
    if code == "invalid_grant" {
        return OAuthError::InvalidGrant;
    }
    if code.is_empty() {
        OAuthError::Rejected(format!("http {status}"))
    } else {
        OAuthError::Rejected(code)
    }
}

/// True when the granted scope list contains the calendar scope.
pub fn scope_contains_calendar(scope: Option<&str>) -> bool {
    scope_contains(scope, CALENDAR_SCOPE)
}

/// AF-035: true when the space-separated scope list contains `wanted` exactly.
pub fn scope_contains(scope: Option<&str>, wanted: &str) -> bool {
    scope
        .map(|s| s.split_whitespace().any(|item| item == wanted))
        .unwrap_or(false)
}

/// `sub` and `email` from an ID token returned by the token endpoint. The token
/// came straight from Google over TLS, so the signature is not re-checked
/// (OpenID Connect Core 3.1.3.7 allows this for direct token responses).
pub fn id_token_identity(id_token: &str) -> Option<(String, Option<String>)> {
    let payload = id_token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let sub = v.get("sub")?.as_str()?.to_string();
    let email = v.get("email").and_then(|e| e.as_str()).map(str::to_string);
    Some((sub, email))
}

async fn post_token_form(
    http: &reqwest::Client,
    url: &str,
    form: &[(&str, &str)],
) -> Result<TokenResponse, OAuthError> {
    let res = http
        .post(url)
        .form(form)
        .send()
        .await
        .map_err(|e| OAuthError::Transient(e.without_url().to_string()))?;
    let status = res.status().as_u16();
    let body = res
        .text()
        .await
        .map_err(|e| OAuthError::Transient(e.without_url().to_string()))?;
    if !(200..300).contains(&status) {
        return Err(classify_token_error(status, &body));
    }
    serde_json::from_str::<TokenResponse>(&body)
        .map_err(|_| OAuthError::Transient("unreadable token response".into()))
}

/// Exchange a one-time authorization code for tokens (`access_type=offline` is
/// implied by the code model).
pub async fn exchange_code(
    http: &reqwest::Client,
    cfg: &GoogleConfig,
    code: &str,
) -> Result<TokenResponse, OAuthError> {
    exchange_code_with(http, cfg, code, &cfg.redirect_uri).await
}

/// AF-035: [`exchange_code`] with the redirect URI the page used (checked by
/// the caller).
pub async fn exchange_code_with(
    http: &reqwest::Client,
    cfg: &GoogleConfig,
    code: &str,
    redirect_uri: &str,
) -> Result<TokenResponse, OAuthError> {
    let client_id = cfg.client_id.as_deref().unwrap_or_default();
    let client_secret = cfg.client_secret.as_deref().unwrap_or_default();
    post_token_form(
        http,
        &cfg.oauth_token_url,
        &[
            ("code", code),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("redirect_uri", redirect_uri),
            ("grant_type", "authorization_code"),
        ],
    )
    .await
}

/// Get a fresh access token from a refresh token.
pub async fn refresh_access_token(
    http: &reqwest::Client,
    cfg: &GoogleConfig,
    refresh_token: &str,
) -> Result<TokenResponse, OAuthError> {
    let client_id = cfg.client_id.as_deref().unwrap_or_default();
    let client_secret = cfg.client_secret.as_deref().unwrap_or_default();
    post_token_form(
        http,
        &cfg.oauth_token_url,
        &[
            ("refresh_token", refresh_token),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("grant_type", "refresh_token"),
        ],
    )
    .await
}

/// Revoke a token at Google. A token Google no longer knows (`invalid_token`)
/// counts as revoked.
pub async fn revoke_token(
    http: &reqwest::Client,
    cfg: &GoogleConfig,
    token: &str,
) -> Result<(), OAuthError> {
    let res = http
        .post(&cfg.oauth_revoke_url)
        .form(&[("token", token)])
        .send()
        .await
        .map_err(|e| OAuthError::Transient(e.without_url().to_string()))?;
    let status = res.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(());
    }
    let body = res.text().await.unwrap_or_default();
    if status == 400 && body.contains("invalid_token") {
        return Ok(());
    }
    Err(classify_token_error(status, &body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_grant_is_its_own_class() {
        assert_eq!(
            classify_token_error(400, r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#),
            OAuthError::InvalidGrant
        );
    }

    #[test]
    fn other_client_errors_are_rejections_and_server_errors_are_transient() {
        assert_eq!(
            classify_token_error(401, r#"{"error":"invalid_client"}"#),
            OAuthError::Rejected("invalid_client".into())
        );
        assert_eq!(
            classify_token_error(400, r#"{"error":"redirect_uri_mismatch"}"#),
            OAuthError::Rejected("redirect_uri_mismatch".into())
        );
        assert!(matches!(classify_token_error(503, ""), OAuthError::Transient(_)));
        assert!(matches!(classify_token_error(429, ""), OAuthError::Transient(_)));
    }

    #[test]
    fn scope_check_needs_the_exact_calendar_scope() {
        assert!(scope_contains_calendar(Some(
            "openid https://www.googleapis.com/auth/calendar.events.owned email"
        )));
        assert!(!scope_contains_calendar(Some("openid email profile")));
        assert!(!scope_contains_calendar(Some(
            "https://www.googleapis.com/auth/calendar.events.owned.readonly"
        )));
        assert!(!scope_contains_calendar(None));
    }

    #[test]
    fn id_token_identity_reads_sub_and_email() {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(r#"{"sub":"1234567890","email":"teacher@example.com"}"#);
        let token = format!("eyJhbGciOiJSUzI1NiJ9.{payload}.sig");
        assert_eq!(
            id_token_identity(&token),
            Some(("1234567890".into(), Some("teacher@example.com".into())))
        );
        assert_eq!(id_token_identity("garbage"), None);
    }
}
