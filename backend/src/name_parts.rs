// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-017: the four parts of a person's name (first, second, third, tribe).
//!
//! `users.name` stays and holds the **short** name (first + " " + tribe) once
//! the parts are saved; the **full** name joins all four. Both fall back to the
//! stored `name` when a part is missing.
//!
//! A part is accepted when, after trimming and collapsing inner spaces (and
//! dropping the decorative tatweel `ـ`):
//! - it has 2 to 20 characters;
//! - it starts with a letter and has only letters (any script), combining
//!   marks (harakat), inner spaces, `'`, `’` and `-`;
//! - it passes the link checks of [`crate::display_name`].
//!
//! The website form (`frontend/src/lib/personName.ts`) mirrors these rules.

use serde::Deserialize;

use crate::display_name::{contains_link, is_forbidden_char};

pub const NAME_PART_REQUIRED: &str = "name_part_required";
pub const NAME_PART_TOO_SHORT: &str = "name_part_too_short";
pub const NAME_PART_TOO_LONG: &str = "name_part_too_long";
pub const NAME_PART_INVALID: &str = "name_part_invalid";

pub const MIN_PART_CHARS: usize = 2;
pub const MAX_PART_CHARS: usize = 20;

/// Field names, in order, as used in requests, responses and error bodies.
pub const FIELDS: [&str; 4] = ["first_name", "second_name", "third_name", "tribe_name"];

const TATWEEL: char = '\u{0640}';

/// The four parts as sent by a client (each may be missing).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NamePartsInput {
    #[serde(default)]
    pub first_name: Option<String>,
    #[serde(default)]
    pub second_name: Option<String>,
    #[serde(default)]
    pub third_name: Option<String>,
    #[serde(default)]
    pub tribe_name: Option<String>,
}

/// Four checked parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameParts {
    pub first: String,
    pub second: String,
    pub third: String,
    pub tribe: String,
}

impl NameParts {
    /// First name and tribe: what `users.name` holds.
    pub fn short_name(&self) -> String {
        format!("{} {}", self.first, self.tribe)
    }

    /// All four parts, separated by single spaces.
    pub fn full_name(&self) -> String {
        format!("{} {} {} {}", self.first, self.second, self.third, self.tribe)
    }
}

/// A refused part: `{"error": code, "field": field}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamePartError {
    pub code: &'static str,
    pub field: &'static str,
}

/// Trims, collapses runs of white space into one space and drops tatweel.
pub fn normalize_part(raw: &str) -> String {
    raw.split_whitespace()
        .map(|w| w.chars().filter(|&c| c != TATWEEL).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Combining marks accepted inside a part: Arabic harakat and Latin accents.
fn is_name_mark(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}'
        | '\u{0610}'..='\u{061A}'
        | '\u{064B}'..='\u{065F}'
        | '\u{0670}'
        | '\u{06D6}'..='\u{06DC}'
        | '\u{06DF}'..='\u{06E4}'
        | '\u{06E7}'..='\u{06E8}'
        | '\u{06EA}'..='\u{06ED}')
}

fn is_name_letter(c: char) -> bool {
    c.is_alphabetic() && c != TATWEEL && !is_name_mark(c)
}

fn is_allowed_char(c: char) -> bool {
    is_name_letter(c) || is_name_mark(c) || c == ' ' || c == '\'' || c == '\u{2019}' || c == '-'
}

/// Checks one part; returns the normalized text.
pub fn validate_part(field: &'static str, raw: Option<&str>) -> Result<String, NamePartError> {
    let err = |code| NamePartError { code, field };
    let part = normalize_part(raw.unwrap_or(""));
    if part.is_empty() {
        return Err(err(NAME_PART_REQUIRED));
    }
    let starts_with_letter = part.chars().next().is_some_and(is_name_letter);
    if !starts_with_letter
        || part.chars().any(|c| is_forbidden_char(c) || !is_allowed_char(c))
        || contains_link(&part)
    {
        return Err(err(NAME_PART_INVALID));
    }
    let count = part.chars().count();
    if count < MIN_PART_CHARS {
        return Err(err(NAME_PART_TOO_SHORT));
    }
    if count > MAX_PART_CHARS {
        return Err(err(NAME_PART_TOO_LONG));
    }
    Ok(part)
}

/// Checks the four parts in order; the first refused part is reported.
pub fn validate_parts(input: &NamePartsInput) -> Result<NameParts, NamePartError> {
    Ok(NameParts {
        first: validate_part(FIELDS[0], input.first_name.as_deref())?,
        second: validate_part(FIELDS[1], input.second_name.as_deref())?,
        third: validate_part(FIELDS[2], input.third_name.as_deref())?,
        tribe: validate_part(FIELDS[3], input.tribe_name.as_deref())?,
    })
}

/// The four stored parts when all are present and not blank.
fn complete<'a>(parts: [Option<&'a str>; 4]) -> Option<[&'a str; 4]> {
    let [a, b, c, d] = parts;
    let ok = |p: Option<&'a str>| p.map(str::trim).filter(|s| !s.is_empty());
    Some([ok(a)?, ok(b)?, ok(c)?, ok(d)?])
}

/// True when the stored parts are all present.
pub fn has_all_parts(parts: [Option<&str>; 4]) -> bool {
    complete(parts).is_some()
}

/// First + tribe, or `fallback` (the stored `name`) when a part is missing.
pub fn short_name_or(parts: [Option<&str>; 4], fallback: &str) -> String {
    match complete(parts) {
        Some([first, _, _, tribe]) => format!("{first} {tribe}"),
        None => fallback.to_string(),
    }
}

/// All four parts, or `fallback` (the stored `name`) when a part is missing.
pub fn full_name_or(parts: [Option<&str>; 4], fallback: &str) -> String {
    match complete(parts) {
        Some(p) => p.join(" "),
        None => fallback.to_string(),
    }
}

/// `name_parts_pending`: everyone but admins must give the four parts
/// ([`crate::authz::profile_rules_apply`]). A role this build does not know
/// (`None`) is asked for them too.
pub fn name_parts_pending(role: Option<crate::authz::Role>, parts: [Option<&str>; 4]) -> bool {
    role.is_none_or(crate::authz::profile_rules_apply) && !has_all_parts(parts)
}

/// SQL: true when the row (columns optionally prefixed, e.g. `u.`) has all four parts.
pub fn sql_has_parts(prefix: &str) -> String {
    format!(
        "({p}first_name IS NOT NULL AND {p}second_name IS NOT NULL AND {p}third_name IS NOT NULL AND {p}tribe_name IS NOT NULL)",
        p = prefix
    )
}

/// SQL: the full name, or `name` while a part is missing (no alias).
pub fn sql_full_name(prefix: &str) -> String {
    format!(
        "CASE WHEN {has} THEN {p}first_name || ' ' || {p}second_name || ' ' || {p}third_name || ' ' || {p}tribe_name ELSE {p}name END",
        has = sql_has_parts(prefix),
        p = prefix
    )
}

/// SQL for a `name = ...` assignment: the short name when the row has all
/// four parts, otherwise `fallback` (the requested raw name, e.g. `$1`).
/// Old clients that still send a name cannot overwrite the derived one.
pub fn sql_derived_name(fallback: &str) -> String {
    format!(
        "CASE WHEN {has} THEN first_name || ' ' || tribe_name ELSE {fallback} END",
        has = sql_has_parts("")
    )
}

fn is_arabic_or_latin_letter(c: char) -> bool {
    let u = c as u32;
    let arabic = (0x0600..=0x06FF).contains(&u)
        || (0x0750..=0x077F).contains(&u)
        || (0x08A0..=0x08FF).contains(&u)
        || (0xFB50..=0xFDFF).contains(&u)
        || (0xFE70..=0xFEFF).contains(&u);
    let latin = c.is_ascii_alphabetic()
        || (0x00C0..=0x024F).contains(&u)
        || (0x1E00..=0x1EFF).contains(&u);
    (arabic || latin) && (is_name_letter(c) || is_name_mark(c))
}

/// Pre-fill split of a single name (for example the Google profile name):
/// first word → first, last word → tribe, middle words → second and third
/// (one middle word: second; three or more: the first middle word → second,
/// the rest → third). Only words made of Arabic or Latin letters are used.
/// Nothing is saved from this; the user confirms the form.
pub fn split_single_name(name: &str) -> [Option<String>; 4] {
    let words: Vec<String> = name
        .split_whitespace()
        .map(|w| w.chars().filter(|&c| c != TATWEEL).collect::<String>())
        .filter(|w| !w.is_empty() && w.chars().all(is_arabic_or_latin_letter))
        .collect();
    match words.as_slice() {
        [] => [None, None, None, None],
        [only] => [Some(only.clone()), None, None, None],
        [first, last] => [Some(first.clone()), None, None, Some(last.clone())],
        [first, mid, last] => [Some(first.clone()), Some(mid.clone()), None, Some(last.clone())],
        [first, second, rest @ .., last] => [
            Some(first.clone()),
            Some(second.clone()),
            Some(rest.join(" ")),
            Some(last.clone()),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(raw: &str) -> Result<String, &'static str> {
        validate_part("first_name", Some(raw)).map_err(|e| e.code)
    }

    #[test]
    fn accepts_arabic_latin_and_compound_parts() {
        for good in ["محمد", "عبد الله", "آل سعيد", "الحارثي", "مُحَمَّد", "Ali", "O'Neil", "Jean-Luc", "Zoë", "Ab"] {
            assert!(v(good).is_ok(), "{good:?} should be accepted");
        }
    }

    #[test]
    fn normalizes_spaces_and_tatweel() {
        assert_eq!(v("  عبد    الله ").unwrap(), "عبد الله");
        assert_eq!(v("محـــمد").unwrap(), "محمد");
        assert_eq!(v("Ali\tBaba").unwrap(), "Ali Baba");
    }

    #[test]
    fn required_and_length() {
        assert_eq!(validate_part("third_name", None).unwrap_err(), NamePartError { code: NAME_PART_REQUIRED, field: "third_name" });
        assert_eq!(v("   ").unwrap_err(), NAME_PART_REQUIRED);
        assert_eq!(v("ـــ").unwrap_err(), NAME_PART_REQUIRED);
        assert_eq!(v("م").unwrap_err(), NAME_PART_TOO_SHORT);
        assert_eq!(v(&"ا".repeat(20)).unwrap(), "ا".repeat(20));
        assert_eq!(v(&"ا".repeat(21)).unwrap_err(), NAME_PART_TOO_LONG);
    }

    #[test]
    fn refuses_digits_symbols_links_and_invisible_characters() {
        for bad in [
            "Ali1", "محمد٣", "a.b", "Ali!", "-Ali", "'Ali", "محمد😀", "Ali@x", "http", "Ali\u{200B}x",
            "Ali\u{202E}x", "محمد،", "x_y", "ـ م",
        ] {
            assert!(v(bad).is_err(), "{bad:?} should be refused");
        }
        assert_eq!(v("Ali1").unwrap_err(), NAME_PART_INVALID);
        assert_eq!(v("1").unwrap_err(), NAME_PART_INVALID);
    }

    #[test]
    fn validate_parts_reports_the_first_bad_field() {
        let input = NamePartsInput {
            first_name: Some("محمد".into()),
            second_name: Some("سالم".into()),
            third_name: Some("x1".into()),
            tribe_name: None,
        };
        assert_eq!(
            validate_parts(&input).unwrap_err(),
            NamePartError { code: NAME_PART_INVALID, field: "third_name" }
        );
        let ok = NamePartsInput {
            first_name: Some(" محمد ".into()),
            second_name: Some("سالم".into()),
            third_name: Some("عبد الله".into()),
            tribe_name: Some("الحارثي".into()),
        };
        let parts = validate_parts(&ok).unwrap();
        assert_eq!(parts.short_name(), "محمد الحارثي");
        assert_eq!(parts.full_name(), "محمد سالم عبد الله الحارثي");
        assert!(parts.short_name().chars().count() <= 60);
    }

    #[test]
    fn short_and_full_name_fall_back_to_stored_name() {
        let all = [Some("محمد"), Some("سالم"), Some("علي"), Some("الحارثي")];
        assert_eq!(short_name_or(all, "x"), "محمد الحارثي");
        assert_eq!(full_name_or(all, "x"), "محمد سالم علي الحارثي");
        let partial = [Some("محمد"), None, Some("علي"), Some("الحارثي")];
        assert_eq!(short_name_or(partial, "Google Name"), "Google Name");
        assert_eq!(full_name_or(partial, "Google Name"), "Google Name");
        let blank = [Some("محمد"), Some(" "), Some("علي"), Some("الحارثي")];
        assert_eq!(full_name_or(blank, "n"), "n");
    }

    #[test]
    fn pending_flag_skips_admins() {
        let none = [None, None, None, None];
        let all = [Some("aa"), Some("bb"), Some("cc"), Some("dd")];
        use crate::authz::Role;
        assert!(name_parts_pending(Some(Role::Student), none));
        assert!(name_parts_pending(Some(Role::Teacher), none));
        assert!(!name_parts_pending(Some(Role::Admin), none));
        assert!(!name_parts_pending(Some(Role::Student), all));
        assert!(name_parts_pending(None, none));
    }

    #[test]
    fn google_name_split() {
        let s = |n: &str| split_single_name(n);
        let o = |x: &str| Some(x.to_string());
        assert_eq!(s(""), [None, None, None, None]);
        assert_eq!(s("محمد"), [o("محمد"), None, None, None]);
        assert_eq!(s("محمد الحارثي"), [o("محمد"), None, None, o("الحارثي")]);
        assert_eq!(s("محمد سالم الحارثي"), [o("محمد"), o("سالم"), None, o("الحارثي")]);
        assert_eq!(s("محمد سالم علي الحارثي"), [o("محمد"), o("سالم"), o("علي"), o("الحارثي")]);
        assert_eq!(
            s("محمد سالم علي حمد الحارثي"),
            [o("محمد"), o("سالم"), o("علي حمد"), o("الحارثي")]
        );
        assert_eq!(s("Mary Jane Smith"), [o("Mary"), o("Jane"), None, o("Smith")]);
        // Digits, symbols and other scripts are left out.
        assert_eq!(s("Ali 123 😀 Smith"), [o("Ali"), None, None, o("Smith")]);
        assert_eq!(s("Иван Ali"), [o("Ali"), None, None, None]);
        assert_eq!(s("  ـــ "), [None, None, None, None]);
    }
}
