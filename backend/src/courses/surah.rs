// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-049: the سورة of a مقرر (plan 4.1, D1-D8, D15).
//!
//! `courses.surah` (migration 100) holds the number of the one سورة a مقرر
//! is about, or NULL for a مقرر made by name only. With a سورة and no name
//! the server writes the derived names ([`course_name_ar`],
//! [`course_name_en`]): «سورة الملك» and "Surah Al-Mulk". Its number of
//! آيات is [`ayahs_total`] (رواية حفص).

use axum::http::StatusCode;

use crate::api::coded_error::CodedError;

/// `400`: a create body with neither a سورة nor an Arabic name.
pub const CODE_SURAH_REQUIRED: &str = "surah_required";
/// `400`: a `surah` outside 1..114.
pub const CODE_INVALID_SURAH: &str = "invalid_surah";

/// The number of a سورة as given in a body: `Ok(n)` for 1..114, else
/// `400 invalid_surah`.
pub fn check(n: i64) -> Result<i16, CodedError> {
    if (1..=114).contains(&n) {
        Ok(n as i16)
    } else {
        Err(CodedError::new(StatusCode::BAD_REQUEST, CODE_INVALID_SURAH))
    }
}

/// D4/D6: «سورة <name without تشكيل>», e.g. «سورة الملك» for 67.
pub fn course_name_ar(surah: i16) -> String {
    let name = crate::notifications::surah_name_plain_ar(i32::from(surah)).unwrap_or_default();
    format!("سورة {name}")
}

/// D4: "Surah <English name>", e.g. "Surah Al-Mulk" for 67.
pub fn course_name_en(surah: i16) -> String {
    let name = crate::notifications::surah_name_en(i32::from(surah)).unwrap_or_default();
    format!("Surah {name}")
}

/// D8: is `name_ar` the derived name of `surah`? (`false` without one.)
pub fn is_derived_name(name_ar: &str, surah: Option<i16>) -> bool {
    surah.is_some_and(|s| name_ar == course_name_ar(s))
}

/// D15: the آيات of the سورة (رواية حفص); `None` without one.
pub fn ayahs_total(surah: Option<i16>) -> Option<i32> {
    surah
        .map(|s| crate::quran_ayah_counts::total_ayahs_in_surah(i32::from(s)))
        .filter(|n| *n > 0)
}

/// D5, phase B3 (A5): the title of a مقرر where it stands alone (a
/// certificate's «اسم المقرر»): «مقرر سورة الملك» when the stored name is the
/// derived one, else the stored name as it is.
pub fn course_title(name_ar: &str, surah: Option<i16>) -> String {
    if is_derived_name(name_ar, surah) {
        format!("مقرر {name_ar}")
    } else {
        name_ar.to_string()
    }
}

/// Phase B3 (A5): the الإنجاز a certificate gets when none is typed, in a
/// course series of a مقرر with a سورة: «حفظ سورة الملك» when `memorise`
/// (a حفظ series), else «مقرر سورة الملك».
pub fn achievement_prefill(surah: i16, memorise: bool) -> String {
    let name = course_name_ar(surah);
    if memorise {
        format!("حفظ {name}")
    } else {
        format!("مقرر {name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derived_names() {
        assert_eq!(course_name_ar(67), "سورة الملك");
        assert_eq!(course_name_en(67), "Surah Al-Mulk");
        assert_eq!(course_name_ar(19), "سورة مريم");
        assert_eq!(course_name_ar(42), "سورة الشورى");
        assert!(is_derived_name("سورة الملك", Some(67)));
        assert!(!is_derived_name("سورة الملك", Some(66)));
        assert!(!is_derived_name("سورة الملك", None));
        assert_eq!(ayahs_total(Some(67)), Some(30));
        assert_eq!(ayahs_total(Some(2)), Some(286));
        assert_eq!(ayahs_total(None), None);
        assert_eq!(check(1).unwrap(), 1);
        assert_eq!(check(114).unwrap(), 114);
        assert_eq!(check(0).unwrap_err().code, CODE_INVALID_SURAH);
        assert_eq!(check(115).unwrap_err().code, CODE_INVALID_SURAH);
        assert_eq!(check(-1).unwrap_err().code, CODE_INVALID_SURAH);
        assert_eq!(check(i64::MAX).unwrap_err().code, CODE_INVALID_SURAH);
    }

    #[test]
    fn certificate_texts() {
        assert_eq!(course_title("سورة الملك", Some(67)), "مقرر سورة الملك");
        // A custom name, or a name that is another سورة's: as stored.
        assert_eq!(course_title("مقرر الربيع", Some(67)), "مقرر الربيع");
        assert_eq!(course_title("سورة مريم", Some(67)), "سورة مريم");
        assert_eq!(course_title("سورة الملك", None), "سورة الملك");
        assert_eq!(achievement_prefill(67, true), "حفظ سورة الملك");
        assert_eq!(achievement_prefill(67, false), "مقرر سورة الملك");
        assert_eq!(achievement_prefill(42, true), "حفظ سورة الشورى");
    }
}
