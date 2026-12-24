// SPDX-License-Identifier: AGPL-3.0-or-later

//! Hijri and Gregorian date wording, and the arithmetic sanity check of a Hijri date.
//!
//! The Hijri date printed on a certificate is chosen in the browser (`Intl`, Umm al-Qura
//! calendar) and can be edited, because Oman's announced month start can differ from a
//! computed calendar. The server only checks ranges and that the date lies within
//! [`MAX_DAYS_FROM_ARITHMETIC`] days of the tabular (arithmetic) Islamic calendar. No calendar
//! library is used.

use chrono::{Datelike, NaiveDate};

pub const HIJRI_MONTHS_AR: [&str; 12] = [
    "محرم",
    "صفر",
    "ربيع الأول",
    "ربيع الآخر",
    "جمادى الأولى",
    "جمادى الآخرة",
    "رجب",
    "شعبان",
    "رمضان",
    "شوال",
    "ذو القعدة",
    "ذو الحجة",
];

/// Gregorian month names as used in Oman and the Gulf (not the Levantine كانون الأول).
pub const GREGORIAN_MONTHS_AR: [&str; 12] = [
    "يناير",
    "فبراير",
    "مارس",
    "أبريل",
    "مايو",
    "يونيو",
    "يوليو",
    "أغسطس",
    "سبتمبر",
    "أكتوبر",
    "نوفمبر",
    "ديسمبر",
];

/// Largest accepted distance between the entered Hijri date and the arithmetic calendar.
pub const MAX_DAYS_FROM_ARITHMETIC: i64 = 3;
pub const MIN_HIJRI_YEAR: i32 = 1400;
pub const MAX_HIJRI_YEAR: i32 = 1600;

/// «3 رجب 1448 هـ» (Latin digits; the document's `digits` setting converts them at render).
pub fn format_hijri(year: i32, month: u32, day: u32) -> String {
    let name = HIJRI_MONTHS_AR
        .get((month as usize).wrapping_sub(1))
        .copied()
        .unwrap_or("");
    format!("{day} {name} {year} هـ")
}

/// «12 ديسمبر 2026 م».
pub fn format_gregorian(year: i32, month: u32, day: u32) -> String {
    let name = GREGORIAN_MONTHS_AR
        .get((month as usize).wrapping_sub(1))
        .copied()
        .unwrap_or("");
    format!("{day} {name} {year} م")
}

/// Julian day number of 1 Muharram 1 AH in the civil (Friday) epoch.
const ISLAMIC_EPOCH_JDN: i64 = 1_948_440;

fn jdn_from_gregorian(date: NaiveDate) -> i64 {
    // 0001-01-01 (num_days_from_ce = 1) is JDN 1_721_426.
    date.num_days_from_ce() as i64 + 1_721_425
}

/// Julian day number of a date of the tabular Islamic calendar.
fn jdn_from_hijri(year: i32, month: u32, day: u32) -> i64 {
    let y = year as i64;
    let m = month as i64;
    let d = day as i64;
    // ceil(29.5 * (m - 1)) without floats: (59 * (m - 1) + 1) / 2
    d + (59 * (m - 1) + 1) / 2 + (y - 1) * 354 + (3 + 11 * y).div_euclid(30) + ISLAMIC_EPOCH_JDN - 1
}

/// Tabular Islamic date of a Gregorian date (arithmetic calendar, civil epoch, leap years
/// 2, 5, 7, 10, 13, 16, 18, 21, 24, 26, 29 of each 30-year cycle).
pub fn gregorian_to_hijri(date: NaiveDate) -> (i32, u32, u32) {
    let jdn = jdn_from_gregorian(date);
    let year = ((30 * (jdn - ISLAMIC_EPOCH_JDN) + 10_646).div_euclid(10_631)) as i32;
    let start = jdn_from_hijri(year, 1, 1);
    let mut month = 1u32;
    while month < 12 && jdn >= jdn_from_hijri(year, month + 1, 1) {
        month += 1;
    }
    let day = (jdn - jdn_from_hijri(year, month, 1) + 1) as u32;
    debug_assert!(jdn >= start);
    (year, month, day)
}

/// First year of [`UMM_AL_QURA_MONTHS`]; its 1 Muharram is 2023-07-19 (JDN 2_460_145).
const UMM_AL_QURA_FIRST_YEAR: i32 = 1445;
const UMM_AL_QURA_START_JDN: i64 = 2_460_145;

/// Month lengths of 1445 to 1500 AH (to 2077-11-16) in the Umm al-Qura calendar, from ICU's
/// `islamic-umalqura`, which the browser uses: bit 0 is Muharram, a set bit a month of 30 days.
#[rustfmt::skip]
const UMM_AL_QURA_MONTHS: [u16; 56] = [
    0x92e, 0x26e, 0x55d, 0xada, 0x6d4, 0x6a5, 0xb27, 0xa4d, 0x4ad, 0x56d, 0xb5a, 0x754, 0xf49, 0xe92,
    0xd26, 0xa56, 0x356, 0x6b5, 0xbaa, 0xb92, 0xb25, 0x68b, 0xa9b, 0x55a, 0xada, 0x5b4, 0xda9, 0xb52,
    0xa9a, 0x536, 0x276, 0x575, 0xaf2, 0x6d4, 0x6a9, 0x555, 0x2ad, 0x4bd, 0x9ba, 0x574, 0xb69, 0xb52,
    0xa95, 0x52d, 0xa5d, 0x4da, 0xad9, 0x6b2, 0xe95, 0xe2a, 0xc96, 0x92e, 0xaad, 0x56a, 0xd65, 0xd4a,
];

/// Umm al-Qura date of a Gregorian date, as the browser computes it (AF-069: the samples of the
/// designer showed the arithmetic calendar, a day behind). Outside the table: the arithmetic one.
pub fn umm_al_qura(date: NaiveDate) -> (i32, u32, u32) {
    let mut days = jdn_from_gregorian(date) - UMM_AL_QURA_START_JDN;
    if days >= 0 {
        for (year, months) in (UMM_AL_QURA_FIRST_YEAR..).zip(UMM_AL_QURA_MONTHS) {
            for month in 0..12u32 {
                let length = 29 + i64::from((months >> month) & 1);
                if days < length {
                    return (year, month + 1, days as u32 + 1);
                }
                days -= length;
            }
        }
    }
    gregorian_to_hijri(date)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HijriError {
    /// Year, month or day out of range; the field name is given.
    OutOfRange(&'static str),
    /// Too far from the arithmetic calendar; the distance in days is given.
    TooFar(i64),
}

impl std::fmt::Display for HijriError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HijriError::OutOfRange(field) => write!(f, "hijri {field} out of range"),
            HijriError::TooFar(days) => write!(
                f,
                "hijri date is {days} days from the computed calendar (at most {MAX_DAYS_FROM_ARITHMETIC})"
            ),
        }
    }
}

/// Check a Hijri date entered for a Gregorian issue date.
pub fn check_hijri(
    gregorian: NaiveDate,
    year: i32,
    month: u32,
    day: u32,
) -> Result<(), HijriError> {
    if !(MIN_HIJRI_YEAR..=MAX_HIJRI_YEAR).contains(&year) {
        return Err(HijriError::OutOfRange("year"));
    }
    if !(1..=12).contains(&month) {
        return Err(HijriError::OutOfRange("month"));
    }
    if !(1..=30).contains(&day) {
        return Err(HijriError::OutOfRange("day"));
    }
    let distance = (jdn_from_hijri(year, month, day) - jdn_from_gregorian(gregorian)).abs();
    if distance > MAX_DAYS_FROM_ARITHMETIC {
        return Err(HijriError::TooFar(distance));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    /// Umm al-Qura dates (from ICU `islamic-umalqura`, the calendar the browser uses).
    const KNOWN: [(&str, i32, u32, u32); 12] = [
        ("2026-12-12", 1448, 7, 3),
        ("2024-07-07", 1446, 1, 1),
        ("2024-03-11", 1445, 9, 1),
        ("2024-04-10", 1445, 10, 1),
        ("2024-06-16", 1445, 12, 10),
        ("2023-07-19", 1445, 1, 1),
        ("2025-06-26", 1447, 1, 1),
        ("2025-03-01", 1446, 9, 1),
        ("2026-02-18", 1447, 9, 1),
        ("2018-09-11", 1440, 1, 1),
        ("1999-04-17", 1420, 1, 1),
        ("2040-06-30", 1462, 6, 20),
    ];

    #[test]
    fn known_umm_al_qura_dates_pass_the_sanity_check() {
        for (g, y, m, dd) in KNOWN {
            assert_eq!(check_hijri(d(g), y, m, dd), Ok(()), "{g} = {dd}/{m}/{y}");
            let distance = (jdn_from_hijri(y, m, dd) - jdn_from_gregorian(d(g))).abs();
            assert!(
                distance <= 2,
                "{g}: arithmetic calendar {distance} days away"
            );
        }
    }

    #[test]
    fn arithmetic_conversion_is_close_to_umm_al_qura() {
        for (g, y, m, dd) in KNOWN {
            let (ay, am, ad) = gregorian_to_hijri(d(g));
            // The conversion is exact for the arithmetic calendar (round trip) …
            assert_eq!(jdn_from_hijri(ay, am, ad), jdn_from_gregorian(d(g)), "{g}");
            // … and at most two days from Umm al-Qura on these dates.
            let diff = (jdn_from_hijri(ay, am, ad) - jdn_from_hijri(y, m, dd)).abs();
            assert!(diff <= 2, "{g}: arithmetic {ad}/{am}/{ay} vs {dd}/{m}/{y}");
            assert!(
                (ay, am) == (y, m) || ad <= 2 || ad >= 29,
                "{g}: arithmetic {ad}/{am}/{ay} vs {dd}/{m}/{y}"
            );
        }
    }

    #[test]
    fn umm_al_qura_is_the_browsers_date() {
        for (g, y, m, dd) in KNOWN {
            if d(g) >= d("2023-07-19") {
                assert_eq!(umm_al_qura(d(g)), (y, m, dd), "{g}");
            }
        }
        // AF-069: 23 December 2026 is 14 Rajab, not 13.
        assert_eq!(umm_al_qura(d("2026-12-23")), (1448, 7, 14));
        assert_eq!(umm_al_qura(d("2030-01-05")), (1451, 9, 1));
        // The table's last day, and the arithmetic calendar on both sides of it.
        assert_eq!(umm_al_qura(d("2077-11-16")), (1500, 12, 30));
        for g in ["2077-11-17", "2023-07-18", "1999-04-17"] {
            assert_eq!(umm_al_qura(d(g)), gregorian_to_hijri(d(g)), "{g}");
        }
    }

    #[test]
    fn a_wrong_month_or_far_day_is_refused() {
        // 2026-12-12 is 3 Rajab 1448; Jumada al-Akhirah (one month earlier) is refused.
        assert!(matches!(
            check_hijri(d("2026-12-12"), 1448, 6, 3),
            Err(HijriError::TooFar(_))
        ));
        assert!(matches!(
            check_hijri(d("2026-12-12"), 1448, 7, 9),
            Err(HijriError::TooFar(_))
        ));
        assert_eq!(check_hijri(d("2026-12-12"), 1448, 7, 5), Ok(()));
        assert_eq!(check_hijri(d("2026-12-12"), 1448, 7, 1), Ok(()));
    }

    #[test]
    fn ranges_are_checked() {
        let g = d("2026-12-12");
        assert_eq!(
            check_hijri(g, 1399, 7, 3),
            Err(HijriError::OutOfRange("year"))
        );
        assert_eq!(
            check_hijri(g, 1601, 7, 3),
            Err(HijriError::OutOfRange("year"))
        );
        assert_eq!(
            check_hijri(g, 1448, 0, 3),
            Err(HijriError::OutOfRange("month"))
        );
        assert_eq!(
            check_hijri(g, 1448, 13, 3),
            Err(HijriError::OutOfRange("month"))
        );
        assert_eq!(
            check_hijri(g, 1448, 7, 0),
            Err(HijriError::OutOfRange("day"))
        );
        assert_eq!(
            check_hijri(g, 1448, 7, 31),
            Err(HijriError::OutOfRange("day"))
        );
    }

    #[test]
    fn month_names() {
        assert_eq!(format_hijri(1448, 7, 3), "3 رجب 1448 هـ");
        assert_eq!(format_hijri(1448, 6, 2), "2 جمادى الآخرة 1448 هـ");
        assert_eq!(format_hijri(1447, 9, 1), "1 رمضان 1447 هـ");
        assert_eq!(format_hijri(1446, 12, 10), "10 ذو الحجة 1446 هـ");
        assert_eq!(format_gregorian(2026, 12, 12), "12 ديسمبر 2026 م");
        assert_eq!(format_gregorian(2026, 1, 5), "5 يناير 2026 م");
        assert_eq!(HIJRI_MONTHS_AR.len(), 12);
        assert!(!GREGORIAN_MONTHS_AR.contains(&"كانون الأول"));
    }
}
