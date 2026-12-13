// SPDX-License-Identifier: AGPL-3.0-or-later

//! The three optional certificate settings (AF-018 plan, section 11 "Deploy"). Each has a
//! default, so no `.env` change is needed.
//!
//! | Variable | Default | Meaning |
//! |---|---|---|
//! | `CERTIFICATES_BLOCK_IJAZAH_WORDS` | `true` | refuse ijazah wording (plan section 1) |
//! | `CERTIFICATE_RENDER_CONCURRENCY` | `2` | renders at once, 1 to 16 |
//! | `CERTIFICATE_ASSETS_MAX_TOTAL_MB` | `200` | total size of uploaded images, 1 to 100000 |

use super::doc::ValidateOptions;
use super::render::{parse_concurrency, DEFAULT_RENDER_CONCURRENCY};

/// Default total size of all certificate images.
pub const DEFAULT_ASSETS_MAX_TOTAL_MB: u64 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CertificateSettings {
    pub block_ijazah_words: bool,
    pub render_concurrency: usize,
    pub assets_max_total_mb: u64,
}

impl Default for CertificateSettings {
    fn default() -> Self {
        Self {
            block_ijazah_words: true,
            render_concurrency: DEFAULT_RENDER_CONCURRENCY,
            assets_max_total_mb: DEFAULT_ASSETS_MAX_TOTAL_MB,
        }
    }
}

impl CertificateSettings {
    /// Reads the three variables; an unset or unreadable value gives the default.
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).ok();
        Self::parse(
            var("CERTIFICATES_BLOCK_IJAZAH_WORDS").as_deref(),
            var("CERTIFICATE_RENDER_CONCURRENCY").as_deref(),
            var("CERTIFICATE_ASSETS_MAX_TOTAL_MB").as_deref(),
        )
    }

    /// The rules of [`Self::from_env`], without the environment.
    pub fn parse(block: Option<&str>, concurrency: Option<&str>, total_mb: Option<&str>) -> Self {
        Self {
            block_ijazah_words: block.map(crate::config::parse_flag).unwrap_or(true),
            render_concurrency: parse_concurrency(concurrency),
            assets_max_total_mb: total_mb
                .and_then(|s| s.trim().parse::<u64>().ok())
                .filter(|n| (1..=100_000).contains(n))
                .unwrap_or(DEFAULT_ASSETS_MAX_TOTAL_MB),
        }
    }

    pub fn validate_options(&self) -> ValidateOptions {
        ValidateOptions {
            block_ijazah_words: self.block_ijazah_words,
        }
    }

    pub fn assets_max_total_bytes(&self) -> i64 {
        (self.assets_max_total_mb as i64) * 1024 * 1024
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_parsing() {
        let d = CertificateSettings::parse(None, None, None);
        assert_eq!(d, CertificateSettings::default());
        assert!(d.block_ijazah_words);
        assert_eq!(d.render_concurrency, 2);
        assert_eq!(d.assets_max_total_mb, 200);
        assert_eq!(d.assets_max_total_bytes(), 200 * 1024 * 1024);

        let off = CertificateSettings::parse(Some("false"), Some("4"), Some("50"));
        assert!(!off.block_ijazah_words);
        assert!(!off.validate_options().block_ijazah_words);
        assert_eq!(off.render_concurrency, 4);
        assert_eq!(off.assets_max_total_mb, 50);

        // The flag follows the project rule: true/yes/1 mean on, anything else off.
        assert!(CertificateSettings::parse(Some(" YES "), None, None).block_ijazah_words);
        assert!(!CertificateSettings::parse(Some("no"), None, None).block_ijazah_words);
        // Out of range or unreadable numbers fall back to the defaults.
        let bad = CertificateSettings::parse(None, Some("0"), Some("0"));
        assert_eq!(bad.render_concurrency, 2);
        assert_eq!(bad.assets_max_total_mb, 200);
        let bad = CertificateSettings::parse(None, Some("17"), Some("lots"));
        assert_eq!(bad.render_concurrency, 2);
        assert_eq!(bad.assets_max_total_mb, 200);
    }
}
