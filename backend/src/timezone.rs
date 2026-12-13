// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use chrono_tz::Tz;

// AF-009 (plan 4.6, D8): halaqat default to Oman time.
const DEFAULT_TZ: &str = "Asia/Muscat";

/// Returns the IANA name if `s` parses as a valid chrono_tz zone; rejects malformed input.
pub fn validate_iana_timezone(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<Tz>().ok().map(|_| trimmed)
}

/// Parse an IANA timezone, falling back to the default zone only when invalid.
pub fn parse_tz(s: &str) -> Tz {
    validate_iana_timezone(s)
        .and_then(|name| name.parse().ok())
        .unwrap_or(chrono_tz::Asia::Muscat)
}

/// Arabic and English names for the zones Afifa's users are most likely in.
const CITY_LABELS: &[(&str, &str, &str)] = &[
    ("Asia/Muscat", "مسقط", "Muscat"),
    ("Asia/Riyadh", "الرياض", "Riyadh"),
    ("Asia/Dubai", "دبي", "Dubai"),
    ("Asia/Qatar", "الدوحة", "Doha"),
    ("Asia/Bahrain", "المنامة", "Manama"),
    ("Asia/Kuwait", "الكويت", "Kuwait"),
    ("Asia/Baghdad", "بغداد", "Baghdad"),
    ("Asia/Amman", "عمّان", "Amman"),
    ("Asia/Damascus", "دمشق", "Damascus"),
    ("Asia/Beirut", "بيروت", "Beirut"),
    ("Asia/Jerusalem", "القدس", "Jerusalem"),
    ("Asia/Gaza", "غزة", "Gaza"),
    ("Asia/Aden", "عدن", "Aden"),
    ("Asia/Karachi", "كراتشي", "Karachi"),
    ("Asia/Kuala_Lumpur", "كوالالمبور", "Kuala Lumpur"),
    ("Asia/Jakarta", "جاكرتا", "Jakarta"),
    ("Europe/Istanbul", "إسطنبول", "Istanbul"),
    ("Africa/Cairo", "القاهرة", "Cairo"),
    ("Africa/Khartoum", "الخرطوم", "Khartoum"),
    ("Africa/Tripoli", "طرابلس", "Tripoli"),
    ("Africa/Tunis", "تونس", "Tunis"),
    ("Africa/Algiers", "الجزائر", "Algiers"),
    ("Africa/Casablanca", "الدار البيضاء", "Casablanca"),
    ("Africa/Nouakchott", "نواكشوط", "Nouakchott"),
    ("Europe/Paris", "باريس", "Paris"),
    ("Europe/London", "لندن", "London"),
    ("Europe/Berlin", "برلين", "Berlin"),
    ("America/New_York", "نيويورك", "New York"),
    ("America/Toronto", "تورونتو", "Toronto"),
];

/// City label for common zones; otherwise the IANA city segment (underscores → spaces).
pub fn tz_city_label(locale: &str, tz: &str) -> String {
    let tz = tz.trim();
    if let Some((_, ar, en)) = CITY_LABELS.iter().find(|(name, _, _)| *name == tz) {
        return if locale == "ar" { (*ar).to_string() } else { (*en).to_string() };
    }
    tz.rsplit('/').next().unwrap_or(tz).replace('_', " ")
}

/// Default IANA zone used when none is provided.
pub fn default_timezone() -> &'static str {
    DEFAULT_TZ
}

/// AF-024: the calendar day of `now` in `tz` as a UTC interval `[start, end)`.
/// Daily limits (codes per student, the e-mail budget) count by the Oman day.
pub fn local_day_bounds(
    tz: Tz,
    now: chrono::DateTime<chrono::Utc>,
) -> (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) {
    use chrono::{Duration, TimeZone, Utc};
    let day = now.with_timezone(&tz).date_naive();
    let start_of = |d: chrono::NaiveDate| {
        let midnight = d.and_hms_opt(0, 0, 0).expect("midnight exists");
        // A zone whose clocks jump at midnight has no local 00:00 that day:
        // take the first instant of the day (UTC midnight is a safe stand-in).
        tz.from_local_datetime(&midnight)
            .earliest()
            .map(|t| t.with_timezone(&Utc))
            .unwrap_or_else(|| Utc.from_utc_datetime(&midnight))
    };
    let start = start_of(day);
    let end = start_of(day + Duration::days(1));
    (start, end)
}

/// AF-024: the Asia/Muscat calendar day of `now`.
pub fn muscat_day(now: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDate {
    now.with_timezone(&chrono_tz::Asia::Muscat).date_naive()
}

/// AF-024: [`local_day_bounds`] in Asia/Muscat.
pub fn muscat_day_bounds(
    now: chrono::DateTime<chrono::Utc>,
) -> (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) {
    local_day_bounds(chrono_tz::Asia::Muscat, now)
}

#[cfg(test)]
mod day_bounds_tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    #[test]
    fn muscat_day_runs_from_20_00_utc_to_20_00_utc() {
        // 2026-12-13 23:30 Muscat = 19:30 UTC: still the 13th.
        let now = Utc.with_ymd_and_hms(2026, 12, 13, 19, 30, 0).unwrap();
        let (start, end) = muscat_day_bounds(now);
        assert_eq!(start, Utc.with_ymd_and_hms(2026, 12, 12, 20, 0, 0).unwrap());
        assert_eq!(end, Utc.with_ymd_and_hms(2026, 12, 13, 20, 0, 0).unwrap());
        assert_eq!(muscat_day(now).to_string(), "2026-12-13");
        // 00:00 Muscat (20:00 UTC) starts the 14th.
        let midnight = Utc.with_ymd_and_hms(2026, 12, 13, 20, 0, 0).unwrap();
        assert_eq!(muscat_day(midnight).to_string(), "2026-12-14");
        assert_eq!(muscat_day_bounds(midnight).0, midnight);
    }
}
