// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 fix pass 1 (finding 5): names typed by staff that reach students'
//! e-mails and pages — series names, حلقة titles, place names, course names,
//! «لم تُعقد» reasons — may not carry control characters (line breaks
//! included) or the bidi controls that reorder text (U+200E/F, U+202A-202E,
//! U+2066-2069). A refused text answers `400 invalid_text`.
//!
//! E-mail templates escape every variable anyway; this keeps subjects,
//! plain-text parts and pages from being spoofed by invisible characters.

/// The error code of a refused text.
pub const ERR_INVALID_TEXT: &str = "invalid_text";

/// A character no typed name may contain.
pub fn forbidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// `Err(ERR_INVALID_TEXT)` when `text` has a forbidden character.
pub fn check(text: &str) -> Result<(), &'static str> {
    if text.chars().any(forbidden) {
        Err(ERR_INVALID_TEXT)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_names_pass_and_controls_do_not() {
        for ok in ["حلقة مريم «الصباحية»", "Salle 1 — bâtiment A", "قاعة ١٢", "سورة (البقرة) - الجزء ٣", "ـ"] {
            assert_eq!(check(ok), Ok(()), "{ok}");
        }
        for bad in [
            "a\nb", "a\rb", "a\tb", "a\u{0007}", "a\u{007F}", "a\u{0085}", "\u{200E}a", "a\u{200F}", "\u{202A}a",
            "a\u{202B}", "\u{202C}", "\u{202D}x", "x\u{202E}y", "\u{2066}a", "\u{2067}", "\u{2068}", "a\u{2069}",
        ] {
            assert_eq!(check(bad), Err(ERR_INVALID_TEXT), "{bad:?}");
        }
        // The Arabic letter mark and zero-width joiners stay allowed.
        assert_eq!(check("a\u{061C}b\u{200D}c"), Ok(()));
    }
}
