// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use std::sync::Arc;

use livekit_api::access_token::{AccessToken, AccessTokenError};
use livekit_api::services::egress::EgressClient;
use livekit_api::services::room::RoomClient;
use uuid::Uuid;

use super::config::LivekitConfig;
use super::grants::SessionRole;

#[derive(Clone)]
pub struct LivekitClient {
    config: LivekitConfig,
    room_client: Arc<RoomClient>,
    /// AF-007: recordings (room-composite egress).
    egress_client: Arc<EgressClient>,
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
        let room_client = RoomClient::with_api_key(
            &config.http_url,
            &config.api_key,
            &config.api_secret,
        );
        let egress_client = EgressClient::with_api_key(
            &config.http_url,
            &config.api_key,
            &config.api_secret,
        );
        Ok(Self {
            config,
            room_client: Arc::new(room_client),
            egress_client: Arc::new(egress_client),
        })
    }

    /// LiveKit's Egress API (start, stop and list recordings).
    pub fn egress(&self) -> &EgressClient {
        &self.egress_client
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
        // livekit-api 0.4.12 posts to the exact Twirp path (0.4.11 sent it
        // percent-encoded and LiveKit answered 404; see tests/livekit_twirp_path.rs
        // and the exact-path double in tests/af019_phase5.rs).
        self.room_client
            .remove_participant(&room, &user_id.to_string())
            .await
            .map_err(|e| LivekitError::RoomClient(e.to_string()))
    }

    /// AF-030: closes the session's LiveKit room: everyone still in it is
    /// disconnected (also anyone holding a token without the WebSocket). A
    /// later token for the same session opens the room again.
    pub async fn delete_room(&self, session_id: Uuid) -> Result<(), LivekitError> {
        let room = Self::room_name_for_session(session_id);
        self.room_client
            .delete_room(&room)
            .await
            .map_err(|e| LivekitError::RoomClient(e.to_string()))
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
        use livekit_api::services::room::UpdateParticipantOptions;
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

        self.room_client
            .update_participant(
                &room,
                &identity,
                UpdateParticipantOptions {
                    permission: Some(permission),
                    ..Default::default()
                },
            )
            .await
            .map_err(|e| LivekitError::RoomClient(e.to_string()))?;
        Ok(())
    }
}
