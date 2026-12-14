// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use livekit_api::access_token::{AccessToken, AccessTokenError};
use uuid::Uuid;

use super::config::LivekitConfig;
use super::grants::SessionRole;

#[derive(Clone)]
pub struct LivekitClient {
    config: LivekitConfig,
    http: reqwest::Client,
}

#[derive(Debug, thiserror::Error)]
pub enum LivekitError {
    #[error("access token error: {0}")]
    Token(#[from] AccessTokenError),
    #[error("room client error: {0}")]
    RoomClient(String),
}

impl LivekitClient {
    pub fn new(config: LivekitConfig) -> Result<Self, LivekitError> {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| LivekitError::RoomClient(e.to_string()))?;
        Ok(Self { config, http })
    }

    /// Stable room name for a Maqraa session.
    pub fn room_name_for_session(session_id: Uuid) -> String {
        format!("session-{session_id}")
    }

    /// Mint an access token for a participant joining a session.
    pub fn mint_token(
        &self,
        session_id: Uuid,
        user_id: Uuid,
        user_name: &str,
        role: SessionRole,
    ) -> Result<String, LivekitError> {
        let room = Self::room_name_for_session(session_id);
        let grants = role.to_video_grants(&room);
        let token = AccessToken::with_api_key(&self.config.api_key, &self.config.api_secret)
            .with_identity(&user_id.to_string())
            .with_name(user_name)
            .with_ttl(role.token_ttl())
            .with_grants(grants)
            .to_jwt()?;
        Ok(token)
    }

    /// AF-019 phase 5: removes a participant from a session's LiveKit room
    /// (RoomService.RemoveParticipant). Used when an observer leaves the
    /// session's WebSocket or loses her scope, so nobody listens without
    /// being in the participant list. Not in the room: LiveKit answers an
    /// error, which the caller only logs.
    pub async fn remove_participant(&self, session_id: Uuid, user_id: Uuid) -> Result<(), LivekitError> {
        let room = Self::room_name_for_session(session_id);
        let request = livekit_protocol::RoomParticipantIdentity {
            room: room.clone(),
            identity: user_id.to_string(),
        };
        self.room_service("RemoveParticipant", &room, &request).await
    }

    /// Calls a RoomService method over Twirp (protobuf body).
    ///
    /// livekit-api 0.4's `RoomClient` pushes "/twirp/livekit.RoomService/<method>"
    /// as one URL path segment, so the slashes go out percent-encoded and
    /// LiveKit (checked on v1.13.11) answers a plain-text 404 that the client
    /// cannot decode: every RoomService call failed. The path is built here.
    async fn room_service<M: prost::Message>(
        &self,
        method: &str,
        room: &str,
        request: &M,
    ) -> Result<(), LivekitError> {
        let token = AccessToken::with_api_key(&self.config.api_key, &self.config.api_secret)
            .with_ttl(std::time::Duration::from_secs(60))
            .with_grants(livekit_api::access_token::VideoGrants {
                room_admin: true,
                room: room.to_string(),
                ..Default::default()
            })
            .to_jwt()?;
        let url = format!(
            "{}/twirp/livekit.RoomService/{method}",
            self.config.http_url.trim_end_matches('/')
        );
        let resp = self
            .http
            .post(url)
            .bearer_auth(token)
            .header(reqwest::header::CONTENT_TYPE, "application/protobuf")
            .body(request.encode_to_vec())
            .send()
            .await
            .map_err(|e| LivekitError::RoomClient(e.to_string()))?;
        let status = resp.status();
        if status.is_success() {
            return Ok(());
        }
        let body = resp.text().await.unwrap_or_default();
        Err(LivekitError::RoomClient(format!(
            "{method}: HTTP {status}: {}",
            body.chars().take(200).collect::<String>()
        )))
    }

    /// Returns the WebSocket URL clients use to connect.
    pub fn ws_url(&self) -> &str {
        &self.config.url
    }

    /// Scaffolded helper for P5.
    #[allow(dead_code)]
    pub async fn set_participant_can_publish(
        &self,
        session_id: Uuid,
        user_id: Uuid,
        can_publish: bool,
    ) -> Result<(), LivekitError> {
        use livekit_protocol::ParticipantPermission;

        let room = Self::room_name_for_session(session_id);
        let identity = user_id.to_string();

        // Granting publish rights makes the participant the active reciter:
        // microphone only, the same as a reciter's token.
        let can_publish_sources = if can_publish {
            SessionRole::ActiveReciter.publish_source_ids()
        } else {
            Vec::new()
        };
        let permission = ParticipantPermission {
            can_subscribe: true,
            can_publish,
            can_publish_data: true,
            can_publish_sources,
            ..Default::default()
        };

        let request = livekit_protocol::UpdateParticipantRequest {
            room: room.clone(),
            identity,
            permission: Some(permission),
            ..Default::default()
        };
        self.room_service("UpdateParticipant", &room, &request).await
    }
}
