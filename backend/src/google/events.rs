// SPDX-License-Identifier: AGPL-3.0-or-later
//! Google event bodies built from Afifa data (plan 4.1, 4.6, 4.7), and the
//! hashes the worker uses to skip unchanged patches.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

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

/// `"{room name} — {session title or حصة}"`.
pub fn event_summary(room_name: &str, title: Option<&str>) -> String {
    let title = title.map(str::trim).filter(|t| !t.is_empty()).unwrap_or("حلقة");
    format!("{} — {}", room_name.trim(), title)
}

pub struct DescriptionInput<'a> {
    /// Session page for a single event, halaqah page for a series.
    pub afifa_link: &'a str,
    pub is_series: bool,
    pub meet_url: Option<&'a str>,
    pub teacher_name: &'a str,
}

/// Plain-text description, Arabic first, Afifa link on the first line.
pub fn event_description(input: &DescriptionInput<'_>) -> String {
    let mut ar: Vec<String> = Vec::new();
    let mut en: Vec<String> = Vec::new();
    if input.is_series {
        ar.push(format!(
            "رابط سلسلة الحلقات في عفيفة (ادخل منه إلى الحلقة ليُسجَّل حضورك): {}",
            input.afifa_link
        ));
        en.push(format!(
            "Afifa halaqah page (join from here to record attendance): {}",
            input.afifa_link
        ));
    } else {
        ar.push(format!(
            "رابط الحلقة في عفيفة (يسجّل حضورك): {}",
            input.afifa_link
        ));
        en.push(format!(
            "Afifa session link (records attendance): {}",
            input.afifa_link
        ));
    }
    if let Some(meet) = input.meet_url {
        ar.push(format!("رابط Google Meet: {meet}"));
        en.push(format!("Google Meet link: {meet}"));
    }
    let teacher = input.teacher_name.trim();
    if !teacher.is_empty() {
        ar.push(format!("أميرة سلسلة الحلقات: {teacher}"));
        en.push(format!("Teacher: {teacher}"));
    }
    ar.push("تُعدَّل الحلقات من عفيفة؛ التعديل هنا في التقويم لا يصل إلى عفيفة.".to_string());
    en.push("Change sessions in Afifa; edits made here in the calendar do not reach Afifa.".to_string());

    let mut out: Vec<String> = ar.iter().map(|l| rtl_line(l)).collect();
    out.push("—".to_string());
    out.extend(en);
    out.join("\n")
}

/// `Google Meet` for Meet sessions, the Afifa link otherwise.
pub fn event_location(is_meet: bool, afifa_link: &str) -> String {
    if is_meet {
        "Google Meet".to_string()
    } else {
        afifa_link.to_string()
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

/// `conferenceData.createRequest` for a new Google Meet link.
pub fn meet_create_request(request_id: &str) -> Value {
    json!({
        "createRequest": {
            "requestId": request_id,
            "conferenceSolutionKey": {"type": "hangoutsMeet"},
        }
    })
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

/// Meet `requestId`: derived from the job id (plan 4.5) plus the unit and the
/// attempt, so a retried job sends a new id after a failed creation.
pub fn meet_request_id(job_id: Uuid, unit_key: &str, attempt: i32) -> String {
    let full = hash_parts(&[&job_id.to_string(), unit_key, &attempt.to_string()]);
    full[..32].to_string()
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
    fn description_puts_afifa_link_first_and_arabic_before_english() {
        let d = event_description(&DescriptionInput {
            afifa_link: "https://afifa.example/sessions/1",
            is_series: false,
            meet_url: Some("https://meet.google.com/abc-defg-hij"),
            teacher_name: "مريم",
        });
        let lines: Vec<&str> = d.lines().collect();
        assert!(lines[0].starts_with("رابط الحلقة في عفيفة"));
        // AF-019 phase 3: the teacher is «أميرة الحلقة».
        assert!(lines.contains(&"أميرة سلسلة الحلقات: مريم"));
        assert!(lines.contains(&"Teacher: مريم"));
        assert!(lines[0].ends_with("https://afifa.example/sessions/1"));
        assert!(lines[1].contains("https://meet.google.com/abc-defg-hij"));
        let sep = lines.iter().position(|l| *l == "—").unwrap();
        assert!(lines[sep + 1].starts_with("Afifa session link"));
    }

    #[test]
    fn rlm_only_for_latin_starting_lines() {
        assert_eq!(rtl_line("Fajr — حصة"), "\u{200F}Fajr — حصة");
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

    #[test]
    fn meet_request_id_changes_per_attempt_and_is_stable_per_attempt() {
        let job = Uuid::new_v4();
        assert_eq!(meet_request_id(job, "group:1", 0), meet_request_id(job, "group:1", 0));
        assert_ne!(meet_request_id(job, "group:1", 0), meet_request_id(job, "group:1", 1));
        assert_ne!(meet_request_id(job, "group:1", 0), meet_request_id(job, "group:2", 0));
        assert_eq!(meet_request_id(job, "group:1", 0).len(), 32);
    }
}
