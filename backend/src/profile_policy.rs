// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-020: the profile rules of this deployment, in one place.
//!
//! Fixed values: the allowed country, the phone rule and the spoken languages
//! offered. The website mirrors them in `frontend/src/data/profilePolicy.ts`;
//! this file is the authority. To widen later, edit both files. Admins switch
//! at run time whether male accounts may register (`app_settings`, see
//! [`crate::app_settings`]) and, since AF-023, which institutions are offered
//! ([`crate::institutions`]; the rule is [`resolve_university`]).

/// The only country a non-admin may store.
pub const ALLOWED_COUNTRY: &str = "OM";

/// Dial code for [`ALLOWED_COUNTRY`]; phones are stored as `+968XXXXXXXX`.
pub const PHONE_DIAL_CODE: &str = "+968";

/// Spoken languages offered on the profile (ISO 639 codes): Arabic, English,
/// Swahili, Balochi. Older stored codes (`fr`, `id`, `ru`) stay until the user saves.
pub const SPOKEN_LANGUAGE_CODES: &[&str] = &["ar", "en", "sw", "bal"];

/// `app_settings` key of the male switch (default off when the row is absent).
pub const MALE_REGISTRATION_OPEN_KEY: &str = "male_registration_open";

/// Error codes, answered with `400`.
pub const ERR_MALE_CLOSED: &str = "male_registration_closed";
pub const ERR_COUNTRY: &str = "invalid_country";
pub const ERR_PHONE: &str = "invalid_phone";
pub const ERR_LANGUAGE: &str = "invalid_language";
pub const ERR_UNIVERSITY: &str = "invalid_university";
pub const ERR_UNIVERSITY_REQUIRED: &str = "university_required";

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

/// AF-023: the institution code to store on a profile save.
///
/// - the code of an `enabled` institution → that code;
/// - the user's own `stored` code, even if since disabled → kept;
/// - absent or empty → the user's own `stored` code when there is one (a save
///   without the field never replaces it), else the only enabled institution
///   when exactly one is enabled, otherwise `university_required`;
/// - anything else (unknown or disabled) → `invalid_university`.
pub fn resolve_university(
    raw: Option<&str>,
    stored: Option<&str>,
    enabled: &[String],
) -> Result<String, &'static str> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None if stored.map(str::trim).is_some_and(|c| !c.is_empty()) => {
            Ok(stored.unwrap_or_default().trim().to_string())
        }
        None => match enabled {
            [only] => Ok(only.clone()),
            _ => Err(ERR_UNIVERSITY_REQUIRED),
        },
        Some(code) if enabled.iter().any(|c| c == code) => Ok(code.to_string()),
        Some(code) if stored.map(str::trim) == Some(code) => Ok(code.to_string()),
        Some(_) => Err(ERR_UNIVERSITY),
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

    fn codes(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn university_an_enabled_code_is_stored() {
        let enabled = codes(&["a_sharqiyah", "inst_0000beef"]);
        assert_eq!(resolve_university(Some("inst_0000beef"), None, &enabled), Ok("inst_0000beef".into()));
        assert_eq!(resolve_university(Some(" a_sharqiyah "), Some("x"), &enabled), Ok("a_sharqiyah".into()));
    }

    #[test]
    fn university_the_stored_code_is_kept_even_when_disabled() {
        let enabled = codes(&["a_sharqiyah"]);
        assert_eq!(
            resolve_university(Some("inst_disabled"), Some("inst_disabled"), &enabled),
            Ok("inst_disabled".into())
        );
    }

    #[test]
    fn university_absent_takes_the_only_enabled_one() {
        let enabled = codes(&["a_sharqiyah"]);
        assert_eq!(resolve_university(None, None, &enabled), Ok("a_sharqiyah".into()));
        // Absent keeps the user's stored code, even a disabled one, whatever is enabled.
        assert_eq!(resolve_university(Some("  "), Some("old"), &enabled), Ok("old".into()));
        assert_eq!(resolve_university(None, Some("inst_disabled"), &enabled), Ok("inst_disabled".into()));
    }

    #[test]
    fn university_absent_with_several_or_none_enabled_is_required() {
        let two = codes(&["a_sharqiyah", "inst_0000beef"]);
        assert_eq!(resolve_university(None, None, &two), Err(ERR_UNIVERSITY_REQUIRED));
        assert_eq!(resolve_university(Some(" "), Some("a_sharqiyah"), &two), Ok("a_sharqiyah".into()));
        assert_eq!(resolve_university(None, None, &[]), Err(ERR_UNIVERSITY_REQUIRED));
    }

    #[test]
    fn university_unknown_or_disabled_codes_are_refused() {
        let enabled = codes(&["a_sharqiyah"]);
        assert_eq!(resolve_university(Some("squ"), None, &enabled), Err(ERR_UNIVERSITY));
        assert_eq!(resolve_university(Some("inst_disabled"), Some("a_sharqiyah"), &enabled), Err(ERR_UNIVERSITY));
        assert_eq!(resolve_university(Some("inst_disabled"), None, &enabled), Err(ERR_UNIVERSITY));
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
