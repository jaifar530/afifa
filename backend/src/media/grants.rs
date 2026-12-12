// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use std::time::Duration;

use livekit_api::access_token::VideoGrants;
use livekit_protocol::TrackSource;

use crate::authz::LiveRole;

/// Role of a participant within a specific live session.
/// This is not the same as `users.role`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionRole {
    Teacher,
    ActiveReciter,
    Student,
    /// AF-019 (study 9.2, replaces `Admin`): the admin, or a supervisor in
    /// her teacher's session, listening. Subscribe only.
    Observer,
}

/// A token's life for the class (the teacher and the students), as before.
const CLASS_TOKEN_TTL: Duration = Duration::from_secs(6 * 60 * 60);
/// AF-019 phase 5: an observer's token only has to last until she connects;
/// LiveKit cannot revoke a token, so a short life limits what a kept token
/// is worth once she left the session or lost her scope.
pub const OBSERVER_TOKEN_TTL: Duration = Duration::from_secs(90);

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
            Self::Student | Self::Observer => &[],
        }
    }

    /// The LiveKit role for someone's live-session role (`authz::LiveRole`);
    /// a student who has the microphone is the active reciter.
    pub fn for_live_role(live: LiveRole, is_active_reciter: bool) -> SessionRole {
        match live {
            LiveRole::Teacher => SessionRole::Teacher,
            LiveRole::Observer => SessionRole::Observer,
            LiveRole::Student => {
                if is_active_reciter {
                    SessionRole::ActiveReciter
                } else {
                    SessionRole::Student
                }
            }
        }
    }

    /// How long the access token stays valid.
    pub fn token_ttl(self) -> Duration {
        match self {
            Self::Observer => OBSERVER_TOKEN_TTL,
            Self::Teacher | Self::ActiveReciter | Self::Student => CLASS_TOKEN_TTL,
        }
    }

    /// The same list in the form the room service API takes.
    pub fn publish_source_ids(self) -> Vec<i32> {
        self.publish_sources().iter().map(|s| *s as i32).collect()
    }

    /// Maqraa's classroom model: teacher + active reciter can publish,
    /// everyone else listens. An observer only subscribes: no source and, as
    /// the website sends nothing over LiveKit data, no data either.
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
            can_publish_data: !matches!(self, Self::Observer),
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
    fn students_and_observers_listen_only() {
        for role in [SessionRole::Student, SessionRole::Observer] {
            let g = role.to_video_grants("session-x");
            assert!(!g.can_publish, "{role:?}");
            assert!(g.can_subscribe, "{role:?}");
            assert!(g.can_publish_sources.is_empty(), "{role:?}");
        }
        assert!(SessionRole::Student.to_video_grants("session-x").can_publish_data);
    }

    /// AF-019 phase 5: the observer's grants (the admin and a supervisor
    /// alike, both are `LiveRole::Observer`): subscribe only, no publish
    /// source, no data, a short-lived token. The class keeps its six hours.
    #[test]
    fn observer_grants_subscribe_only() {
        let role = SessionRole::for_live_role(LiveRole::Observer, true);
        assert_eq!(role, SessionRole::Observer, "never the reciter");
        let g = role.to_video_grants("session-x");
        assert!(g.room_join && g.can_subscribe);
        assert!(!g.can_publish && !g.can_publish_data);
        assert!(g.can_publish_sources.is_empty());
        assert!(!g.room_admin && !g.room_create && !g.hidden && !g.recorder);
        assert!(role.token_ttl() <= Duration::from_secs(120));
        for r in [SessionRole::Teacher, SessionRole::ActiveReciter, SessionRole::Student] {
            assert_eq!(r.token_ttl(), Duration::from_secs(6 * 60 * 60), "{r:?}");
        }
        assert_eq!(SessionRole::for_live_role(LiveRole::Student, true), SessionRole::ActiveReciter);
        assert_eq!(SessionRole::for_live_role(LiveRole::Student, false), SessionRole::Student);
        assert_eq!(SessionRole::for_live_role(LiveRole::Teacher, false), SessionRole::Teacher);
    }

    #[test]
    fn nobody_may_publish_a_camera() {
        for role in [SessionRole::Teacher, SessionRole::ActiveReciter, SessionRole::Student, SessionRole::Observer] {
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
