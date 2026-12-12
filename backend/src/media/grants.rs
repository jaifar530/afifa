// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use livekit_api::access_token::VideoGrants;
use livekit_protocol::TrackSource;

/// Role of a participant within a specific live session.
/// This is not the same as `users.role`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionRole {
    Teacher,
    ActiveReciter,
    Student,
    Admin,
}

const TEACHER_SOURCES: &[TrackSource] = &[
    TrackSource::Microphone,
    TrackSource::ScreenShare,
    TrackSource::ScreenShareAudio,
];
const RECITER_SOURCES: &[TrackSource] = &[TrackSource::Microphone];

/// Name of a track source as LiveKit expects it in an access token.
fn token_name(source: TrackSource) -> &'static str {
    match source {
        TrackSource::Camera => "camera",
        TrackSource::Microphone => "microphone",
        TrackSource::ScreenShare => "screen_share",
        TrackSource::ScreenShareAudio => "screen_share_audio",
        TrackSource::Unknown => "unknown",
    }
}

impl SessionRole {
    /// Track sources this role may publish. Sessions are audio only: nobody
    /// may publish a camera, and only the teacher may share a screen.
    pub fn publish_sources(self) -> &'static [TrackSource] {
        match self {
            Self::Teacher => TEACHER_SOURCES,
            Self::ActiveReciter => RECITER_SOURCES,
            Self::Student | Self::Admin => &[],
        }
    }

    /// The same list in the form the room service API takes.
    pub fn publish_source_ids(self) -> Vec<i32> {
        self.publish_sources().iter().map(|s| *s as i32).collect()
    }

    /// Maqraa's classroom model: teacher + active reciter can publish,
    /// everyone else listens.
    pub fn to_video_grants(self, room: &str) -> VideoGrants {
        let can_publish = matches!(self, Self::Teacher | Self::ActiveReciter);
        VideoGrants {
            room_join: true,
            room: room.to_string(),
            can_publish,
            can_publish_sources: self
                .publish_sources()
                .iter()
                .map(|s| token_name(*s).to_string())
                .collect(),
            can_subscribe: true,
            can_publish_data: true,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources(role: SessionRole) -> Vec<String> {
        role.to_video_grants("session-x").can_publish_sources
    }

    #[test]
    fn teacher_publishes_microphone_and_screen_only() {
        let g = SessionRole::Teacher.to_video_grants("session-x");
        assert!(g.can_publish && g.can_subscribe && g.can_publish_data && g.room_join);
        assert_eq!(g.room, "session-x");
        assert_eq!(sources(SessionRole::Teacher), ["microphone", "screen_share", "screen_share_audio"]);
    }

    #[test]
    fn reciter_publishes_microphone_only() {
        let g = SessionRole::ActiveReciter.to_video_grants("session-x");
        assert!(g.can_publish);
        assert_eq!(sources(SessionRole::ActiveReciter), ["microphone"]);
        assert_eq!(SessionRole::ActiveReciter.publish_source_ids(), [TrackSource::Microphone as i32]);
    }

    #[test]
    fn students_and_admins_listen_only() {
        for role in [SessionRole::Student, SessionRole::Admin] {
            let g = role.to_video_grants("session-x");
            assert!(!g.can_publish, "{role:?}");
            assert!(g.can_subscribe && g.can_publish_data, "{role:?}");
            assert!(g.can_publish_sources.is_empty(), "{role:?}");
        }
    }

    #[test]
    fn nobody_may_publish_a_camera() {
        for role in [SessionRole::Teacher, SessionRole::ActiveReciter, SessionRole::Student, SessionRole::Admin] {
            assert!(!sources(role).iter().any(|s| s == "camera"), "{role:?}");
        }
    }

    #[test]
    fn token_names_match_protocol_names() {
        for s in TEACHER_SOURCES {
            assert_eq!(token_name(*s), s.as_str_name().to_ascii_lowercase());
        }
    }
}
