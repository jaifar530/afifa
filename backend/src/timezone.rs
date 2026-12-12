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
