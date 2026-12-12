// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-020: the profile rules of this deployment, in one place.
//!
//! Fixed values: the allowed country, the phone rule, the spoken languages
//! offered, the university list and its default. The website mirrors them in
//! `frontend/src/data/profilePolicy.ts`; this file is the authority. To widen
//! later, edit both files. The only rule an admin can switch at run time is
//! whether male accounts may register (`app_settings`, see [`crate::app_settings`]).

/// The only country a non-admin may store.
pub const ALLOWED_COUNTRY: &str = "OM";

/// Dial code for [`ALLOWED_COUNTRY`]; phones are stored as `+968XXXXXXXX`.
pub const PHONE_DIAL_CODE: &str = "+968";

/// Spoken languages offered on the profile (ISO 639 codes): Arabic, English,
/// Swahili, Balochi. Older stored codes (`fr`, `id`, `ru`) stay until the user saves.
pub const SPOKEN_LANGUAGE_CODES: &[&str] = &["ar", "en", "sw", "bal"];

/// University codes. Codes, not names: the website holds the labels.
pub const UNIVERSITY_CODES: &[&str] = &["a_sharqiyah"];

/// Stored when a profile save does not name a university.
pub const DEFAULT_UNIVERSITY: &str = "a_sharqiyah";

/// `app_settings` key of the male switch (default off when the row is absent).
pub const MALE_REGISTRATION_OPEN_KEY: &str = "male_registration_open";

/// Error codes, answered with `400`.
pub const ERR_MALE_CLOSED: &str = "male_registration_closed";
pub const ERR_COUNTRY: &str = "invalid_country";
pub const ERR_PHONE: &str = "invalid_phone";
pub const ERR_LANGUAGE: &str = "invalid_language";
pub const ERR_UNIVERSITY: &str = "invalid_university";

/// An Omani mobile number as `+968XXXXXXXX`, or `None`.
///
/// Accepts `+968XXXXXXXX`, `00968XXXXXXXX` or the 8 local digits, with spaces
/// or hyphens. The 8 digits must start with 7 or 9 (Oman mobile ranges); finer
/// prefix checks are not used (number portability, new ranges).
pub fn normalize_oman_phone(raw: &str) -> Option<String> {
    let compact: String = raw.chars().filter(|c| !matches!(c, ' ' | '-')).collect();
    let local = if let Some(rest) = compact.strip_prefix("+968") {
        rest
    } else if let Some(rest) = compact.strip_prefix("00968") {
        rest
    } else {
        compact.as_str()
    };
    let valid = local.len() == 8
        && local.chars().all(|c| c.is_ascii_digit())
        && matches!(local.as_bytes()[0], b'7' | b'9');
    valid.then(|| format!("{PHONE_DIAL_CODE}{local}"))
}

pub fn is_offered_language(code: &str) -> bool {
    SPOKEN_LANGUAGE_CODES.contains(&code)
}

/// The spoken languages to store: optional (an empty list is fine), every
/// code from the offered list, duplicates removed (first one kept).
pub fn validate_spoken_languages(codes: &[String]) -> Result<Vec<String>, &'static str> {
    let mut out: Vec<String> = Vec::with_capacity(codes.len());
    for raw in codes {
        let code = raw.trim();
        if !is_offered_language(code) {
            return Err(ERR_LANGUAGE);
        }
        if !out.iter().any(|c| c == code) {
            out.push(code.to_string());
        }
    }
    Ok(out)
}

/// The university code to store: absent or empty → [`DEFAULT_UNIVERSITY`];
/// a code from the list → that code; anything else → `invalid_university`.
pub fn resolve_university(raw: Option<&str>) -> Result<&'static str, &'static str> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(DEFAULT_UNIVERSITY),
        Some(code) => UNIVERSITY_CODES
            .iter()
            .copied()
            .find(|c| *c == code)
            .ok_or(ERR_UNIVERSITY),
    }
}

/// Country rule: admins may store any (already checked) code; everyone else
/// only [`ALLOWED_COUNTRY`]. `None` (no country sent) passes.
pub fn check_country(country: Option<&str>, is_admin: bool) -> Result<(), &'static str> {
    match country {
        Some(c) if !is_admin && !c.eq_ignore_ascii_case(ALLOWED_COUNTRY) => Err(ERR_COUNTRY),
        _ => Ok(()),
    }
}

/// Gender rule for a self-service write.
///
/// Setting `male` is refused while the switch is off, unless the writer is an
/// admin or the account already has `male` stored (it keeps it unchanged).
/// Any other value (female, nothing) always passes.
pub fn check_gender(
    new_gender: Option<&str>,
    stored_gender: Option<&str>,
    is_admin: bool,
    male_registration_open: bool,
) -> Result<(), &'static str> {
    if new_gender != Some("male") || is_admin || male_registration_open || stored_gender == Some("male") {
        return Ok(());
    }
    Err(ERR_MALE_CLOSED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oman_phone_accepts_mobile_numbers_in_several_forms() {
        for raw in ["+96891234567", "+968 9123 4567", "0096871234567", "71234567", "9-123-4567"] {
            assert!(normalize_oman_phone(raw).is_some(), "{raw}");
        }
        assert_eq!(normalize_oman_phone("+968 9123 4567").as_deref(), Some("+96891234567"));
        assert_eq!(normalize_oman_phone("71234567").as_deref(), Some("+96871234567"));
    }

    #[test]
    fn oman_phone_refuses_other_numbers() {
        for raw in [
            "",
            "+968",
            "+9689123456",     // 7 digits
            "+968912345678",   // 9 digits
            "+96821234567",    // landline (2x)
            "+96881234567",    // starts with 8
            "+966512345678",   // Saudi
            "+96891234a67",    // letter
            "+968+91234567",
            "968912345678",    // country code without + or 00
        ] {
            assert_eq!(normalize_oman_phone(raw), None, "{raw}");
        }
    }

    #[test]
    fn languages_are_optional_and_from_the_list() {
        assert_eq!(validate_spoken_languages(&[]), Ok(vec![]));
        let ok = vec!["ar".to_string(), "bal".to_string(), "sw".to_string(), "ar".to_string()];
        assert_eq!(validate_spoken_languages(&ok), Ok(vec!["ar".into(), "bal".into(), "sw".into()]));
        for old in ["fr", "id", "ru", "", "AR"] {
            assert_eq!(validate_spoken_languages(&[old.to_string()]), Err(ERR_LANGUAGE), "{old}");
        }
    }

    #[test]
    fn university_defaults_and_refuses_unknown_codes() {
        assert_eq!(resolve_university(None), Ok("a_sharqiyah"));
        assert_eq!(resolve_university(Some("  ")), Ok("a_sharqiyah"));
        assert_eq!(resolve_university(Some("a_sharqiyah")), Ok("a_sharqiyah"));
        assert_eq!(resolve_university(Some("squ")), Err(ERR_UNIVERSITY));
        assert!(UNIVERSITY_CODES.contains(&DEFAULT_UNIVERSITY));
    }

    #[test]
    fn country_is_oman_except_for_admins() {
        assert_eq!(check_country(Some("OM"), false), Ok(()));
        assert_eq!(check_country(Some("om"), false), Ok(()));
        assert_eq!(check_country(None, false), Ok(()));
        assert_eq!(check_country(Some("SA"), false), Err(ERR_COUNTRY));
        assert_eq!(check_country(Some("SA"), true), Ok(()));
    }

    #[test]
    fn male_refused_while_the_switch_is_off() {
        assert_eq!(check_gender(Some("male"), None, false, false), Err(ERR_MALE_CLOSED));
        assert_eq!(check_gender(Some("male"), Some("female"), false, false), Err(ERR_MALE_CLOSED));
    }

    #[test]
    fn male_allowed_when_open_for_admins_and_for_existing_males() {
        assert_eq!(check_gender(Some("male"), None, false, true), Ok(()));
        assert_eq!(check_gender(Some("male"), None, true, false), Ok(()));
        assert_eq!(check_gender(Some("male"), Some("male"), false, false), Ok(()));
    }

    #[test]
    fn female_and_no_gender_always_pass() {
        assert_eq!(check_gender(Some("female"), None, false, false), Ok(()));
        assert_eq!(check_gender(Some("female"), Some("male"), false, false), Ok(()));
        assert_eq!(check_gender(None, None, false, false), Ok(()));
    }
}
