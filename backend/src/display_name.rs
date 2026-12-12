// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

//! Display-name check used by register and the profile/admin name updates.
//!
//! Spam sign-ups put links or adverts in the name field, and the name is then
//! shown in emails and on pages. A name is accepted when, after trimming:
//! - it has 2 to 60 characters;
//! - it has no control characters, zero-width characters (U+200B-U+200F) or
//!   bidirectional controls (U+202A-U+202E, U+2066-U+2069);
//! - it contains no `http`, `www.`, `://`, `@`, `bit.ly`, `t.me`, and no
//!   `label.tld` for a short list of TLDs spammers use;
//! - it has at most two emoji.
//!
//! These rules reproduce the production backend (2026-11-01 image) exactly;
//! `deploy/afifa/tests/contract.sh` compares both.

/// Error code returned as `{"error": "invalid_name"}`.
pub const INVALID_NAME: &str = "invalid_name";

const MIN_CHARS: usize = 2;
const MAX_CHARS: usize = 60;
const MAX_EMOJI: usize = 2;

/// TLDs that make `word.tld` count as a link.
const BLOCKED_TLDS: [&str; 13] = [
    "link", "site", "com", "net", "org", "xyz", "top", "ru", "tr", "co", "io", "ly", "me",
];

/// Returns the trimmed name, or `Err("invalid_name")`.
pub fn validate_display_name(name: &str) -> Result<String, &'static str> {
    let trimmed = name.trim();
    let count = trimmed.chars().count();
    if !(MIN_CHARS..=MAX_CHARS).contains(&count) {
        return Err(INVALID_NAME);
    }
    if trimmed.chars().any(is_forbidden_char) {
        return Err(INVALID_NAME);
    }
    if contains_link(trimmed) || emoji_count(trimmed) > MAX_EMOJI {
        return Err(INVALID_NAME);
    }
    Ok(trimmed.to_string())
}

/// True when the text looks like it carries a link or an address: `http`,
/// `www.`, `://`, `@`, `bit.ly`, `t.me`, or `label.tld` with a blocked TLD.
/// Also used for the four name parts (AF-017).
pub fn contains_link(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("http")
        || lower.contains("www.")
        || text.contains("://")
        || lower.contains('@')
        || lower.contains("bit.ly")
        || lower.contains("t.me")
        || contains_blocked_domain(&lower)
}

/// Control, zero-width (U+200B-U+200F) and bidirectional control characters.
pub fn is_forbidden_char(c: char) -> bool {
    let c = c as u32;
    c < 0x20
        || (0x7F..=0x9F).contains(&c)
        || (0x200B..=0x200F).contains(&c)
        || (0x202A..=0x202E).contains(&c)
        || (0x2066..=0x2069).contains(&c)
}

/// True when the (lower-case) text has `label.tld` with a blocked TLD: at least
/// one ASCII letter, digit or `-` right before the dot, and the TLD followed by
/// the end of the text or a character that is not an ASCII letter, digit or `_`.
pub fn contains_blocked_domain(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    for (dot, _) in lower.match_indices('.') {
        let label_ok = dot > 0 && {
            let b = bytes[dot - 1];
            b.is_ascii_alphanumeric() || b == b'-'
        };
        if !label_ok {
            continue;
        }
        let rest = &lower[dot + 1..];
        for tld in BLOCKED_TLDS {
            if let Some(after) = rest.strip_prefix(tld) {
                match after.chars().next() {
                    None => return true,
                    Some(c) if !(c.is_ascii_alphanumeric() || c == '_') => return true,
                    _ => {}
                }
            }
        }
    }
    false
}

fn is_emoji(c: u32) -> bool {
    matches!(
        c,
        0xA9 | 0xAE
            | 0x203C
            | 0x2049
            | 0x2122
            | 0x2139
            | 0x231A..=0x231B
            | 0x2328
            | 0x23CF
            | 0x23E9..=0x23F3
            | 0x23F8..=0x23FA
            | 0x24C2
            | 0x25AA..=0x25AB
            | 0x25B6
            | 0x25C0
            | 0x25FB..=0x25FE
            | 0x2600..=0x27BF
            | 0x2B05..=0x2B07
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
            | 0x3030
            | 0x303D
            | 0x3297
            | 0x3299
            | 0x1F000..=0x1FAFF
    )
}

/// Skin-tone modifiers and variation selectors that belong to the emoji before them.
fn is_emoji_modifier(c: u32) -> bool {
    (0x1F3FB..=0x1F3FF).contains(&c) || c == 0xFE0E || c == 0xFE0F
}

/// Number of emoji; a skin tone or variation selector right after an emoji
/// does not count again.
pub fn emoji_count(s: &str) -> usize {
    let mut count = 0;
    let mut after_emoji = false;
    for c in s.chars().map(|c| c as u32) {
        if after_emoji && is_emoji_modifier(c) {
            continue;
        }
        after_emoji = is_emoji(c);
        if after_emoji {
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(name: &str) -> bool {
        validate_display_name(name).is_ok()
    }

    // Each case below was sent to the production image; the expected result is
    // what it answered (deploy/afifa/tests/contract.sh repeats the main ones).
    #[test]
    fn length_limits() {
        assert!(!ok("a"));
        assert!(ok("ab"));
        assert!(!ok("   "));
        assert!(ok(&"a".repeat(60)));
        assert!(!ok(&"a".repeat(61)));
        assert!(ok(&"ع".repeat(60)));
        assert!(!ok(&"ع".repeat(61)));
        assert_eq!(validate_display_name("  Spaced Name  ").unwrap(), "Spaced Name");
    }

    #[test]
    fn links_and_addresses() {
        for bad in [
            "visit http://x",
            "abc://",
            "go bit.ly now",
            "www.example",
            "best shop.com",
            "foo.net",
            "foo.io",
            "foo.me",
            "foo.ru",
            "foo.tr",
            "foo.co",
            "foo.ly",
            "foo.xyz",
            "foo.top",
            "foo.org",
            "my.site",
            "click.link",
            "FOO.COM",
            "join t.me/x",
            "me@x.com",
            "me @ home",
            "HTTPS secure",
        ] {
            assert!(!ok(bad), "{bad:?} should be refused");
        }
        for good in [
            "best shop . com",
            "foo.de",
            "foo.company",
            "A. Smith",
            "12345",
            "عبد الله",
            "Dr. .com",
        ] {
            assert!(ok(good), "{good:?} should be accepted");
        }
    }

    #[test]
    fn control_and_invisible_characters() {
        assert!(!ok("Ali\nSmith"));
        assert!(!ok("Ali\u{200B}Smith"));
        assert!(!ok("Ali\u{202E}Smith"));
        assert!(!ok("Ali\u{2067}Smith"));
        assert!(!ok("Ali\u{0085}Smith"));
    }

    #[test]
    fn emoji_limit() {
        assert!(ok("Ali 😀"));
        assert!(ok("Ali 😀😀"));
        assert!(!ok("Ali 😀😀😀"));
        assert_eq!(emoji_count("👍🏽👍🏽"), 2);
        assert_eq!(emoji_count("❤️❤️"), 2);
        assert_eq!(emoji_count("© ® ™"), 3);
        assert_eq!(emoji_count("abc"), 0);
        assert!(ok("Ali 👍🏽👍🏽"));
    }

    #[test]
    fn blocked_domain_boundaries() {
        assert!(contains_blocked_domain("x.com"));
        assert!(contains_blocked_domain("x.com/path"));
        assert!(contains_blocked_domain("x.co.uk"));
        assert!(!contains_blocked_domain("x.company"));
        assert!(!contains_blocked_domain(".com"));
        assert!(!contains_blocked_domain("x .com"));
        assert!(!contains_blocked_domain("x.com_"));
    }
}
