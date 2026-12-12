// SPDX-License-Identifier: AGPL-3.0-or-later
//! Afifa weekly rules → RFC 5545 RRULE for Google Calendar.
//!
//! Afifa stores repeats as `weekly:0,2` where 0 = Monday … 6 = Sunday
//! (`sessions.recurrence_rule`, `schedules.day_of_week`). Google needs
//! `RRULE:FREQ=WEEKLY;BYDAY=MO,WE;UNTIL=<UTC>`. UNTIL is always UTC
//! (`YYYYMMDDTHHMMSSZ`) because the event start carries a time zone.

use chrono::{DateTime, Utc};

const BYDAY: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

/// RFC 5545 day code for an Afifa weekday (0 = Monday … 6 = Sunday).
pub fn byday_code(day: u8) -> Option<&'static str> {
    BYDAY.get(day as usize).copied()
}

/// Parse `weekly:0,2` into sorted, unique weekdays. `None` for anything else.
pub fn parse_weekly_rule(rule: &str) -> Option<Vec<u8>> {
    let days = rule.trim().strip_prefix("weekly:")?;
    let mut out: Vec<u8> = Vec::new();
    for part in days.split(',') {
        let d: u8 = part.trim().parse().ok()?;
        if d > 6 {
            return None;
        }
        out.push(d);
    }
    out.sort_unstable();
    out.dedup();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn format_until(until: DateTime<Utc>) -> String {
    until.format("%Y%m%dT%H%M%SZ").to_string()
}

/// Build the RRULE line for weekly days ending at `until` (inclusive).
pub fn build_weekly_rrule(days: &[u8], until: DateTime<Utc>) -> Option<String> {
    let mut sorted: Vec<u8> = days.iter().copied().filter(|d| *d <= 6).collect();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.is_empty() {
        return None;
    }
    let byday: Vec<&str> = sorted.iter().filter_map(|d| byday_code(*d)).collect();
    Some(format!(
        "RRULE:FREQ=WEEKLY;BYDAY={};UNTIL={}",
        byday.join(","),
        format_until(until)
    ))
}

/// `weekly:0,2` + last occurrence → RRULE.
pub fn weekly_rule_to_rrule(rule: &str, until: DateTime<Utc>) -> Option<String> {
    build_weekly_rrule(&parse_weekly_rule(rule)?, until)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn monday_and_wednesday() {
        let until = Utc.with_ymd_and_hms(2027, 1, 13, 15, 0, 0).unwrap();
        assert_eq!(
            weekly_rule_to_rrule("weekly:0,2", until).unwrap(),
            "RRULE:FREQ=WEEKLY;BYDAY=MO,WE;UNTIL=20270113T150000Z"
        );
    }

    #[test]
    fn sunday_is_six_and_maps_to_su() {
        let until = Utc.with_ymd_and_hms(2026, 12, 27, 16, 30, 0).unwrap();
        assert_eq!(
            weekly_rule_to_rrule("weekly:6", until).unwrap(),
            "RRULE:FREQ=WEEKLY;BYDAY=SU;UNTIL=20261227T163000Z"
        );
        assert_eq!(byday_code(6), Some("SU"));
        assert_eq!(byday_code(7), None);
    }

    #[test]
    fn until_is_written_in_utc() {
        // 19:00 in Muscat (UTC+4) is 15:00 UTC.
        let muscat: chrono_tz::Tz = "Asia/Muscat".parse().unwrap();
        let local = muscat.with_ymd_and_hms(2027, 2, 1, 19, 0, 0).unwrap();
        let rule = weekly_rule_to_rrule("weekly:0", local.with_timezone(&Utc)).unwrap();
        assert!(rule.ends_with("UNTIL=20270201T150000Z"), "{rule}");
    }

    #[test]
    fn days_are_sorted_and_deduplicated() {
        assert_eq!(parse_weekly_rule("weekly:6,0,6,3"), Some(vec![0, 3, 6]));
        let until = Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(
            build_weekly_rrule(&[6, 1, 1], until).unwrap(),
            "RRULE:FREQ=WEEKLY;BYDAY=TU,SU;UNTIL=20270101T000000Z"
        );
    }

    #[test]
    fn rejects_bad_rules() {
        assert_eq!(parse_weekly_rule("daily:1"), None);
        assert_eq!(parse_weekly_rule("weekly:"), None);
        assert_eq!(parse_weekly_rule("weekly:7"), None);
        assert_eq!(parse_weekly_rule("weekly:a"), None);
        assert_eq!(build_weekly_rrule(&[], Utc::now()), None);
    }
}
