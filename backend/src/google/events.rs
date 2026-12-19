// SPDX-License-Identifier: AGPL-3.0-or-later
//! Google event bodies built from Afifa data (plan 4.1, 4.6, 4.7), and the
//! hashes the worker uses to skip unchanged patches.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::timezone::parse_tz;

/// Right-to-left mark.
const RLM: char = '\u{200F}';

/// Prefix an RLM when a line of the Arabic block starts with Latin text, so
/// Google Calendar lays it out right to left.
pub fn rtl_line(line: &str) -> String {
    let first_strong = line.chars().find(|c| c.is_alphabetic());
    match first_strong {
        Some(c) if c.is_ascii_alphabetic() => format!("{RLM}{line}"),
        _ => line.to_string(),
    }
}

/// `"{room name} — {session title or حلقة}"`.
pub fn event_summary(room_name: &str, title: Option<&str>) -> String {
    let title = title.map(str::trim).filter(|t| !t.is_empty()).unwrap_or("حلقة");
    format!("{} — {}", room_name.trim(), title)
}

pub struct DescriptionInput<'a> {
    /// AF-030: the series' join link (`/j/xxxx-xxxx`), for a single event
    /// and for the weekly one alike.
    pub join_link: &'a str,
    /// A حضوري series: the place (then its line replaces the sentence).
    pub place_name: Option<&'a str>,
    pub teacher_name: &'a str,
}

/// Plain-text description, Arabic first, the join link on the first line,
/// then the fixed sentence of plan 7.1 (or the place for حضوري). AF-030: the
/// same in every mode (no Meet address, never `conferenceData`), so a switch
/// to Meet changes nothing in the calendar and Google sends no update.
pub fn event_description(input: &DescriptionInput<'_>) -> String {
    let mut ar: Vec<String> = Vec::new();
    let mut en: Vec<String> = Vec::new();
    ar.push(format!("رابط الانضمام في عفيفة: {}", input.join_link));
    en.push(format!("Afifa join link: {}", input.join_link));
    match input.place_name.map(str::trim).filter(|p| !p.is_empty()) {
        Some(place) => {
            ar.push(format!("المكان: {place}"));
            en.push(format!("Place: {place}"));
        }
        None => {
            ar.push(crate::notifications::join_sentence("ar").to_string());
            en.push(crate::notifications::join_sentence("en").to_string());
        }
    }
    let teacher = input.teacher_name.trim();
    if !teacher.is_empty() {
        ar.push(format!("أميرة الحلقات: {teacher}"));
        en.push(format!("Teacher: {teacher}"));
    }
    ar.push("تُعدَّل الحلقات من عفيفة؛ التعديل هنا في التقويم لا يصل إلى عفيفة.".to_string());
    en.push("Change sessions in Afifa; edits made here in the calendar do not reach Afifa.".to_string());

    let mut out: Vec<String> = ar.iter().map(|l| rtl_line(l)).collect();
    out.push("—".to_string());
    out.extend(en);
    out.join("
")
}

/// AF-030: the join link, or the place of a حضوري series; the same in every
/// mode (never "Google Meet").
pub fn event_location(join_link: &str, place_name: Option<&str>) -> String {
    match place_name.map(str::trim).filter(|p| !p.is_empty()) {
        Some(place) => place.to_string(),
        None => join_link.to_string(),
    }
}

/// `{"dateTime": local time with offset, "timeZone": zone}`.
pub fn event_time(at: DateTime<Utc>, tz_name: &str) -> Value {
    let tz = parse_tz(tz_name);
    json!({
        "dateTime": at.with_timezone(&tz).to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        "timeZone": tz_name,
    })
}

pub struct EventSpec<'a> {
    pub summary: String,
    pub description: String,
    pub location: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub tz: &'a str,
    pub recurrence: Option<String>,
    pub private: BTreeMap<String, String>,
}

/// Event body without attendees and without conference data.
pub fn event_body(spec: &EventSpec<'_>) -> Value {
    let mut body = json!({
        "summary": spec.summary,
        "description": spec.description,
        "location": spec.location,
        "start": event_time(spec.start, spec.tz),
        "end": event_time(spec.end, spec.tz),
        "guestsCanSeeOtherGuests": false,
        "guestsCanInviteOthers": false,
        "guestsCanModify": false,
        "reminders": {"useDefault": true},
        "extendedProperties": {"private": spec.private},
    });
    if let Some(rule) = &spec.recurrence {
        body["recurrence"] = json!([rule]);
    }
    body
}

pub fn attendees_json(emails: &[String]) -> Value {
    Value::Array(emails.iter().map(|e| json!({ "email": e })).collect())
}

/// Hex SHA-256 of the parts joined with a separator.
pub fn hash_parts(parts: &[&str]) -> String {
    let mut h = Sha256::new();
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            h.update([0x1f]);
        }
        h.update(p.as_bytes());
    }
    hex(&h.finalize())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hash of the guest list (order-independent).
pub fn attendees_hash(emails: &[String]) -> String {
    let mut sorted: Vec<&str> = emails.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    sorted.dedup();
    hash_parts(&sorted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn summary_uses_default_word_for_untitled_sessions() {
        assert_eq!(event_summary("حلقة الفجر", None), "حلقة الفجر — حلقة");
        assert_eq!(event_summary("حلقة الفجر", Some("  ")), "حلقة الفجر — حلقة");
        assert_eq!(event_summary("حلقة الفجر", Some("مراجعة")), "حلقة الفجر — مراجعة");
    }

    #[test]
    fn description_puts_the_join_link_first_and_never_a_meet_link() {
        let d = event_description(&DescriptionInput {
            join_link: "https://afifa.example/j/k7m2-p9xd",
            place_name: None,
            teacher_name: "مريم",
        });
        let lines: Vec<&str> = d.lines().collect();
        assert!(lines[0].starts_with("رابط الانضمام في عفيفة"));
        assert!(lines[0].ends_with("https://afifa.example/j/k7m2-p9xd"));
        assert_eq!(lines[1], crate::notifications::join_sentence("ar"));
        // AF-019 phase 3 named the teacher; AF-053: «أميرة الحلقات».
        assert!(lines.contains(&"أميرة الحلقات: مريم"));
        assert!(lines.contains(&"Teacher: مريم"));
        let sep = lines.iter().position(|l| *l == "—").unwrap();
        assert!(lines[sep + 1].starts_with("Afifa join link"));
        assert_eq!(lines[sep + 2], crate::notifications::join_sentence("en"));
        assert!(!d.contains("meet.google.com") && !d.contains("Google Meet link"));
        assert_eq!(event_location("https://afifa.example/j/k7m2-p9xd", None), "https://afifa.example/j/k7m2-p9xd");
        // حضوري: the place instead of the sentence, and as the location.
        let d = event_description(&DescriptionInput {
            join_link: "https://afifa.example/j/k7m2-p9xd",
            place_name: Some("قاعة النور"),
            teacher_name: "",
        });
        assert!(d.contains("المكان: قاعة النور") && d.contains("Place: قاعة النور"));
        assert!(!d.contains(crate::notifications::join_sentence("ar")));
        assert_eq!(event_location("https://afifa.example/j/k7m2-p9xd", Some("قاعة النور")), "قاعة النور");
    }

    #[test]
    fn rlm_only_for_latin_starting_lines() {
        assert_eq!(rtl_line("Fajr — حلقة"), "\u{200F}Fajr — حلقة");
        assert_eq!(rtl_line("حلقة"), "حلقة");
        assert_eq!(rtl_line("123 حلقة"), "123 حلقة");
    }

    #[test]
    fn event_time_is_local_with_zone() {
        let at = Utc.with_ymd_and_hms(2027, 1, 4, 15, 0, 0).unwrap();
        let v = event_time(at, "Asia/Muscat");
        assert_eq!(v["dateTime"], "2027-01-04T19:00:00+04:00");
        assert_eq!(v["timeZone"], "Asia/Muscat");
    }

    #[test]
    fn body_hides_guests_from_each_other() {
        let spec = EventSpec {
            summary: "s".into(),
            description: "d".into(),
            location: "l".into(),
            start: Utc::now(),
            end: Utc::now(),
            tz: "Asia/Muscat",
            recurrence: Some("RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20270101T000000Z".into()),
            private: BTreeMap::from([("afifa_unit".to_string(), "group:x".to_string())]),
        };
        let b = event_body(&spec);
        assert_eq!(b["guestsCanSeeOtherGuests"], false);
        assert_eq!(b["guestsCanInviteOthers"], false);
        assert_eq!(b["guestsCanModify"], false);
        assert_eq!(b["extendedProperties"]["private"]["afifa_unit"], "group:x");
        assert_eq!(b["recurrence"][0], "RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20270101T000000Z");
        assert!(b.get("attendees").is_none());
    }

    #[test]
    fn hashes_are_stable_and_order_independent_for_guests() {
        let a = vec!["b@x.org".to_string(), "a@x.org".to_string()];
        let b = vec!["a@x.org".to_string(), "b@x.org".to_string()];
        assert_eq!(attendees_hash(&a), attendees_hash(&b));
        assert_ne!(hash_parts(&["a", "bc"]), hash_parts(&["ab", "c"]));
    }

    /// AF-053: the Calendar event's title and description say «الحلقات» /
    /// «الحلقة», never «سلسلة / سلاسل» or «حصة / حصص».
    #[test]
    fn af053_event_text_has_no_series_or_hissa() {
        use crate::notifications::af053_banned_word;
        assert_eq!(event_summary("حلقات الفجر", None), "حلقات الفجر — حلقة");
        let mut texts = vec![
            event_summary("حلقات الفجر", None),
            event_summary("حلقات الفجر", Some("مراجعة")),
        ];
        for place in [None, Some("قاعة النور")] {
            for teacher in ["", "مريم"] {
                texts.push(event_description(&DescriptionInput {
                    join_link: "https://afifa.example/j/k7m2-p9xd",
                    place_name: place,
                    teacher_name: teacher,
                }));
            }
        }
        for text in &texts {
            assert_eq!(af053_banned_word(text), None, "{text}");
        }
        let src = include_str!("events.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        for line in code.lines().filter(|l| !l.trim_start().starts_with("//")) {
            assert_eq!(af053_banned_word(line), None, "{line}");
        }
    }
}
