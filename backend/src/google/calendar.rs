// SPDX-License-Identifier: AGPL-3.0-or-later
//! Thin Google Calendar v3 REST client for the teacher's primary calendar.
//!
//! Only the calls the sync worker needs: insert, patch, delete, get, instances
//! and a lookup by private extended property (idempotent inserts). Every write
//! passes `sendUpdates` explicitly (Google's default only emails non-Google
//! guests) and, AF-035 (plan 6), `conferenceDataVersion=1` on every insert
//! and patch, with no conference asked for: at version 1 Google ignores the
//! user's "add Google Meet to events I create" setting.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Who Google emails about a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SendUpdates {
    #[default]
    #[serde(rename = "all")]
    All,
    #[serde(rename = "externalOnly")]
    ExternalOnly,
    #[serde(rename = "none")]
    None,
}

impl SendUpdates {
    pub fn as_str(self) -> &'static str {
        match self {
            SendUpdates::All => "all",
            SendUpdates::ExternalOnly => "externalOnly",
            SendUpdates::None => "none",
        }
    }
}

/// What a failed Calendar call means for the worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiErrorKind {
    /// 429, 403 `rateLimitExceeded`, 403 `userRateLimitExceeded`: back off and retry.
    RateLimited,
    /// 403 `quotaExceeded` ("Calendar usage limits exceeded"): anti-abuse limit
    /// of the teacher's account. Pause that teacher; retrying does not help.
    QuotaExceeded,
    /// 401: the access token is invalid; refresh once and retry.
    Unauthorized,
    /// 404 / 410: the event no longer exists.
    NotFound,
    /// Other 403 (for example `forbiddenForNonOrganizer`). Permanent.
    Forbidden,
    /// Other 4xx. Permanent.
    BadRequest,
    /// 5xx. Retry with backoff.
    Server,
    /// Transport failure or unreadable answer. Retry with backoff.
    Network,
}

impl ApiErrorKind {
    pub fn is_retryable(self) -> bool {
        matches!(
            self,
            ApiErrorKind::RateLimited | ApiErrorKind::Server | ApiErrorKind::Network
        )
    }
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("calendar api {kind:?} (status {status:?}, reason {reason:?})")]
pub struct ApiError {
    pub kind: ApiErrorKind,
    pub status: Option<u16>,
    pub reason: Option<String>,
}

impl ApiError {
    pub fn network(_msg: impl Into<String>) -> Self {
        Self {
            kind: ApiErrorKind::Network,
            status: None,
            reason: None,
        }
    }
}

/// First `errors[].reason` (or `error.status`) of a Google API error body.
fn error_reason(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let err = v.get("error")?;
    if let Some(reason) = err
        .get("errors")
        .and_then(|e| e.as_array())
        .and_then(|a| a.first())
        .and_then(|first| first.get("reason"))
        .and_then(|r| r.as_str())
    {
        return Some(reason.to_string());
    }
    err.get("status")
        .and_then(|s| s.as_str())
        .map(str::to_string)
}

/// Classify a non-2xx Calendar API answer (plan 2.2 and the Calendar errors guide).
pub fn classify(status: u16, body: &str) -> ApiError {
    let reason = error_reason(body);
    let r = reason.as_deref().unwrap_or("");
    let kind = match status {
        429 => ApiErrorKind::RateLimited,
        401 => ApiErrorKind::Unauthorized,
        404 | 410 => ApiErrorKind::NotFound,
        403 => match r {
            "rateLimitExceeded" | "userRateLimitExceeded" => ApiErrorKind::RateLimited,
            "quotaExceeded" => ApiErrorKind::QuotaExceeded,
            _ if body.contains("Calendar usage limits exceeded") => ApiErrorKind::QuotaExceeded,
            _ => ApiErrorKind::Forbidden,
        },
        s if s >= 500 => ApiErrorKind::Server,
        _ => ApiErrorKind::BadRequest,
    };
    ApiError {
        kind,
        status: Some(status),
        reason,
    }
}

pub struct CalendarClient<'a> {
    http: &'a reqwest::Client,
    base: &'a str,
    access_token: &'a str,
}

impl<'a> CalendarClient<'a> {
    pub fn new(http: &'a reqwest::Client, base: &'a str, access_token: &'a str) -> Self {
        Self {
            http,
            base,
            access_token,
        }
    }

    fn events_url(&self, event_id: Option<&str>, suffix: Option<&str>) -> Result<reqwest::Url, ApiError> {
        let mut url = reqwest::Url::parse(&format!("{}/calendars/primary/events", self.base))
            .map_err(|_| ApiError::network("bad calendar base url"))?;
        if let Some(id) = event_id {
            let mut segs = url
                .path_segments_mut()
                .map_err(|_| ApiError::network("bad calendar base url"))?;
            segs.push(id);
            if let Some(s) = suffix {
                segs.push(s);
            }
        }
        Ok(url)
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> Result<Option<Value>, ApiError> {
        let res = req
            .bearer_auth(self.access_token)
            .send()
            .await
            .map_err(|e| ApiError::network(e.without_url().to_string()))?;
        let status = res.status().as_u16();
        let body = res
            .text()
            .await
            .map_err(|e| ApiError::network(e.without_url().to_string()))?;
        if !(200..300).contains(&status) {
            return Err(classify(status, &body));
        }
        if body.trim().is_empty() {
            return Ok(None);
        }
        serde_json::from_str::<Value>(&body)
            .map(Some)
            .map_err(|_| ApiError::network("unreadable calendar response"))
    }

    /// AF-035 (plan 6, step 1): every write is sent at conference data
    /// version 1, whatever its body (`_conference` is kept for the callers:
    /// it only told whether the body carried `conferenceData`).
    fn write_query(
        send_updates: SendUpdates,
        _conference: bool,
    ) -> Vec<(&'static str, &'static str)> {
        vec![
            ("sendUpdates", send_updates.as_str()),
            ("conferenceDataVersion", "1"),
        ]
    }

    pub async fn insert_event(
        &self,
        body: &Value,
        send_updates: SendUpdates,
        conference: bool,
    ) -> Result<Value, ApiError> {
        let url = self.events_url(None, None)?;
        let req = self
            .http
            .post(url)
            .query(&Self::write_query(send_updates, conference))
            .json(body);
        self.send(req)
            .await?
            .ok_or_else(|| ApiError::network("empty insert response"))
    }

    pub async fn patch_event(
        &self,
        event_id: &str,
        body: &Value,
        send_updates: SendUpdates,
        conference: bool,
    ) -> Result<Value, ApiError> {
        let url = self.events_url(Some(event_id), None)?;
        let req = self
            .http
            .patch(url)
            .query(&Self::write_query(send_updates, conference))
            .json(body);
        self.send(req)
            .await?
            .ok_or_else(|| ApiError::network("empty patch response"))
    }

    pub async fn delete_event(&self, event_id: &str, send_updates: SendUpdates) -> Result<(), ApiError> {
        let url = self.events_url(Some(event_id), None)?;
        let req = self
            .http
            .delete(url)
            .query(&[("sendUpdates", send_updates.as_str())]);
        self.send(req).await.map(|_| ())
    }

    pub async fn get_event(&self, event_id: &str) -> Result<Value, ApiError> {
        let url = self.events_url(Some(event_id), None)?;
        let req = self.http.get(url).query(&[("conferenceDataVersion", "1")]);
        self.send(req)
            .await?
            .ok_or_else(|| ApiError::network("empty get response"))
    }

    /// All instances of a recurring event from `time_min`, cancelled ones included.
    pub async fn list_instances(
        &self,
        event_id: &str,
        time_min: DateTime<Utc>,
    ) -> Result<Vec<Value>, ApiError> {
        let mut out = Vec::new();
        let mut page_token: Option<String> = None;
        let time_min = time_min.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        for _ in 0..20 {
            let url = self.events_url(Some(event_id), Some("instances"))?;
            let mut q: Vec<(&str, String)> = vec![
                ("timeMin", time_min.clone()),
                ("showDeleted", "true".into()),
                ("maxResults", "250".into()),
            ];
            if let Some(t) = &page_token {
                q.push(("pageToken", t.clone()));
            }
            let page = self
                .send(self.http.get(url).query(&q))
                .await?
                .unwrap_or(Value::Null);
            if let Some(items) = page.get("items").and_then(|i| i.as_array()) {
                out.extend(items.iter().cloned());
            }
            page_token = page
                .get("nextPageToken")
                .and_then(|t| t.as_str())
                .map(str::to_string);
            if page_token.is_none() {
                break;
            }
        }
        Ok(out)
    }

    /// Find an event Afifa created earlier, by `extendedProperties.private`.
    pub async fn find_by_private_property(
        &self,
        name: &str,
        value: &str,
    ) -> Result<Option<Value>, ApiError> {
        let url = self.events_url(None, None)?;
        let prop = format!("{name}={value}");
        let req = self.http.get(url).query(&[
            ("privateExtendedProperty", prop.as_str()),
            ("maxResults", "5"),
            ("showDeleted", "false"),
        ]);
        let page = self.send(req).await?.unwrap_or(Value::Null);
        Ok(page
            .get("items")
            .and_then(|i| i.as_array())
            .and_then(|a| {
                a.iter()
                    .find(|e| e.get("status").and_then(|s| s.as_str()) != Some("cancelled"))
                    .cloned()
            }))
    }
}

/// Conference state read from an event resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeetState {
    None,
    Pending,
    Success(String),
    Failure,
}

/// The Meet link, when `raw` is `https://meet.google.com/<path>`: scheme
/// https, host exactly `meet.google.com`, no user or port, a non-empty path.
/// Anyone who can edit the teacher's event can change its conference data, so
/// nothing else is stored or shown to students as "the Meet link".
pub fn valid_meet_url(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw.trim()).ok()?;
    let ok = url.scheme() == "https"
        && url.host_str() == Some("meet.google.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && !url.path().trim_matches('/').is_empty();
    ok.then(|| url.to_string())
}

/// AF-035 (plan 6, step 2): Google attached a Meet conference to an event
/// (a `hangoutLink`, or `conferenceData`).
pub fn has_conference(event: &Value) -> bool {
    let link = event
        .get("hangoutLink")
        .and_then(Value::as_str)
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let data = event
        .get("conferenceData")
        .map(|v| !v.is_null())
        .unwrap_or(false);
    link || data
}

pub fn meet_state(event: &Value) -> MeetState {
    let Some(conf) = event.get("conferenceData") else {
        return MeetState::None;
    };
    let raw_video = conf
        .get("entryPoints")
        .and_then(|e| e.as_array())
        .and_then(|a| {
            a.iter().find(|p| p.get("entryPointType").and_then(|t| t.as_str()) == Some("video"))
        })
        .and_then(|p| p.get("uri"))
        .and_then(|u| u.as_str())
        .map(str::to_string)
        .or_else(|| {
            event
                .get("hangoutLink")
                .and_then(|h| h.as_str())
                .map(str::to_string)
        });
    // A link that is not a Google Meet address counts as missing.
    let video = raw_video.and_then(|raw| {
        let valid = valid_meet_url(&raw);
        if valid.is_none() {
            tracing::warn!(
                event_id = event.get("id").and_then(|i| i.as_str()).unwrap_or(""),
                "ignoring a conference link that is not https://meet.google.com/..."
            );
        }
        valid
    });
    let status = conf
        .get("createRequest")
        .and_then(|c| c.get("status"))
        .and_then(|s| s.get("statusCode"))
        .and_then(|s| s.as_str());
    match status {
        Some("pending") => MeetState::Pending,
        Some("failure") => MeetState::Failure,
        _ => match video {
            Some(url) => MeetState::Success(url),
            // "success" without an entry point yet: read the event again later.
            None if status == Some("success") => MeetState::Pending,
            None => MeetState::None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body(code: u16, reason: &str, message: &str) -> String {
        json!({"error": {"code": code, "message": message,
            "errors": [{"domain": "usageLimits", "reason": reason, "message": message}]}})
        .to_string()
    }

    #[test]
    fn classification_matches_google_error_guide() {
        assert_eq!(classify(429, &body(429, "rateLimitExceeded", "Rate Limit Exceeded")).kind, ApiErrorKind::RateLimited);
        assert_eq!(classify(403, &body(403, "rateLimitExceeded", "Rate Limit Exceeded")).kind, ApiErrorKind::RateLimited);
        assert_eq!(classify(403, &body(403, "userRateLimitExceeded", "User Rate Limit Exceeded")).kind, ApiErrorKind::RateLimited);
        assert_eq!(classify(403, &body(403, "quotaExceeded", "Calendar usage limits exceeded.")).kind, ApiErrorKind::QuotaExceeded);
        assert_eq!(classify(403, &body(403, "forbiddenForNonOrganizer", "Shared properties can only be changed by the organizer of the event.")).kind, ApiErrorKind::Forbidden);
        assert_eq!(classify(401, &body(401, "authError", "Invalid Credentials")).kind, ApiErrorKind::Unauthorized);
        assert_eq!(classify(404, "").kind, ApiErrorKind::NotFound);
        assert_eq!(classify(410, &body(410, "deleted", "Resource has been deleted")).kind, ApiErrorKind::NotFound);
        assert_eq!(classify(400, &body(400, "invalid", "Invalid value")).kind, ApiErrorKind::BadRequest);
        assert_eq!(classify(503, "").kind, ApiErrorKind::Server);
        assert_eq!(classify(403, "Calendar usage limits exceeded.").kind, ApiErrorKind::QuotaExceeded);
    }

    #[test]
    fn retryable_kinds() {
        assert!(ApiErrorKind::RateLimited.is_retryable());
        assert!(ApiErrorKind::Server.is_retryable());
        assert!(!ApiErrorKind::QuotaExceeded.is_retryable());
        assert!(!ApiErrorKind::NotFound.is_retryable());
        assert!(!ApiErrorKind::BadRequest.is_retryable());
    }

    #[test]
    fn meet_state_reads_conference_data() {
        let pending = json!({"conferenceData": {"createRequest": {"status": {"statusCode": "pending"}}}});
        assert_eq!(meet_state(&pending), MeetState::Pending);
        let ok = json!({"conferenceData": {
            "createRequest": {"status": {"statusCode": "success"}},
            "entryPoints": [{"entryPointType": "phone", "uri": "tel:+1"}, {"entryPointType": "video", "uri": "https://meet.google.com/abc-defg-hij"}]
        }});
        assert_eq!(meet_state(&ok), MeetState::Success("https://meet.google.com/abc-defg-hij".into()));
        let failed = json!({"conferenceData": {"createRequest": {"status": {"statusCode": "failure"}}}});
        assert_eq!(meet_state(&failed), MeetState::Failure);
        assert_eq!(meet_state(&json!({"id": "x"})), MeetState::None);
        let existing = json!({"conferenceData": {"entryPoints": [{"entryPointType": "video", "uri": "https://meet.google.com/x"}]}});
        assert_eq!(meet_state(&existing), MeetState::Success("https://meet.google.com/x".into()));
    }

    #[test]
    fn only_google_meet_links_are_accepted() {
        assert_eq!(
            valid_meet_url("https://meet.google.com/abc-defg-hij"),
            Some("https://meet.google.com/abc-defg-hij".into())
        );
        assert!(valid_meet_url(" https://meet.google.com/abc-defg-hij?authuser=1 ").is_some());
        for bad in [
            "http://meet.google.com/abc-defg-hij",
            "https://meet.google.com/",
            "https://meet.google.com",
            "https://meet.google.com.evil.example/abc",
            "https://evil.example/meet.google.com/abc",
            "https://user@meet.google.com/abc",
            "https://meet.google.com:8443/abc",
            "https://zoom.us/j/123",
            "javascript:alert(1)",
            "not a url",
        ] {
            assert_eq!(valid_meet_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn meet_state_ignores_links_that_are_not_google_meet() {
        let phishing = json!({"conferenceData": {
            "createRequest": {"status": {"statusCode": "success"}},
            "entryPoints": [{"entryPointType": "video", "uri": "https://meet.example.com/abc"}]
        }});
        // Created but no usable link yet: read again later.
        assert_eq!(meet_state(&phishing), MeetState::Pending);
        let added_later = json!({"conferenceData": {
            "entryPoints": [{"entryPointType": "video", "uri": "https://evil.example/x"}]
        }, "hangoutLink": "https://evil.example/y"});
        assert_eq!(meet_state(&added_later), MeetState::None);
    }

    #[test]
    fn every_write_is_sent_at_conference_data_version_1() {
        for conference in [false, true] {
            let q = CalendarClient::write_query(SendUpdates::All, conference);
            assert!(q.contains(&("conferenceDataVersion", "1")), "{q:?}");
            assert!(q.contains(&("sendUpdates", "all")), "{q:?}");
        }
    }

    #[test]
    fn a_conference_is_seen_in_hangout_link_or_conference_data() {
        assert!(has_conference(
            &json!({"hangoutLink": "https://meet.google.com/abc-defg-hij"})
        ));
        assert!(has_conference(
            &json!({"conferenceData": {"entryPoints": []}})
        ));
        assert!(!has_conference(
            &json!({"conferenceData": null, "hangoutLink": ""})
        ));
        assert!(!has_conference(&json!({"id": "x"})));
    }

    #[test]
    fn send_updates_serialises_like_google_expects() {
        assert_eq!(serde_json::to_string(&SendUpdates::All).unwrap(), "\"all\"");
        assert_eq!(serde_json::to_string(&SendUpdates::None).unwrap(), "\"none\"");
        assert_eq!(SendUpdates::ExternalOnly.as_str(), "externalOnly");
    }
}
