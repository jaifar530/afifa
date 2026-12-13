// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-008: the bucket that holds session recordings.
//!
//! Plain S3 only (path style, SigV4), so the bucket can move from the local
//! Garage to AWS S3, DigitalOcean Spaces, R2 or a storage VPS by changing the
//! `S3_*` settings. Requests are signed with the sans-IO crate `rusty-s3` and
//! sent with `reqwest`. Nothing outside this module knows about S3: the rest of
//! the backend uses [`RecordingStore`].
//!
//! Two endpoints: links for browsers are signed for `S3_PUBLIC_ENDPOINT` (the
//! site's `/afifa-recordings/` route in production), the backend's own calls go
//! to `S3_ENDPOINT`. A signature covers the `Host` header, so a link must be
//! fetched through the host it was signed for.

use std::time::Duration;

use async_trait::async_trait;
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};

use crate::config::S3Config;

/// Lifetime of the signatures on the backend's own requests.
const INTERNAL_SIGNATURE_TTL: Duration = Duration::from_secs(60);
/// Timeout of the backend's own requests.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("storage not reachable: {0}")]
    Request(String),
    #[error("storage answered HTTP {0}")]
    Status(u16),
}

/// What the recording code needs from the bucket.
// async_trait marks the boxed futures #[must_use]; clippy then flags the trait.
#[allow(clippy::double_must_use)]
#[async_trait]
pub trait RecordingStore: Send + Sync {
    /// A signed GET link for a browser, valid for `ttl`. With
    /// `attachment_name` the browser saves the file under that name.
    fn presign_get(&self, key: &str, ttl: Duration, attachment_name: Option<&str>) -> String;
    /// The object's size in bytes, or `None` when there is no such object.
    async fn head(&self, key: &str) -> Result<Option<u64>, StoreError>;
    /// Deletes the object. A missing object counts as deleted.
    async fn delete(&self, key: &str) -> Result<(), StoreError>;
    /// The bucket exists and the key may use it.
    async fn check_bucket(&self) -> Result<(), StoreError>;
}

/// The S3 implementation of [`RecordingStore`].
pub struct S3Store {
    internal: Bucket,
    public: Bucket,
    credentials: Credentials,
    http: reqwest::Client,
}

impl std::fmt::Debug for S3Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Store")
            .field("internal", self.internal.base_url())
            .field("public", self.public.base_url())
            .finish_non_exhaustive()
    }
}

fn bucket(endpoint: &str, name: &str, region: &str) -> Result<Bucket, String> {
    let url: reqwest::Url = endpoint
        .parse()
        .map_err(|e| format!("invalid S3 endpoint {endpoint:?}: {e}"))?;
    Bucket::new(url, UrlStyle::Path, name.to_string(), region.to_string())
        .map_err(|e| format!("invalid S3 endpoint {endpoint:?}: {e:?}"))
}

impl S3Store {
    /// `Ok(None)` when the S3 settings are incomplete; `Err` when they are
    /// present but unusable (an endpoint that is not an http(s) URL).
    pub fn from_config(cfg: &S3Config) -> Result<Option<Self>, String> {
        if !cfg.is_configured() {
            return Ok(None);
        }
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Some(Self {
            internal: bucket(&cfg.endpoint, &cfg.bucket, &cfg.region)?,
            public: bucket(&cfg.public_endpoint, &cfg.bucket, &cfg.region)?,
            credentials: Credentials::new(cfg.access_key_id.clone(), cfg.secret_access_key.clone()),
            http,
        }))
    }

    async fn send(&self, method: reqwest::Method, url: reqwest::Url) -> Result<reqwest::Response, StoreError> {
        self.http
            .request(method, url.as_str())
            .send()
            .await
            .map_err(|e| StoreError::Request(e.without_url().to_string()))
    }
}

/// `attachment; filename="..."`, with anything but safe ASCII replaced.
pub fn attachment_disposition(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .collect();
    format!("attachment; filename=\"{safe}\"")
}

#[async_trait]
impl RecordingStore for S3Store {
    fn presign_get(&self, key: &str, ttl: Duration, attachment_name: Option<&str>) -> String {
        let mut action = self.public.get_object(Some(&self.credentials), key);
        if let Some(name) = attachment_name {
            action
                .query_mut()
                .insert("response-content-disposition", attachment_disposition(name));
        }
        action.sign(ttl).to_string()
    }

    async fn head(&self, key: &str) -> Result<Option<u64>, StoreError> {
        let url = self
            .internal
            .head_object(Some(&self.credentials), key)
            .sign(INTERNAL_SIGNATURE_TTL);
        let res = self.send(reqwest::Method::HEAD, url).await?;
        match res.status().as_u16() {
            200 => Ok(Some(
                res.headers()
                    .get(reqwest::header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0),
            )),
            404 => Ok(None),
            code => Err(StoreError::Status(code)),
        }
    }

    async fn delete(&self, key: &str) -> Result<(), StoreError> {
        let url = self
            .internal
            .delete_object(Some(&self.credentials), key)
            .sign(INTERNAL_SIGNATURE_TTL);
        let res = self.send(reqwest::Method::DELETE, url).await?;
        match res.status().as_u16() {
            200 | 204 | 404 => Ok(()),
            code => Err(StoreError::Status(code)),
        }
    }

    async fn check_bucket(&self) -> Result<(), StoreError> {
        let url = self
            .internal
            .head_bucket(Some(&self.credentials))
            .sign(INTERNAL_SIGNATURE_TTL);
        let res = self.send(reqwest::Method::HEAD, url).await?;
        match res.status().as_u16() {
            200 => Ok(()),
            code => Err(StoreError::Status(code)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> S3Config {
        S3Config {
            endpoint: "http://garage:3900".into(),
            egress_endpoint: "http://127.0.0.1:3900".into(),
            public_endpoint: "https://afifa.example".into(),
            region: "garage".into(),
            bucket: "afifa-recordings".into(),
            access_key_id: "GK0123456789abcdef01234567".into(),
            secret_access_key: "0".repeat(64),
        }
    }

    #[test]
    fn incomplete_settings_give_no_store() {
        let mut cfg = config();
        cfg.secret_access_key.clear();
        assert!(S3Store::from_config(&cfg).unwrap().is_none());
        let mut bad = config();
        bad.endpoint = "ftp://garage".into();
        assert!(S3Store::from_config(&bad).is_err());
    }

    #[test]
    fn play_link_is_signed_for_the_public_host() {
        let store = S3Store::from_config(&config()).unwrap().unwrap();
        let key = "recordings/2026/12/abc/def.mp4";
        let link = store.presign_get(key, Duration::from_secs(600), None);
        let url = reqwest::Url::parse(&link).unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some("afifa.example"));
        assert_eq!(url.path(), "/afifa-recordings/recordings/2026/12/abc/def.mp4");
        let q: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
        assert!(q.contains_key("X-Amz-Signature"), "{link}");
        assert_eq!(q.get("X-Amz-Expires").map(String::as_str), Some("600"));
        assert!(q["X-Amz-Credential"].starts_with("GK0123456789abcdef01234567/"));
        assert!(q["X-Amz-Credential"].contains("/garage/s3/aws4_request"));
        assert!(!q.contains_key("response-content-disposition"), "{link}");
        assert!(!link.contains(&"0".repeat(64)), "secret in the link");
        assert!(!link.contains("garage:3900"), "internal host in the link");
    }

    #[test]
    fn download_link_asks_for_an_attachment() {
        let store = S3Store::from_config(&config()).unwrap().unwrap();
        let link = store.presign_get("recordings/x.mp4", Duration::from_secs(60), Some("afifa 2026.mp4"));
        let url = reqwest::Url::parse(&link).unwrap();
        let q: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(
            q.get("response-content-disposition").map(String::as_str),
            Some("attachment; filename=\"afifa_2026.mp4\"")
        );
        assert!(q.contains_key("X-Amz-Signature"));
    }

    #[test]
    fn disposition_keeps_only_safe_characters() {
        assert_eq!(
            attachment_disposition("a\"b;c\\d.mp4"),
            "attachment; filename=\"a_b_c_d.mp4\""
        );
        assert_eq!(attachment_disposition("تسجيل.ogg"), "attachment; filename=\"_____.ogg\"");
    }
}
