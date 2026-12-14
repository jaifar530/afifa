// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 (plan 3.2, build notes 1.5): the Google Meet REST API v2, for the
//! rooms Afifa makes in an أميرة's Google account with the one permission
//! `meetings.space.created`.
//!
//! [`MeetApi`] is the interface the handlers and jobs use; [`GoogleMeetClient`]
//! is the real one over `reqwest` against `GOOGLE_MEET_API_BASE`, with an
//! access token from AF-009's refresh flow (cached per user, never stored)
//! and AF-009's per-user limiter in front. `AppState::meet` holds it, so tests
//! and the local stack point it at a fake Google (`tests/common/fake_google.rs`,
//! `tools/fake-google/fake_google.py`).
//!
//! Google's answers are read leniently (every field optional): a room's
//! `name` (`spaces/…`) is its permanent key; the meeting code and address can
//! change. The ID of a signed-in participant (`users/…`) is kept as TEXT.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::config::GoogleConfig;
use super::crypto;
use super::limiter::RateLimiter;
use super::oauth::{self, OAuthError};

/// Access types of a room (Google's `config.accessType`).
pub const ACCESS_OPEN: &str = "OPEN";
pub const ACCESS_TRUSTED: &str = "TRUSTED";
pub const ACCESS_RESTRICTED: &str = "RESTRICTED";

/// Pages read at most for one list (a safety stop, far above a حلقة's size).
const MAX_PAGES: usize = 50;

/// The classes of failure the callers act on (build notes 1.5).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MeetError {
    /// 404 / `NOT_FOUND`: the room (or record) is gone.
    #[error("not found")]
    NotFound,
    /// 403 / `PERMISSION_DENIED`: not a room this app may touch.
    #[error("no permission")]
    NoPermission,
    /// The token endpoint answered `invalid_grant`, or Google answered 401
    /// `UNAUTHENTICATED` with a fresh token: she must connect again.
    #[error("dead credential")]
    DeadCredential,
    /// 429 / `RESOURCE_EXHAUSTED`, or Afifa's own limiter.
    #[error("rate limited")]
    RateLimited,
    /// 5xx, a timeout or a network failure.
    #[error("google unavailable: {0}")]
    Unavailable(String),
    /// Anything else (a 400, an unreadable answer, a missing key).
    #[error("{0}")]
    Other(String),
}

impl MeetError {
    /// A short code for `meet_spaces.last_error` and logs.
    pub fn code(&self) -> &'static str {
        match self {
            MeetError::NotFound => "not_found",
            MeetError::NoPermission => "no_permission",
            MeetError::DeadCredential => "invalid_grant",
            MeetError::RateLimited => "rate_limited",
            MeetError::Unavailable(_) => "unavailable",
            MeetError::Other(_) => "error",
        }
    }
}

/// Map a Meet API error answer to [`MeetError`] (Google's standard body
/// `{"error": {"code", "message", "status"}}`). 401 is handled by the caller.
pub fn classify(status: u16, body: &str) -> MeetError {
    let reason = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/status")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    match status {
        404 => MeetError::NotFound,
        429 => MeetError::RateLimited,
        403 if reason == "RESOURCE_EXHAUSTED" => MeetError::RateLimited,
        403 => MeetError::NoPermission,
        401 => MeetError::DeadCredential,
        s if s >= 500 => MeetError::Unavailable(format!("http {s}")),
        s => MeetError::Other(format!("http {s} {reason}").trim().to_string()),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpaceConfig {
    #[serde(default)]
    pub access_type: Option<String>,
    #[serde(default)]
    pub entry_point_access: Option<String>,
    #[serde(default)]
    pub moderation: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveConference {
    #[serde(default)]
    pub conference_record: Option<String>,
}

/// A Meet room (`Space`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    pub name: String,
    #[serde(default)]
    pub meeting_uri: Option<String>,
    #[serde(default)]
    pub meeting_code: Option<String>,
    #[serde(default)]
    pub config: Option<SpaceConfig>,
    #[serde(default)]
    pub active_conference: Option<ActiveConference>,
}

impl Space {
    pub fn access_type(&self) -> Option<&str> {
        self.config.as_ref().and_then(|c| c.access_type.as_deref())
    }

    /// The record of the meeting running in it now, if any.
    pub fn running_conference(&self) -> Option<&str> {
        self.active_conference
            .as_ref()
            .and_then(|a| a.conference_record.as_deref())
    }
}

/// One meeting held in a room (`conferenceRecords`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConferenceRecord {
    pub name: String,
    #[serde(default)]
    pub start_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub end_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub expire_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub space: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignedinUser {
    /// `users/{id}`.
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NamedUser {
    #[serde(default)]
    pub display_name: Option<String>,
}

/// Someone Google reports for a meeting.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub name: String,
    #[serde(default)]
    pub earliest_start_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub latest_end_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub signedin_user: Option<SignedinUser>,
    #[serde(default)]
    pub anonymous_user: Option<NamedUser>,
    #[serde(default)]
    pub phone_user: Option<NamedUser>,
}

impl Participant {
    /// `signed_in` | `anonymous` | `phone` (the values of `meet_participants.kind`).
    pub fn kind(&self) -> &'static str {
        if self.signedin_user.is_some() {
            "signed_in"
        } else if self.phone_user.is_some() {
            "phone"
        } else {
            "anonymous"
        }
    }

    /// The Google account ID after `users/`, exactly as Google wrote it (text:
    /// it is compared with `users.google_sub` as text, never as a number).
    pub fn google_user_id(&self) -> Option<&str> {
        let user = self.signedin_user.as_ref()?.user.as_deref()?;
        let id = user.strip_prefix("users/").unwrap_or(user);
        (!id.is_empty()).then_some(id)
    }

    pub fn display_name(&self) -> Option<&str> {
        self.signedin_user
            .as_ref()
            .and_then(|u| u.display_name.as_deref())
            .or_else(|| {
                self.anonymous_user
                    .as_ref()
                    .and_then(|u| u.display_name.as_deref())
            })
            .or_else(|| {
                self.phone_user
                    .as_ref()
                    .and_then(|u| u.display_name.as_deref())
            })
    }
}

/// One stay of a participant (she may leave and come back).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantSession {
    pub name: String,
    #[serde(default)]
    pub start_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub end_time: Option<DateTime<Utc>>,
}

/// Whose Google account a call is made with: the أميرة who owns the room
/// (her encrypted refresh token from `google_credentials`).
#[derive(Clone)]
pub struct MeetCredential {
    pub user_id: Uuid,
    pub refresh_token_enc: Vec<u8>,
    /// AF-035 fix pass 1 (review 3): calls of the attendance reader, which
    /// leave [`READER_KEEPS`] calls of her minute to the others.
    pub background: bool,
}

/// Calls of an أميرة's minute the attendance reader leaves to the start, the
/// check, the automatic start and «رابط جديد» (fix pass 1, review 3).
pub const READER_KEEPS: f64 = 10.0;

impl MeetCredential {
    /// The same credential for the attendance reader's calls.
    pub fn for_reader(mut self) -> Self {
        self.background = true;
        self
    }
}

impl std::fmt::Debug for MeetCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeetCredential")
            .field("user_id", &self.user_id)
            .finish()
    }
}

/// The Meet calls Afifa makes (build notes 1.5). Lists are read to the end
/// (`pageToken` / `nextPageToken`).
#[allow(clippy::double_must_use)] // the futures async_trait makes are must_use already
#[async_trait::async_trait]
pub trait MeetApi: Send + Sync {
    /// `spaces.create` with `config.accessType`.
    async fn create_space(&self, cred: &MeetCredential, access: &str) -> Result<Space, MeetError>;
    /// `spaces.get` by name.
    async fn get_space(&self, cred: &MeetCredential, name: &str) -> Result<Space, MeetError>;
    /// `spaces.patch` of `config.accessType` only.
    async fn patch_access(
        &self,
        cred: &MeetCredential,
        name: &str,
        access: &str,
    ) -> Result<Space, MeetError>;
    /// `spaces.endActiveConference`.
    async fn end_active_conference(
        &self,
        cred: &MeetCredential,
        name: &str,
    ) -> Result<(), MeetError>;
    /// `conferenceRecords.list` of one room, meetings started at or before
    /// `started_before`, newest first.
    async fn list_conference_records(
        &self,
        cred: &MeetCredential,
        space_name: &str,
        started_before: DateTime<Utc>,
    ) -> Result<Vec<ConferenceRecord>, MeetError>;
    /// `conferenceRecords.participants.list`.
    async fn list_participants(
        &self,
        cred: &MeetCredential,
        record: &str,
    ) -> Result<Vec<Participant>, MeetError>;
    /// `conferenceRecords.participants.participantSessions.list`.
    async fn list_participant_sessions(
        &self,
        cred: &MeetCredential,
        participant: &str,
    ) -> Result<Vec<ParticipantSession>, MeetError>;
    /// Drop a cached access token (after a connect or a disconnect).
    fn forget_token(&self, user_id: Uuid);
}

/// Drop `user_id`'s cached Meet access token.
pub fn forget_token(state: &crate::api::AppState, user_id: Uuid) {
    state.meet.forget_token(user_id);
}

/// The conference-records filter: one room, started at or before `before`
/// (strings double-quoted, RFC 3339 with `Z`).
pub fn records_filter(space_name: &str, before: DateTime<Utc>) -> String {
    format!(
        "space.name = \"{}\" AND start_time <= \"{}\"",
        space_name.replace('"', ""),
        before.to_rfc3339_opts(SecondsFormat::Secs, true)
    )
}

/// The real client (Google, or a fake Google at `GOOGLE_MEET_API_BASE`).
pub struct GoogleMeetClient {
    db: PgPool,
    cfg: GoogleConfig,
    http: reqwest::Client,
    tokens: Mutex<HashMap<Uuid, (String, Instant)>>,
    limiter: Mutex<RateLimiter>,
}

enum Call<'a> {
    Get(&'a str, Vec<(&'a str, String)>),
    Post(&'a str, Value),
    Patch(&'a str, Vec<(&'a str, String)>, Value),
}

impl GoogleMeetClient {
    pub fn new(db: PgPool, cfg: GoogleConfig) -> Self {
        let limiter = RateLimiter::new(cfg.rpm_per_user, cfg.rpm_total);
        Self {
            db,
            cfg,
            http: super::http_client().clone(),
            tokens: Mutex::new(HashMap::new()),
            limiter: Mutex::new(limiter),
        }
    }

    fn cached(&self, user: Uuid) -> Option<String> {
        let tokens = self.tokens.lock().expect("meet token cache");
        tokens
            .get(&user)
            .filter(|(_, exp)| *exp > Instant::now() + StdDuration::from_secs(60))
            .map(|(t, _)| t.clone())
    }

    /// A fresh access token from her refresh token (AF-009's flow). A
    /// rotated refresh token is stored again.
    async fn refresh(&self, cred: &MeetCredential) -> Result<String, MeetError> {
        let key = self
            .cfg
            .token_key
            .ok_or_else(|| MeetError::Other("token_key_missing".into()))?;
        // A token that no longer decrypts (another key) cannot be used again:
        // she must connect again.
        let refresh = crypto::decrypt_str(&key, cred.user_id, &cred.refresh_token_enc)
            .map_err(|_| MeetError::DeadCredential)?;
        let res = match oauth::refresh_access_token(&self.http, &self.cfg, &refresh).await {
            Ok(r) => r,
            Err(OAuthError::InvalidGrant) => return Err(MeetError::DeadCredential),
            Err(OAuthError::Transient(e)) => return Err(MeetError::Unavailable(e)),
            Err(OAuthError::Rejected(e)) => return Err(MeetError::Other(format!("oauth_{e}"))),
        };
        let ttl = res.expires_in.clamp(60, 3600) as u64;
        self.tokens.lock().expect("meet token cache").insert(
            cred.user_id,
            (
                res.access_token.clone(),
                Instant::now() + StdDuration::from_secs(ttl),
            ),
        );
        let rotated = res.refresh_token.as_deref().filter(|t| *t != refresh);
        let blob = rotated.and_then(|t| crypto::encrypt_str(&key, cred.user_id, t).ok());
        let r = sqlx::query(
            "UPDATE google_credentials SET last_refresh_at = now(), \
             refresh_token_enc = COALESCE($2, refresh_token_enc) WHERE user_id = $1",
        )
        .bind(cred.user_id)
        .bind(blob)
        .execute(&self.db)
        .await;
        if let Err(e) = r {
            tracing::warn!(error = %e, "could not note the Google token refresh");
        }
        Ok(res.access_token)
    }

    fn take_rate(&self, cred: &MeetCredential) -> Result<(), MeetError> {
        let keep = if cred.background { READER_KEEPS } else { 0.0 };
        self.limiter
            .lock()
            .expect("meet limiter")
            .try_take_keeping(cred.user_id, keep, Instant::now())
            .map_err(|_| MeetError::RateLimited)
    }

    fn url(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.cfg.meet_api_base,
            path.trim_start_matches('/')
        )
    }

    async fn send(&self, token: &str, call: &Call<'_>) -> Result<(u16, String), MeetError> {
        let req = match call {
            Call::Get(path, query) => self.http.get(self.url(path)).query(query),
            Call::Post(path, body) => self.http.post(self.url(path)).json(body),
            Call::Patch(path, query, body) => {
                self.http.patch(self.url(path)).query(query).json(body)
            }
        };
        let res = req
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| MeetError::Unavailable(e.without_url().to_string()))?;
        let status = res.status().as_u16();
        let body = res
            .text()
            .await
            .map_err(|e| MeetError::Unavailable(e.without_url().to_string()))?;
        Ok((status, body))
    }

    /// One call with her token: the limiter, a cached or fresh token, and one
    /// retry with a fresh token after a 401.
    async fn exec(&self, cred: &MeetCredential, call: Call<'_>) -> Result<Value, MeetError> {
        self.take_rate(cred)?;
        let mut fresh = false;
        let mut token = match self.cached(cred.user_id) {
            Some(t) => t,
            None => {
                fresh = true;
                self.refresh(cred).await?
            }
        };
        loop {
            let (status, body) = self.send(&token, &call).await?;
            if (200..300).contains(&status) {
                if body.trim().is_empty() {
                    return Ok(json!({}));
                }
                return serde_json::from_str(&body)
                    .map_err(|_| MeetError::Other("unreadable meet answer".into()));
            }
            if status == 401 {
                self.forget(cred.user_id);
                if fresh {
                    return Err(MeetError::DeadCredential);
                }
                fresh = true;
                token = self.refresh(cred).await?;
                continue;
            }
            return Err(classify(status, &body));
        }
    }

    fn forget(&self, user: Uuid) {
        self.tokens.lock().expect("meet token cache").remove(&user);
    }

    /// Reads every page of a list into `key`'s items.
    async fn list_all<T: serde::de::DeserializeOwned>(
        &self,
        cred: &MeetCredential,
        path: &str,
        query: Vec<(&str, String)>,
        key: &str,
    ) -> Result<Vec<T>, MeetError> {
        let mut out = Vec::new();
        let mut page_token: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut q = query.clone();
            if let Some(t) = &page_token {
                q.push(("pageToken", t.clone()));
            }
            let v = self.exec(cred, Call::Get(path, q)).await?;
            if let Some(items) = v.get(key) {
                let items: Vec<T> = serde_json::from_value(items.clone())
                    .map_err(|_| MeetError::Other(format!("unreadable {key}")))?;
                out.extend(items);
            }
            page_token = v
                .get("nextPageToken")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
                .map(str::to_string);
            if page_token.is_none() {
                return Ok(out);
            }
        }
        tracing::warn!(path, "Meet list stopped after {MAX_PAGES} pages");
        Ok(out)
    }
}

fn space_of(v: Value) -> Result<Space, MeetError> {
    serde_json::from_value(v).map_err(|_| MeetError::Other("unreadable space".into()))
}

#[async_trait::async_trait]
impl MeetApi for GoogleMeetClient {
    async fn create_space(&self, cred: &MeetCredential, access: &str) -> Result<Space, MeetError> {
        let v = self
            .exec(
                cred,
                Call::Post("spaces", json!({ "config": { "accessType": access } })),
            )
            .await?;
        space_of(v)
    }

    async fn get_space(&self, cred: &MeetCredential, name: &str) -> Result<Space, MeetError> {
        space_of(self.exec(cred, Call::Get(name, Vec::new())).await?)
    }

    async fn patch_access(
        &self,
        cred: &MeetCredential,
        name: &str,
        access: &str,
    ) -> Result<Space, MeetError> {
        let v = self
            .exec(
                cred,
                Call::Patch(
                    name,
                    vec![("updateMask", "config.accessType".to_string())],
                    json!({ "config": { "accessType": access } }),
                ),
            )
            .await?;
        space_of(v)
    }

    async fn end_active_conference(
        &self,
        cred: &MeetCredential,
        name: &str,
    ) -> Result<(), MeetError> {
        let path = format!("{name}:endActiveConference");
        self.exec(cred, Call::Post(&path, json!({})))
            .await
            .map(|_| ())
    }

    async fn list_conference_records(
        &self,
        cred: &MeetCredential,
        space_name: &str,
        started_before: DateTime<Utc>,
    ) -> Result<Vec<ConferenceRecord>, MeetError> {
        let query = vec![
            ("filter", records_filter(space_name, started_before)),
            ("pageSize", "100".to_string()),
        ];
        self.list_all(cred, "conferenceRecords", query, "conferenceRecords")
            .await
    }

    async fn list_participants(
        &self,
        cred: &MeetCredential,
        record: &str,
    ) -> Result<Vec<Participant>, MeetError> {
        let path = format!("{record}/participants");
        self.list_all(
            cred,
            &path,
            vec![("pageSize", "250".to_string())],
            "participants",
        )
        .await
    }

    async fn list_participant_sessions(
        &self,
        cred: &MeetCredential,
        participant: &str,
    ) -> Result<Vec<ParticipantSession>, MeetError> {
        let path = format!("{participant}/participantSessions");
        self.list_all(
            cred,
            &path,
            vec![("pageSize", "250".to_string())],
            "participantSessions",
        )
        .await
    }

    fn forget_token(&self, user_id: Uuid) {
        self.forget(user_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn body(code: u16, status: &str) -> String {
        json!({"error": {"code": code, "message": "m", "status": status}}).to_string()
    }

    #[test]
    fn error_classes_follow_googles_status() {
        assert_eq!(classify(404, &body(404, "NOT_FOUND")), MeetError::NotFound);
        assert_eq!(
            classify(403, &body(403, "PERMISSION_DENIED")),
            MeetError::NoPermission
        );
        assert_eq!(
            classify(403, &body(403, "RESOURCE_EXHAUSTED")),
            MeetError::RateLimited
        );
        assert_eq!(
            classify(429, &body(429, "RESOURCE_EXHAUSTED")),
            MeetError::RateLimited
        );
        assert!(matches!(classify(500, ""), MeetError::Unavailable(_)));
        assert!(matches!(classify(503, "x"), MeetError::Unavailable(_)));
        assert!(matches!(
            classify(400, &body(400, "INVALID_ARGUMENT")),
            MeetError::Other(_)
        ));
    }

    #[test]
    fn filter_quotes_the_room_and_the_time_in_utc() {
        let t = Utc.with_ymd_and_hms(2026, 12, 14, 17, 30, 0).unwrap();
        assert_eq!(
            records_filter("spaces/abc", t),
            "space.name = \"spaces/abc\" AND start_time <= \"2026-12-14T17:30:00Z\""
        );
    }

    #[test]
    fn participants_read_every_kind_and_keep_ids_as_text() {
        let long = "1234567890123456789012345";
        let p: Participant = serde_json::from_value(json!({
            "name": "conferenceRecords/r/participants/1",
            "earliestStartTime": "2026-12-14T17:00:00.123Z",
            "signedinUser": {"user": format!("users/{long}"), "displayName": "Amal"}
        }))
        .unwrap();
        assert_eq!(p.kind(), "signed_in");
        assert_eq!(p.google_user_id(), Some(long));
        assert_eq!(p.display_name(), Some("Amal"));
        assert!(p.latest_end_time.is_none());
        let g: Participant =
            serde_json::from_value(json!({"name": "x", "anonymousUser": {"displayName": "Guest"}}))
                .unwrap();
        assert_eq!(g.kind(), "anonymous");
        assert_eq!(g.google_user_id(), None);
        let ph: Participant =
            serde_json::from_value(json!({"name": "y", "phoneUser": {"displayName": "+968"}}))
                .unwrap();
        assert_eq!(ph.kind(), "phone");
    }

    #[test]
    fn space_reads_access_and_running_meeting() {
        let s: Space = serde_json::from_value(json!({
            "name": "spaces/abc",
            "meetingUri": "https://meet.google.com/abc-mnop-xyz",
            "meetingCode": "abc-mnop-xyz",
            "config": {"accessType": "OPEN", "entryPointAccess": "ALL", "moderation": "OFF"},
            "activeConference": {"conferenceRecord": "conferenceRecords/r1"}
        }))
        .unwrap();
        assert_eq!(s.access_type(), Some("OPEN"));
        assert_eq!(s.running_conference(), Some("conferenceRecords/r1"));
        let bare: Space = serde_json::from_value(json!({"name": "spaces/x"})).unwrap();
        assert_eq!(bare.access_type(), None);
        assert_eq!(bare.running_conference(), None);
    }
}
