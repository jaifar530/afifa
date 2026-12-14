// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-030 (plan 5.3): the Google Meet link pasted by the أميرة.
//!
//! Strict on what is stored: `https://meet.google.com/<code>` and nothing
//! else, where `<code>` is Google's meeting code pattern `[a-z]+-[a-z]+-[a-z]+`
//! (at most 128 characters, not case sensitive; Meet API reference). The
//! scheme must be `https`, the host exactly `meet.google.com`, with no port
//! and no user. Named links of paid accounts (`/lookup/...`), `/new` and
//! `/landing` are refused.
//!
//! Forgiving on input: surrounding spaces and punctuation, capitals, a
//! missing `https://`, a query or fragment (dropped), and a whole pasted
//! "joining info" text (the first word naming `meet.google.com` is taken).

/// The canonical prefix of a stored link.
pub const MEET_PREFIX: &str = "https://meet.google.com/";
/// Google's limit on a meeting code.
pub const MAX_CODE_LEN: usize = 128;
/// Longest input read (a joining-info text is a few hundred characters).
pub const MAX_INPUT_LEN: usize = 4000;

/// Why a pasted link was refused (the API answers `400 invalid_meet_link`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidMeetLink;

/// Is `code` a Meet meeting code (`[a-z]+-[a-z]+-[a-z]+`, ≤ 128)?
pub fn valid_meeting_code(code: &str) -> bool {
    if code.is_empty() || code.len() > MAX_CODE_LEN {
        return false;
    }
    let parts: Vec<&str> = code.split('-').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase()))
}

/// The canonical link (`https://meet.google.com/abc-defg-hij`) of a pasted
/// link or joining-info text, or [`InvalidMeetLink`].
pub fn normalize(input: &str) -> Result<String, InvalidMeetLink> {
    let input = input.trim();
    if input.is_empty() || input.len() > MAX_INPUT_LEN {
        return Err(InvalidMeetLink);
    }
    // A pasted text: the first word that is a Meet link (a bare mention of
    // the host earlier in the text does not spoil it).
    input
        .split(char::is_whitespace)
        .filter(|w| w.to_ascii_lowercase().contains("meet.google.com"))
        .find_map(|w| normalize_word(w).ok())
        .ok_or(InvalidMeetLink)
}

/// [`normalize`] for one word.
fn normalize_word(word: &str) -> Result<String, InvalidMeetLink> {
    // Brackets, quotes and the punctuation of a sentence around the link.
    let word = word.trim_matches(|c: char| {
        matches!(
            c,
            '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | ',' | ';' | '.' | '!'
        )
    });
    let lower = word.to_ascii_lowercase();

    let rest = match lower.split_once("://") {
        Some(("https", rest)) => rest,
        // `http`, any other scheme, or a scheme with odd characters.
        Some(_) => return Err(InvalidMeetLink),
        None => lower.as_str(),
    };
    // Authority: up to the first `/`, `?` or `#`. It must be the host alone
    // (no `user@`, no `:port`).
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, after) = rest.split_at(end);
    if authority != "meet.google.com" {
        return Err(InvalidMeetLink);
    }
    // Path: up to `?` or `#` (both dropped).
    let path_end = after.find(['?', '#']).unwrap_or(after.len());
    let path = &after[..path_end];
    let code = path.strip_prefix('/').ok_or(InvalidMeetLink)?;
    // One trailing slash is tolerated (`…/abc-defg-hij/`).
    let code = code.strip_suffix('/').unwrap_or(code);
    if !valid_meeting_code(code) {
        return Err(InvalidMeetLink);
    }
    Ok(format!("{MEET_PREFIX}{code}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANON: &str = "https://meet.google.com/abc-defg-hij";

    #[test]
    fn accepts_the_forms_a_teacher_pastes() {
        for input in [
            "https://meet.google.com/abc-defg-hij",
            "  https://meet.google.com/abc-defg-hij  ",
            "HTTPS://MEET.GOOGLE.COM/ABC-DEFG-HIJ",
            "https://meet.google.com/Abc-Defg-Hij",
            "meet.google.com/abc-defg-hij",
            "Meet.Google.com/abc-defg-hij",
            "https://meet.google.com/abc-defg-hij?authuser=0",
            "https://meet.google.com/abc-defg-hij?pli=1#x",
            "https://meet.google.com/abc-defg-hij#fragment",
            "https://meet.google.com/abc-defg-hij/",
            "<https://meet.google.com/abc-defg-hij>",
            "(https://meet.google.com/abc-defg-hij).",
        ] {
            assert_eq!(normalize(input).as_deref(), Ok(CANON), "{input}");
        }
    }

    #[test]
    fn takes_the_link_out_of_a_pasted_joining_info_text() {
        let text = "Weekly Tajweed\nFriday, 4 – 5pm\nTime zone: Asia/Muscat\nGoogle Meet joining info\n\
                    Video call link: https://meet.google.com/abc-defg-hij\nOr dial: (US) +1 234-567-8901 PIN: 123456#\n\
                    More phone numbers: https://tel.meet/abc-defg-hij?pin=123";
        assert_eq!(normalize(text).as_deref(), Ok(CANON));
        let arabic = "رابط مكالمة الفيديو: meet.google.com/abc-defg-hij.";
        assert_eq!(normalize(arabic).as_deref(), Ok(CANON));
        // A bare mention of the host before the link.
        let mention = "Open meet.google.com then use https://meet.google.com/abc-defg-hij";
        assert_eq!(normalize(mention).as_deref(), Ok(CANON));
    }

    #[test]
    fn longer_and_shorter_codes_follow_the_pattern() {
        assert_eq!(
            normalize("meet.google.com/a-b-c").as_deref(),
            Ok("https://meet.google.com/a-b-c")
        );
        let long = format!("{}-{}-{}", "a".repeat(40), "b".repeat(40), "c".repeat(46));
        assert_eq!(long.len(), 128);
        assert!(normalize(&format!("meet.google.com/{long}")).is_ok());
        let too_long = format!("{long}c");
        assert!(normalize(&format!("meet.google.com/{too_long}")).is_err());
    }

    #[test]
    fn refuses_everything_else() {
        for input in [
            "",
            "   ",
            "http://meet.google.com/abc-defg-hij",
            "ftp://meet.google.com/abc-defg-hij",
            "javascript://meet.google.com/abc-defg-hij",
            "https://meet.google.com.evil.example/abc-defg-hij",
            "https://evil.example/meet.google.com/abc-defg-hij",
            "https://evilmeet.google.com/abc-defg-hij",
            "https://zoom.us/j/123456",
            "https://meet.google.com/new",
            "https://meet.google.com/landing",
            "https://meet.google.com/lookup/abcdefghij",
            "https://meet.google.com/lookup/abc-defg-hij",
            "https://meet.google.com/",
            "https://meet.google.com",
            "https://meet.google.com:443/abc-defg-hij",
            "https://meet.google.com:8443/abc-defg-hij",
            "https://user@meet.google.com/abc-defg-hij",
            "https://user:pw@meet.google.com/abc-defg-hij",
            "https://meet.google.com@evil.example/abc-defg-hij",
            "https://meet.google.com/abc-defg",
            "https://meet.google.com/abc-defg-hij-klm",
            "https://meet.google.com/abc--hij",
            "https://meet.google.com/abc-d3fg-hij",
            "https://meet.google.com/abc_defg_hij",
            "https://meet.google.com/abcdefghij",
            "https://meet.google.com/abc-defg-hij/extra",
            "https://meet.google.com//abc-defg-hij",
            "https://meet.google.com/%61bc-defg-hij",
            "https://meet.google.com\\@evil.example/abc-defg-hij",
            "no link here at all",
        ] {
            assert_eq!(normalize(input), Err(InvalidMeetLink), "{input:?}");
        }
        assert!(normalize(&format!(
            "meet.google.com/abc-defg-hij {}",
            "x".repeat(MAX_INPUT_LEN)
        ))
        .is_err());
    }
}
