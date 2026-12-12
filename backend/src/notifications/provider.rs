// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::config::AppConfig;

#[derive(Debug, thiserror::Error)]
pub enum EmailError {
    #[error("email send failed: {0}")]
    SendFailed(String),
}

#[derive(Debug, Clone)]
pub struct EmailAttachment {
    pub filename: String,
    pub content: Vec<u8>,
    pub content_type: String,
}

#[derive(Debug, Clone)]
pub struct OutboundEmail {
    pub to: String,
    pub subject: String,
    pub html: String,
    pub text: String,
    pub attachments: Vec<EmailAttachment>,
}

#[async_trait::async_trait]
pub trait EmailProvider: Send + Sync {
    async fn send(&self, email: &OutboundEmail) -> Result<(), EmailError>;
}

/// Spaces out calls so that at most `per_second` start in any one second.
/// Resend allows 2 requests per second per team by default; going faster
/// earns 429 answers that cost retries.
pub struct SendThrottle {
    interval: Duration,
    next: tokio::sync::Mutex<Instant>,
}

impl SendThrottle {
    pub fn new(per_second: u32) -> Self {
        Self {
            interval: Duration::from_secs(1) / per_second.max(1),
            next: tokio::sync::Mutex::new(Instant::now()),
        }
    }

    /// Books the next free slot and returns how long to wait for it.
    fn reserve(next: &mut Instant, now: Instant, interval: Duration) -> Duration {
        let slot = (*next).max(now);
        *next = slot + interval;
        slot - now
    }

    pub async fn wait(&self) {
        let delay = {
            let mut next = self.next.lock().await;
            Self::reserve(&mut next, Instant::now(), self.interval)
        };
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
    }
}

pub struct ResendProvider {
    client: resend_rs::Resend,
    from: String,
    throttle: SendThrottle,
}

impl ResendProvider {
    /// `base_url` overrides the Resend API address (a relay or a mock);
    /// `per_second` caps how many emails start per second.
    pub fn with_options(
        api_key: &str,
        from_name: &str,
        from_email: &str,
        base_url: Option<reqwest::Url>,
        per_second: u32,
    ) -> Self {
        let mut builder = resend_rs::ConfigBuilder::new(api_key);
        if let Some(url) = base_url {
            builder = builder.base_url(url);
        }
        Self {
            client: resend_rs::Resend::with_config(builder.build()),
            from: format!("{from_name} <{from_email}>"),
            throttle: SendThrottle::new(per_second),
        }
    }
}

/// Checks RESEND_BASE_URL and RESEND_RATE_LIMIT at start-up. The Resend
/// library reads both variables itself and panics on a bad value; this turns
/// that into a clear start-up error.
pub fn resend_options(
    base_url: Option<&str>,
    raw_rate_limit: Option<&str>,
) -> anyhow::Result<Option<reqwest::Url>> {
    if let Some(raw) = raw_rate_limit {
        if raw.parse::<std::num::NonZeroU32>().is_err() {
            anyhow::bail!("RESEND_RATE_LIMIT must be a whole number of at least 1, got \"{raw}\"");
        }
    }
    match base_url {
        None => Ok(None),
        Some(raw) => {
            let url = reqwest::Url::parse(raw)
                .map_err(|e| anyhow::anyhow!("RESEND_BASE_URL is not a valid URL: {e}"))?;
            if !matches!(url.scheme(), "http" | "https") {
                anyhow::bail!("RESEND_BASE_URL must start with http:// or https://");
            }
            Ok(Some(url))
        }
    }
}

#[async_trait::async_trait]
impl EmailProvider for ResendProvider {
    async fn send(&self, email: &OutboundEmail) -> Result<(), EmailError> {
        use resend_rs::types::{CreateAttachment, CreateEmailBaseOptions};

        self.throttle.wait().await;

        let mut opts = CreateEmailBaseOptions::new(&self.from, [&email.to], &email.subject)
            .with_html(&email.html)
            .with_text(&email.text);

        for att in &email.attachments {
            let attachment = CreateAttachment::from_content(att.content.clone())
                .with_filename(&att.filename)
                .with_content_type(&att.content_type);
            opts = opts.with_attachment(attachment);
        }

        self.client
            .emails
            .send(opts)
            .await
            .map(|_| ())
            .map_err(|e| EmailError::SendFailed(e.to_string()))
    }
}

pub fn build_provider(config: &AppConfig) -> anyhow::Result<Arc<dyn EmailProvider>> {
    match config.email_provider.as_str() {
        "resend" => {
            if config.resend_api_key.is_empty() {
                anyhow::bail!("RESEND_API_KEY is required when EMAIL_PROVIDER=resend");
            }
            let raw_rate_limit = std::env::var("RESEND_RATE_LIMIT").ok();
            let base_url =
                resend_options(config.resend_base_url.as_deref(), raw_rate_limit.as_deref())?;
            Ok(Arc::new(ResendProvider::with_options(
                &config.resend_api_key,
                &config.email_from_name,
                &config.email_from_email,
                base_url,
                config.resend_rate_limit,
            )))
        }
        other => anyhow::bail!(
            "unsupported EMAIL_PROVIDER \"{other}\" — supported providers: resend"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_spaces_sends_at_the_configured_rate() {
        let interval = Duration::from_millis(500);
        let start = Instant::now();
        let mut next = start;
        assert_eq!(SendThrottle::reserve(&mut next, start, interval), Duration::ZERO);
        assert_eq!(SendThrottle::reserve(&mut next, start, interval), interval);
        assert_eq!(SendThrottle::reserve(&mut next, start, interval), interval * 2);
        // After a quiet spell the next send goes out at once.
        let later = start + Duration::from_secs(10);
        assert_eq!(SendThrottle::reserve(&mut next, later, interval), Duration::ZERO);
        assert_eq!(SendThrottle::reserve(&mut next, later, interval), interval);
    }

    #[test]
    fn throttle_interval_follows_rate() {
        assert_eq!(SendThrottle::new(2).interval, Duration::from_millis(500));
        assert_eq!(SendThrottle::new(0).interval, Duration::from_secs(1));
    }

    #[tokio::test]
    async fn throttle_waits_between_sends() {
        let throttle = SendThrottle::new(10);
        let start = Instant::now();
        for _ in 0..3 {
            throttle.wait().await;
        }
        assert!(start.elapsed() >= Duration::from_millis(190));
    }

    #[test]
    fn resend_options_validate_start_up_values() {
        assert!(resend_options(None, None).unwrap().is_none());
        let url = resend_options(Some("http://mail-relay:8025"), Some("2")).unwrap();
        assert_eq!(url.unwrap().as_str(), "http://mail-relay:8025/");
        assert!(resend_options(Some("not a url"), None).is_err());
        assert!(resend_options(Some("ftp://x.example"), None).is_err());
        assert!(resend_options(None, Some("0")).is_err());
        assert!(resend_options(None, Some("two")).is_err());
        assert!(resend_options(None, Some(" 2")).is_err());
    }
}
