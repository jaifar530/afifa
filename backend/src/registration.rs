// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

//! Sign-up protection: per-address rate limit, client address, disposable
//! email domains and Cloudflare Turnstile.
//!
//! Behaviour matches the production backend (2026-11-01 image); see
//! `deploy/afifa/tests/contract.sh`.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::HeaderMap;

const WINDOW: Duration = Duration::from_secs(3600);

/// Key for per-client limits: an IPv4 address as is, an IPv6 address by its
/// /64 prefix (one subscriber usually holds a whole /64, so counting single
/// addresses would give them a fresh allowance per address). An IPv4-mapped
/// IPv6 address counts as the IPv4 address.
pub fn rate_limit_key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return IpAddr::V4(v4);
            }
            let s = v6.segments();
            IpAddr::V6(Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
    }
}

/// In-memory sliding window: at most `max` attempts per client per hour
/// (clients keyed by [`rate_limit_key`]). Every attempt counts, accepted or
/// not, so a script cannot probe forever. Expired entries are dropped by
/// [`RegistrationLimiter::prune_at`], which a timer task calls every minute
/// (`login_limiter::spawn_pruning`), not by the requests.
pub struct RegistrationLimiter {
    max: u32,
    hits: Mutex<HashMap<IpAddr, Vec<Instant>>>,
}

impl RegistrationLimiter {
    pub fn new(max_per_hour: u32) -> Self {
        Self {
            max: max_per_hour,
            hits: Mutex::new(HashMap::new()),
        }
    }

    /// Records the attempt and returns true when it is within the limit.
    pub fn allow(&self, ip: IpAddr) -> bool {
        self.allow_at(ip, Instant::now())
    }

    fn allow_at(&self, ip: IpAddr, now: Instant) -> bool {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        let entry = hits.entry(rate_limit_key(ip)).or_default();
        entry.retain(|t| now.saturating_duration_since(*t) < WINDOW);
        if entry.len() >= self.max as usize {
            return false;
        }
        entry.push(now);
        true
    }

    /// Drops attempts older than the window and clients left without any.
    pub fn prune_at(&self, now: Instant) {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        hits.retain(|_, v| {
            v.retain(|t| now.saturating_duration_since(*t) < WINDOW);
            !v.is_empty()
        });
    }

    /// Number of clients held (for tests).
    pub fn len(&self) -> usize {
        self.hits.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Client address: `X-Real-IP` (set by Caddy in production) when it holds a
/// valid address, otherwise the TCP peer.
pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>) -> IpAddr {
    headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<IpAddr>().ok())
        .or_else(|| peer.map(|p| p.ip()))
        .unwrap_or(IpAddr::from([0, 0, 0, 0]))
}

/// Disposable-mailbox domains refused at sign-up (and their subdomains).
///
/// Source: the 48 domains the production backend refuses (recovered from the
/// 2026-11-01 image so both builds behave the same). All of them are also in the
/// community list github.com/disposable-email-domains/disposable-email-domains,
/// which is where to look when extending this list.
pub const DISPOSABLE_DOMAINS: [&str; 48] = [
    "moravita.com",
    "necub.com",
    "mailinator.com",
    "mailinator.net",
    "mailinator.org",
    "guerrillamail.com",
    "guerrillamail.info",
    "guerrillamail.biz",
    "guerrillamail.de",
    "guerrillamail.net",
    "guerrillamail.org",
    "guerrillamailblock.com",
    "grr.la",
    "sharklasers.com",
    "10minutemail.com",
    "10minutemail.net",
    "yopmail.com",
    "yopmail.fr",
    "yopmail.net",
    "tempmail.com",
    "temp-mail.org",
    "temp-mail.io",
    "trashmail.com",
    "trashmail.de",
    "trashmail.net",
    "trash-mail.com",
    "dispostable.com",
    "mailnesia.com",
    "maildrop.cc",
    "getnada.com",
    "throwawaymail.com",
    "fakeinbox.com",
    "tempail.com",
    "mintemail.com",
    "emailondeck.com",
    "moakt.com",
    "dropmail.me",
    "tmpmail.org",
    "tmpmail.net",
    "mailcatch.com",
    "mailnull.com",
    "spamgourmet.com",
    "discard.email",
    "discardmail.com",
    "getairmail.com",
    "inboxkitten.com",
    "spam4.me",
    "mytemp.email",
];

/// True when the (lower-case) address is at a disposable domain or a subdomain of one.
pub fn is_disposable_email(email: &str) -> bool {
    let Some((_, domain)) = email.rsplit_once('@') else {
        return false;
    };
    let domain = domain.trim().trim_end_matches('.');
    if domain.is_empty() {
        return false;
    }
    DISPOSABLE_DOMAINS.iter().any(|d| {
        domain == *d
            || domain
                .strip_suffix(d)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

pub const TURNSTILE_VERIFY_URL: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnstileOutcome {
    Passed,
    /// Missing, expired or wrong token → `400 captcha_failed`.
    Failed,
    /// Cloudflare could not be asked → `503 captcha_unavailable`.
    Unavailable,
}

#[derive(serde::Deserialize)]
struct TurnstileSiteverify {
    success: bool,
}

/// `application/x-www-form-urlencoded` body for siteverify.
pub fn form_encode(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", urlencode(k), urlencode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Asks Cloudflare whether `token` is valid. A missing or blank token fails
/// without a request.
pub async fn verify_turnstile(
    http: &reqwest::Client,
    verify_url: &str,
    secret: &str,
    token: Option<&str>,
    ip: IpAddr,
) -> TurnstileOutcome {
    let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) else {
        return TurnstileOutcome::Failed;
    };
    let ip = ip.to_string();
    let body = form_encode(&[("secret", secret), ("response", token), ("remoteip", &ip)]);
    let resp = match http
        .post(verify_url)
        .header("content-type", "application/x-www-form-urlencoded")
        .timeout(Duration::from_secs(10))
        .body(body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "turnstile siteverify request failed");
            return TurnstileOutcome::Unavailable;
        }
    };
    if !resp.status().is_success() {
        tracing::error!(status = %resp.status(), "turnstile siteverify http error");
        return TurnstileOutcome::Unavailable;
    }
    match resp.json::<TurnstileSiteverify>().await {
        Ok(v) if v.success => TurnstileOutcome::Passed,
        Ok(_) => TurnstileOutcome::Failed,
        Err(e) => {
            tracing::error!(error = %e, "turnstile siteverify response was not json");
            TurnstileOutcome::Unavailable
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn limiter_counts_every_attempt_per_address() {
        let l = RegistrationLimiter::new(3);
        let t0 = Instant::now();
        assert!(l.allow_at(ip("192.0.2.1"), t0));
        assert!(l.allow_at(ip("192.0.2.1"), t0));
        assert!(l.allow_at(ip("192.0.2.1"), t0));
        assert!(!l.allow_at(ip("192.0.2.1"), t0));
        // other addresses are independent
        assert!(l.allow_at(ip("192.0.2.2"), t0));
        // after an hour the window is free again
        assert!(l.allow_at(ip("192.0.2.1"), t0 + WINDOW + Duration::from_secs(1)));
    }

    #[test]
    fn limiter_keys_ipv6_by_64_and_mapped_ipv4_as_ipv4() {
        let l = RegistrationLimiter::new(2);
        let t0 = Instant::now();
        assert!(l.allow_at(ip("2001:db8:aa:bb::1"), t0));
        assert!(l.allow_at(ip("2001:db8:aa:bb:1:2:3:4"), t0));
        assert!(!l.allow_at(ip("2001:db8:aa:bb:ffff::9"), t0), "same /64");
        assert!(l.allow_at(ip("2001:db8:aa:bc::1"), t0), "another /64");
        assert!(l.allow_at(ip("192.0.2.50"), t0));
        assert!(l.allow_at(ip("::ffff:192.0.2.50"), t0));
        assert!(!l.allow_at(ip("192.0.2.50"), t0), "mapped address shares the IPv4 count");
        assert_eq!(rate_limit_key(ip("2001:db8:1:2:3:4:5:6")), ip("2001:db8:1:2::"));
        assert_eq!(rate_limit_key(ip("203.0.113.9")), ip("203.0.113.9"));
    }

    #[test]
    fn limiter_prunes_only_on_the_timer() {
        let l = RegistrationLimiter::new(5);
        let t0 = Instant::now();
        assert!(l.allow_at(ip("192.0.2.1"), t0));
        assert!(l.allow_at(ip("192.0.2.2"), t0 + Duration::from_secs(1800)));
        // A later request does not scan other clients.
        assert!(l.allow_at(ip("192.0.2.3"), t0 + WINDOW + Duration::from_secs(5)));
        assert_eq!(l.len(), 3);
        l.prune_at(t0 + WINDOW + Duration::from_secs(5));
        assert_eq!(l.len(), 2);
        l.prune_at(t0 + WINDOW * 3);
        assert!(l.is_empty());
    }

    #[test]
    fn limiter_zero_blocks_everyone() {
        let l = RegistrationLimiter::new(0);
        assert!(!l.allow(ip("192.0.2.9")));
    }

    #[test]
    fn client_ip_prefers_valid_x_real_ip() {
        let peer: SocketAddr = "10.0.0.7:5555".parse().unwrap();
        let mut h = HeaderMap::new();
        assert_eq!(client_ip(&h, Some(peer)), ip("10.0.0.7"));
        h.insert("x-real-ip", " 203.0.113.5 ".parse().unwrap());
        assert_eq!(client_ip(&h, Some(peer)), ip("203.0.113.5"));
        h.insert("x-real-ip", "garbage".parse().unwrap());
        assert_eq!(client_ip(&h, Some(peer)), ip("10.0.0.7"));
        h.insert("x-real-ip", "2001:db8::1".parse().unwrap());
        assert_eq!(client_ip(&h, None), ip("2001:db8::1"));
        assert_eq!(client_ip(&HeaderMap::new(), None), ip("0.0.0.0"));
    }

    #[test]
    fn disposable_domains_and_subdomains() {
        assert!(is_disposable_email("x@mailinator.com"));
        assert!(is_disposable_email("x@sub.mailinator.com"));
        assert!(is_disposable_email("x@yopmail.com."));
        assert!(is_disposable_email("a@b@grr.la"));
        assert!(!is_disposable_email("x@notmailinator.com"));
        assert!(!is_disposable_email("x@gmail.com"));
        assert!(!is_disposable_email("no-at-sign"));
        assert!(!is_disposable_email("x@"));
        assert_eq!(DISPOSABLE_DOMAINS.len(), 48);
    }

    #[test]
    fn form_encoding() {
        assert_eq!(
            form_encode(&[("secret", "a b&c"), ("response", "x=y")]),
            "secret=a%20b%26c&response=x%3Dy"
        );
    }

    #[tokio::test]
    async fn turnstile_without_token_fails_without_network() {
        let http = reqwest::Client::new();
        let out = verify_turnstile(&http, "http://127.0.0.1:9/never", "s", None, ip("192.0.2.1")).await;
        assert_eq!(out, TurnstileOutcome::Failed);
        let out = verify_turnstile(&http, "http://127.0.0.1:9/never", "s", Some("  "), ip("192.0.2.1")).await;
        assert_eq!(out, TurnstileOutcome::Failed);
    }

    #[tokio::test]
    async fn turnstile_unreachable_is_unavailable() {
        let http = reqwest::Client::new();
        // port 9 (discard) on localhost: connection refused
        let out = verify_turnstile(&http, "http://127.0.0.1:9/siteverify", "s", Some("tok"), ip("192.0.2.1")).await;
        assert_eq!(out, TurnstileOutcome::Unavailable);
    }
}
