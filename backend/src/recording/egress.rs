// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-007: the recorder is LiveKit Egress ("room composite": the shared screen
//! and every voice of the room, mixed by Egress's own compositor, uploaded
//! straight to the bucket over S3). The rest of the code talks to it through
//! [`Recorder`], so the API tests can use a fake.
//!
//! Never log an `EgressOutput`, `S3Upload` or `EgressInfo` with `{:?}`: the
//! request carries the bucket's secret key.

use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use livekit_api::services::egress::{
    encoding::EncodingOptions, EgressClient, EgressListFilter, EgressListOptions, EgressOutput,
    RoomCompositeOptions,
};
use livekit_api::services::{ServiceError, TwirpError, TwirpErrorCode};
use livekit_protocol as proto;

use crate::config::{RecordingMode, S3Config};
use crate::media::LivekitClient;

use super::RecordingStatus;

/// Time limit of one call to LiveKit.
const CALL_TIMEOUT: Duration = Duration::from_secs(15);

/// Egress layout: the screen share large when there is one, otherwise the
/// participants' placeholders (Afifa uses no cameras).
pub const LAYOUT: &str = "speaker";

/// What to record and where to put it.
#[derive(Debug, Clone)]
pub struct StartRequest {
    pub room_name: String,
    pub object_key: String,
    pub mode: RecordingMode,
    pub video_kbps: u32,
    /// Bucket settings; Egress uploads to `s3.egress_endpoint`.
    pub s3: S3Config,
}

/// The part of LiveKit's `EgressInfo` the backend uses.
#[derive(Debug, Clone, PartialEq)]
pub struct EgressSnapshot {
    pub egress_id: String,
    /// `None` for a status this code does not know.
    pub status: Option<RecordingStatus>,
    pub error: String,
    /// Size of the uploaded file; 0 when Egress did not report it.
    pub size_bytes: i64,
    pub duration_ms: Option<i64>,
    pub ended_at: Option<DateTime<Utc>>,
}

#[derive(Debug, thiserror::Error)]
pub enum RecorderError {
    /// LiveKit does not know this egress (any more).
    #[error("egress not found")]
    NotFound,
    /// The egress already finished, so it cannot be stopped.
    #[error("egress already finished: {0}")]
    AlreadyFinished(String),
    /// LiveKit or Egress refused, or could not be reached.
    #[error("recorder unavailable: {0}")]
    Unavailable(String),
}

// async_trait marks the boxed futures #[must_use]; clippy then flags the trait.
#[allow(clippy::double_must_use)]
#[async_trait]
pub trait Recorder: Send + Sync {
    async fn start(&self, req: &StartRequest) -> Result<EgressSnapshot, RecorderError>;
    async fn stop(&self, egress_id: &str) -> Result<EgressSnapshot, RecorderError>;
    /// `Ok(None)` when LiveKit does not know the egress.
    async fn get(&self, egress_id: &str) -> Result<Option<EgressSnapshot>, RecorderError>;
}

/// LiveKit `EgressStatus` → recording status.
pub fn status_from_egress(code: i32) -> Option<RecordingStatus> {
    use proto::EgressStatus as S;
    match S::try_from(code).ok()? {
        S::EgressStarting => Some(RecordingStatus::Starting),
        S::EgressActive => Some(RecordingStatus::Active),
        S::EgressEnding => Some(RecordingStatus::Ending),
        S::EgressComplete => Some(RecordingStatus::Ready),
        S::EgressFailed | S::EgressAborted | S::EgressLimitReached => Some(RecordingStatus::Failed),
    }
}

fn nanos_to_time(ns: i64) -> Option<DateTime<Utc>> {
    if ns <= 0 {
        return None;
    }
    Utc.timestamp_opt(ns / 1_000_000_000, (ns % 1_000_000_000) as u32).single()
}

impl EgressSnapshot {
    pub fn from_info(info: &proto::EgressInfo) -> Self {
        let file = info.file_results.first();
        let size_bytes = file.map(|f| f.size).unwrap_or(0).max(0);
        let duration_ms = file
            .map(|f| f.duration)
            .filter(|d| *d > 0)
            .map(|d| d / 1_000_000);
        Self {
            egress_id: info.egress_id.clone(),
            status: status_from_egress(info.status),
            error: info.error.clone(),
            size_bytes,
            duration_ms,
            ended_at: nanos_to_time(info.ended_at),
        }
    }
}

/// Frame rate of video recordings; see `encoding_for`.
pub const RECORDING_FPS: i32 = 30;

/// The encoding Egress uses. Every field is set: the library's defaults are
/// 1080p30 at 4500 kbps.
///
/// Frame rate 30 is required, not a taste: with Egress v1.15.0's SDK compositor
/// and a room that has only audio tracks (every Afifa session until the teacher
/// shares her screen), 15, 18 and 20 fps fail within a second ("GStreamer error:
/// clock problem", mp4mux: "Impossible to configure latency"), while 24 and 30
/// work (measured 2026-12-13). 30 is LiveKit's own 720p preset rate.
pub fn encoding_for(mode: RecordingMode, video_kbps: u32) -> EncodingOptions {
    let video = mode == RecordingMode::Video;
    EncodingOptions {
        width: 1280,
        height: 720,
        depth: 24,
        framerate: RECORDING_FPS,
        audio_codec: if video { proto::AudioCodec::Aac } else { proto::AudioCodec::Opus },
        audio_bitrate: 64,
        audio_frequency: 48000,
        video_codec: proto::VideoCodec::H264Main,
        video_bitrate: i32::try_from(video_kbps).unwrap_or(i32::MAX),
        keyframe_interval: 4.0,
        audio_quality: 0,
        video_quality: 0,
    }
}

/// File output and options of the room-composite request.
pub fn room_composite_request(req: &StartRequest) -> (EgressOutput, RoomCompositeOptions) {
    let audio_only = req.mode == RecordingMode::Audio;
    let file = proto::EncodedFileOutput {
        file_type: if audio_only {
            proto::EncodedFileType::Ogg as i32
        } else {
            proto::EncodedFileType::Mp4 as i32
        },
        filepath: req.object_key.clone(),
        // Only the media file goes to the bucket: a manifest would be a second
        // object that the retention job does not know about.
        disable_manifest: true,
        output: Some(proto::encoded_file_output::Output::S3(proto::S3Upload {
            access_key: req.s3.access_key_id.clone(),
            secret: req.s3.secret_access_key.clone(),
            region: req.s3.region.clone(),
            endpoint: req.s3.egress_endpoint.clone(),
            bucket: req.s3.bucket.clone(),
            force_path_style: true,
            ..Default::default()
        })),
    };
    let options = RoomCompositeOptions {
        layout: LAYOUT.to_string(),
        encoding: encoding_for(req.mode, req.video_kbps),
        audio_only,
        video_only: false,
        custom_base_url: String::new(),
    };
    (EgressOutput::File(file), options)
}

fn map_error(e: ServiceError) -> RecorderError {
    match e {
        ServiceError::Twirp(TwirpError::Twirp(code)) => match code.code.as_str() {
            TwirpErrorCode::NOT_FOUND => RecorderError::NotFound,
            TwirpErrorCode::FAILED_PRECONDITION => RecorderError::AlreadyFinished(code.msg),
            _ => RecorderError::Unavailable(format!("{}: {}", code.code, code.msg)),
        },
        other => RecorderError::Unavailable(other.to_string()),
    }
}

async fn with_timeout<T>(
    fut: impl std::future::Future<Output = Result<T, ServiceError>>,
) -> Result<T, RecorderError> {
    match tokio::time::timeout(CALL_TIMEOUT, fut).await {
        Ok(r) => r.map_err(map_error),
        Err(_) => Err(RecorderError::Unavailable("LiveKit did not answer in time".into())),
    }
}

/// [`Recorder`] backed by LiveKit's Egress API (Twirp on `APP_LIVEKIT_HTTP_URL`).
pub struct LivekitRecorder {
    client: std::sync::Arc<LivekitClient>,
}

impl LivekitRecorder {
    pub fn new(client: std::sync::Arc<LivekitClient>) -> Self {
        Self { client }
    }

    fn egress(&self) -> &EgressClient {
        self.client.egress()
    }
}

#[async_trait]
impl Recorder for LivekitRecorder {
    async fn start(&self, req: &StartRequest) -> Result<EgressSnapshot, RecorderError> {
        let (output, options) = room_composite_request(req);
        let info = with_timeout(self.egress().start_room_composite_egress(
            &req.room_name,
            vec![output],
            options,
        ))
        .await?;
        Ok(EgressSnapshot::from_info(&info))
    }

    async fn stop(&self, egress_id: &str) -> Result<EgressSnapshot, RecorderError> {
        let info = with_timeout(self.egress().stop_egress(egress_id)).await?;
        Ok(EgressSnapshot::from_info(&info))
    }

    async fn get(&self, egress_id: &str) -> Result<Option<EgressSnapshot>, RecorderError> {
        let list = with_timeout(self.egress().list_egress(EgressListOptions {
            filter: EgressListFilter::Egress(egress_id.to_string()),
            active: false,
        }))
        .await;
        match list {
            Ok(items) => Ok(items
                .iter()
                .find(|i| i.egress_id == egress_id)
                .map(EgressSnapshot::from_info)),
            Err(RecorderError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::EgressStatus as S;

    #[test]
    fn egress_status_maps_to_recording_status() {
        let cases = [
            (S::EgressStarting, RecordingStatus::Starting),
            (S::EgressActive, RecordingStatus::Active),
            (S::EgressEnding, RecordingStatus::Ending),
            (S::EgressComplete, RecordingStatus::Ready),
            (S::EgressFailed, RecordingStatus::Failed),
            (S::EgressAborted, RecordingStatus::Failed),
            (S::EgressLimitReached, RecordingStatus::Failed),
        ];
        for (egress, want) in cases {
            assert_eq!(status_from_egress(egress as i32), Some(want), "{egress:?}");
        }
        assert_eq!(status_from_egress(99), None);
    }

    #[test]
    fn snapshot_reads_size_duration_and_end() {
        let info = proto::EgressInfo {
            egress_id: "EG_1".into(),
            status: S::EgressComplete as i32,
            ended_at: 1_765_000_000_123_000_000,
            file_results: vec![proto::FileInfo {
                size: 12_345,
                duration: 38_500_000_000,
                ..Default::default()
            }],
            ..Default::default()
        };
        let s = EgressSnapshot::from_info(&info);
        assert_eq!(s.status, Some(RecordingStatus::Ready));
        assert_eq!(s.size_bytes, 12_345);
        assert_eq!(s.duration_ms, Some(38_500));
        assert_eq!(s.ended_at.unwrap().timestamp_millis(), 1_765_000_000_123);
        let empty = EgressSnapshot::from_info(&proto::EgressInfo::default());
        assert_eq!((empty.size_bytes, empty.duration_ms, empty.ended_at), (0, None, None));
    }

    fn start_request(mode: RecordingMode) -> StartRequest {
        StartRequest {
            room_name: "session-x".into(),
            object_key: "recordings/2026/12/s/r.mp4".into(),
            mode,
            video_kbps: 1000,
            s3: S3Config {
                endpoint: "http://afifa-garage:3900".into(),
                egress_endpoint: "http://127.0.0.1:3900".into(),
                public_endpoint: "https://afifa.example".into(),
                region: "garage".into(),
                bucket: "afifa-recordings".into(),
                access_key_id: "GKkey".into(),
                secret_access_key: "very-secret".into(),
            },
        }
    }

    #[test]
    fn video_request_is_720p30_h264_aac_mp4_to_the_egress_endpoint() {
        let (output, options) = room_composite_request(&start_request(RecordingMode::Video));
        assert_eq!(options.layout, "speaker");
        assert!(!options.audio_only && !options.video_only);
        let e = options.encoding;
        assert_eq!((e.width, e.height, e.framerate, e.depth), (1280, 720, 30, 24));
        assert_eq!(e.video_codec, proto::VideoCodec::H264Main);
        assert_eq!(e.video_bitrate, 1000);
        assert_eq!(e.audio_codec, proto::AudioCodec::Aac);
        assert_eq!(e.audio_bitrate, 64);
        assert_eq!(e.keyframe_interval, 4.0);
        let EgressOutput::File(file) = output else { panic!("file output expected") };
        assert_eq!(file.file_type, proto::EncodedFileType::Mp4 as i32);
        assert_eq!(file.filepath, "recordings/2026/12/s/r.mp4");
        assert!(file.disable_manifest);
        let Some(proto::encoded_file_output::Output::S3(s3)) = file.output else {
            panic!("S3 output expected")
        };
        assert_eq!(s3.endpoint, "http://127.0.0.1:3900");
        assert_eq!((s3.bucket.as_str(), s3.region.as_str()), ("afifa-recordings", "garage"));
        assert!(s3.force_path_style);
        assert_eq!((s3.access_key.as_str(), s3.secret.as_str()), ("GKkey", "very-secret"));
    }

    #[test]
    fn audio_request_is_ogg_opus() {
        let (output, options) = room_composite_request(&start_request(RecordingMode::Audio));
        assert!(options.audio_only);
        assert_eq!(options.encoding.audio_codec, proto::AudioCodec::Opus);
        let EgressOutput::File(file) = output else { panic!("file output expected") };
        assert_eq!(file.file_type, proto::EncodedFileType::Ogg as i32);
    }

    #[test]
    fn start_request_debug_hides_the_secret() {
        let out = format!("{:?}", start_request(RecordingMode::Video));
        assert!(!out.contains("very-secret"), "{out}");
        assert!(!out.contains("GKkey"), "{out}");
    }
}
