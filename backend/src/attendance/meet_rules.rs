// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 (plan 5.9.3, 5.9.8): the numbers of attendance read from Google
//! Meet, as pure functions of their facts and `now`, so the tests move the
//! clock.
//!
//! - The window of a حلقة: 15 minutes before its scheduled start to 30
//!   minutes after its scheduled end. Every time is cut to it.
//! - A person's stay: the union of her sessions (two devices at once count
//!   once; leaving and coming back adds up; a session with no end counts to
//!   the moment of reading).
//! - The held time: from her start (or the scheduled start) to the أميرة's
//!   last leaving (or, when she is not recognised, the last person's), cut
//!   to the window and never longer than the scheduled length.
//! - The minimum: `stay * 100 >= held * percent` (exactly the share counts);
//!   nothing held, or no stay at all, never counts.
//! - Arrival: on time up to `late_after_minutes` after the later of the
//!   scheduled start and her start, otherwise late.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::rules::Status;

/// Minutes before the scheduled start the window opens.
pub const WINDOW_BEFORE_MINUTES: i64 = 15;
/// Minutes after the scheduled end the window closes.
pub const WINDOW_AFTER_MINUTES: i64 = 30;
/// The first reading: this long after the scheduled end.
pub const FIRST_READING_MINUTES: i64 = 5;
/// The last reading (the window has closed): this long after the end.
pub const LAST_READING_MINUTES: i64 = 35;
/// A free halaqa (no مقرر) asks this share of the held time.
pub const DEFAULT_MIN_PRESENCE_PERCENT: i16 = 50;
/// Google keeps a meeting's record this long after it ended; used when its
/// answer carries no `expireTime`.
pub const RECORDS_KEPT_DAYS: i64 = 30;
/// Google refusing or slow: the reader keeps trying until this long after
/// the scheduled end, then stops (the last try of "no meeting found" is at
/// 24 hours).
pub const GIVE_UP_AFTER_HOURS: i64 = 25;
/// Fix pass 1 (review 3): the wait after the first failed try in a row; it
/// doubles with each further one, up to [`FAILURE_BACKOFF_MAX_MINUTES`].
pub const FAILURE_BACKOFF_FIRST_MINUTES: i64 = 5;
pub const FAILURE_BACKOFF_MAX_MINUTES: i64 = 120;

/// One stay, `[start, end)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interval {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// The session had no end when it was read (counted to the reading).
    #[serde(default)]
    pub open: bool,
}

impl Interval {
    pub fn seconds(&self) -> i64 {
        (self.end - self.start).num_seconds().max(0)
    }
}

/// The window of a حلقة: `(open, close)`.
pub fn window(
    scheduled_at: DateTime<Utc>,
    duration_minutes: i32,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let end = scheduled_end(scheduled_at, duration_minutes);
    (
        scheduled_at - Duration::minutes(WINDOW_BEFORE_MINUTES),
        end + Duration::minutes(WINDOW_AFTER_MINUTES),
    )
}

pub fn scheduled_end(scheduled_at: DateTime<Utc>, duration_minutes: i32) -> DateTime<Utc> {
    scheduled_at + Duration::minutes(i64::from(duration_minutes.max(0)))
}

/// A session as Google gave it, cut to `[open, close]`; a session with no end
/// counts to `read_at` (itself cut). `None` when nothing of it is inside.
pub fn cut(
    start: DateTime<Utc>,
    end: Option<DateTime<Utc>>,
    open: DateTime<Utc>,
    close: DateTime<Utc>,
    read_at: DateTime<Utc>,
) -> Option<Interval> {
    let still_in = end.is_none();
    let end = end.unwrap_or(read_at);
    let s = start.max(open);
    let e = end.min(close);
    (e > s).then_some(Interval {
        start: s,
        end: e,
        open: still_in,
    })
}

/// The intervals merged where they overlap or touch, oldest first.
pub fn merge(intervals: &[Interval]) -> Vec<Interval> {
    let mut v: Vec<Interval> = intervals
        .iter()
        .copied()
        .filter(|i| i.end > i.start)
        .collect();
    v.sort_by_key(|i| (i.start, i.end));
    let mut out: Vec<Interval> = Vec::with_capacity(v.len());
    for i in v {
        match out.last_mut() {
            Some(last) if i.start <= last.end => {
                if i.end > last.end {
                    last.end = i.end;
                    last.open = i.open;
                } else if i.end == last.end {
                    last.open |= i.open;
                }
            }
            _ => out.push(i),
        }
    }
    out
}

/// The time covered by the intervals, overlaps counted once.
pub fn union_seconds(intervals: &[Interval]) -> i64 {
    merge(intervals).iter().map(Interval::seconds).sum()
}

pub fn first_start(intervals: &[Interval]) -> Option<DateTime<Utc>> {
    intervals.iter().map(|i| i.start).min()
}

pub fn last_end(intervals: &[Interval]) -> Option<DateTime<Utc>> {
    intervals.iter().map(|i| i.end).max()
}

/// How long the حلقة was held, in seconds: from `start` (her start, else
/// the scheduled start; a switch to Meet midway moves it to the switch) to
/// `last_leaving` (the أميرة's own, else the last person's), cut to the
/// window and never longer than the scheduled length. 0 when nobody was
/// there.
pub fn held_seconds(
    start: DateTime<Utc>,
    last_leaving: Option<DateTime<Utc>>,
    window: (DateTime<Utc>, DateTime<Utc>),
    duration_minutes: i32,
) -> i64 {
    let Some(end) = last_leaving else { return 0 };
    let s = start.max(window.0);
    let e = end.min(window.1);
    let secs = (e - s).num_seconds().max(0);
    secs.min(i64::from(duration_minutes.max(0)) * 60)
}

/// The share of the held time a student must stay: `stay * 100 >= held *
/// percent`. Nothing held, or no stay at all, never counts (a 0% minimum
/// does not mark someone who was not in the room).
pub fn meets_minimum(stay_seconds: i64, held_seconds: i64, percent: i16) -> bool {
    stay_seconds > 0
        && held_seconds > 0
        && i128::from(stay_seconds) * 100
            >= i128::from(held_seconds) * i128::from(percent.clamp(0, 100))
}

/// The minimum in seconds, for the screen (rounded up, so a stay of exactly
/// this many seconds counts).
pub fn min_seconds(held_seconds: i64, percent: i16) -> i64 {
    let p = i64::from(percent.clamp(0, 100));
    (held_seconds.max(0) * p + 99) / 100
}

/// Present or late: her first joining against `late_after_minutes` after the
/// later of the scheduled start and the أميرة's start (inclusive).
pub fn arrival_status(
    first_joined: DateTime<Utc>,
    scheduled_at: DateTime<Utc>,
    started_at: Option<DateTime<Utc>>,
    late_after_minutes: i32,
) -> Status {
    let reference = started_at.map_or(scheduled_at, |s| s.max(scheduled_at));
    if first_joined <= reference + Duration::minutes(i64::from(late_after_minutes.max(0))) {
        Status::Present
    } else {
        Status::Late
    }
}

/// Where the reader stands after a try (plan 5.9.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Try again at this instant (the state stays "waiting" or "read").
    At(DateTime<Utc>),
    /// Done: the times are final ("read") or Google had nothing ("none").
    Done,
}

/// The tries when Google returns no meeting: end + 5 min, + 35 min, + 2 h,
/// + 24 h; then `none`.
pub fn empty_slots(end: DateTime<Utc>) -> [DateTime<Utc>; 4] {
    [
        end + Duration::minutes(FIRST_READING_MINUTES),
        end + Duration::minutes(LAST_READING_MINUTES),
        end + Duration::hours(2),
        end + Duration::hours(24),
    ]
}

/// After a try that found no meeting (`tries` = how many such tries were
/// made, this one included): the next slot still ahead, or `Done` (→
/// `none`). The n-th try never goes back before the n-th slot, so a try made
/// early (a حلقة ended early on its page) keeps the first slot.
pub fn after_empty(end: DateTime<Utc>, tries: i16, now: DateTime<Utc>) -> Next {
    let slots = empty_slots(end);
    slots
        .iter()
        .skip(usize::try_from(tries.max(1) - 1).unwrap_or(usize::MAX))
        .find(|s| **s > now)
        .map_or(Next::Done, |s| Next::At(*s))
}

/// After a try that found a meeting: the first reading at end + 5 min when
/// this one came earlier (an early end; the sheet may confirm itself only
/// once its scheduled end has passed), then the last at end + 35 min, then
/// `Done`.
pub fn after_found(end: DateTime<Utc>, now: DateTime<Utc>) -> Next {
    let first = end + Duration::minutes(FIRST_READING_MINUTES);
    let last = end + Duration::minutes(LAST_READING_MINUTES);
    if now < first {
        Next::At(first)
    } else if now < last {
        Next::At(last)
    } else {
        Next::Done
    }
}

/// Google refusing or slow, or Afifa's own limiter (`failures` = failed
/// tries in a row, this one included): fix pass 1 (review 3) backs off, 5,
/// 10, 20, 40, 80 minutes, then every 2 hours, never past the give-up
/// instant (one last try there); from the give-up instant on, `Done`.
pub fn after_failure(end: DateTime<Utc>, failures: i16, now: DateTime<Utc>) -> Next {
    let give_up = end + Duration::hours(GIVE_UP_AFTER_HOURS);
    if now >= give_up {
        return Next::Done;
    }
    let doublings = u32::try_from(failures.max(1) - 1).unwrap_or(0).min(16);
    let wait = FAILURE_BACKOFF_FIRST_MINUTES
        .saturating_mul(1_i64 << doublings)
        .min(FAILURE_BACKOFF_MAX_MINUTES);
    Next::At((now + Duration::minutes(wait)).min(give_up))
}

/// A typed name with Arabic letters normalised, for the «ربما» suggestion and
/// for grouping guests (plan 5.9.5): alef forms → ا, taa marbuta → ه, alef
/// maqsura → ي, diacritics and tatweel removed, Latin lower-cased, spaces
/// collapsed.
pub fn normalise_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut space = false;
    for c in name.chars() {
        let c = match c {
            'أ' | 'إ' | 'آ' | 'ٱ' | 'ٲ' | 'ٳ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            'ؤ' => 'و',
            'ئ' => 'ي',
            // tatweel and the harakat (fathatan .. sukun, superscript alef)
            'ـ' | '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}' => continue,
            // bidi marks and zero-width characters
            '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}' => continue,
            c => c,
        };
        if c.is_whitespace() || c == '«' || c == '»' || c == '"' || c == '\'' {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.extend(c.to_lowercase());
    }
    out
}

/// Kinship words a guest types before a name («أم ريم», «أخت سارة»): never
/// matched on their own (normalised).
const KIN_WORDS: [&str; 6] = ["ام", "ابو", "ابن", "بنت", "اخت", "اخو"];

/// Does the typed name fit the student's name (both normalised)? It equals
/// her name or is a whole-word prefix of it (her first name, or first two);
/// or one of its words of three letters or more, not a kinship word, is her
/// first name («أم ريم» fits «ريم سالم الحارثية»); or it is one word of three
/// letters or more equal to one of her names.
pub fn name_fits(typed: &str, student: &str) -> bool {
    let t = normalise_name(typed);
    let s = normalise_name(student);
    if t.chars().count() < 2 || s.is_empty() {
        return false;
    }
    if t == s || s.starts_with(&format!("{t} ")) {
        return true;
    }
    let first = s.split(' ').next().unwrap_or_default();
    let usable = |w: &&str| w.chars().count() >= 3 && !KIN_WORDS.contains(w);
    if t.split(' ').filter(usable).any(|w| w == first) {
        return true;
    }
    !t.contains(' ') && usable(&t.as_str()) && s.split(' ').any(|w| w == t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn iv(a: &str, b: &str) -> Interval {
        Interval {
            start: utc(a),
            end: utc(b),
            open: false,
        }
    }

    const S: &str = "2030-01-06T16:00:00Z";

    #[test]
    fn the_window_is_15_before_and_30_after() {
        let (o, c) = window(utc(S), 60);
        assert_eq!(o, utc("2030-01-06T15:45:00Z"));
        assert_eq!(c, utc("2030-01-06T17:30:00Z"));
    }

    #[test]
    fn cut_to_the_window_and_open_sessions_to_the_reading() {
        let (o, c) = window(utc(S), 60);
        let read = utc("2030-01-06T17:05:00Z");
        // She opened her room 20 minutes ahead: cut at the window's opening.
        let i = cut(
            utc("2030-01-06T15:40:00Z"),
            Some(utc("2030-01-06T16:10:00Z")),
            o,
            c,
            read,
        )
        .unwrap();
        assert_eq!((i.start, i.end), (o, utc("2030-01-06T16:10:00Z")));
        // Still inside at the reading: counted to the reading.
        let i = cut(utc("2030-01-06T16:50:00Z"), None, o, c, read).unwrap();
        assert_eq!(i.end, read);
        assert!(i.open);
        // Wholly outside: nothing.
        assert!(cut(
            utc("2030-01-06T10:00:00Z"),
            Some(utc("2030-01-06T11:00:00Z")),
            o,
            c,
            read
        )
        .is_none());
        assert!(cut(
            utc("2030-01-06T18:00:00Z"),
            None,
            o,
            c,
            utc("2030-01-06T19:00:00Z")
        )
        .is_none());
        // After the window closes an open session stops at the close.
        let i = cut(
            utc("2030-01-06T17:00:00Z"),
            None,
            o,
            c,
            utc("2030-01-06T18:00:00Z"),
        )
        .unwrap();
        assert_eq!(i.end, c);
    }

    #[test]
    fn two_devices_count_once_and_leaving_and_returning_adds_up() {
        // Phone 16:00-16:40 and laptop 16:20-16:50: 50 minutes, not 70.
        let two = [
            iv("2030-01-06T16:00:00Z", "2030-01-06T16:40:00Z"),
            iv("2030-01-06T16:20:00Z", "2030-01-06T16:50:00Z"),
        ];
        assert_eq!(union_seconds(&two), 50 * 60);
        // Left at 16:20, back 16:30-16:50: 40 minutes.
        let back = [
            iv("2030-01-06T16:00:00Z", "2030-01-06T16:20:00Z"),
            iv("2030-01-06T16:30:00Z", "2030-01-06T16:50:00Z"),
        ];
        assert_eq!(union_seconds(&back), 40 * 60);
        assert_eq!(merge(&back).len(), 2);
        // Touching intervals merge.
        let touch = [
            iv("2030-01-06T16:00:00Z", "2030-01-06T16:20:00Z"),
            iv("2030-01-06T16:20:00Z", "2030-01-06T16:30:00Z"),
        ];
        assert_eq!(merge(&touch).len(), 1);
        assert_eq!(union_seconds(&[]), 0);
    }

    #[test]
    fn held_time_is_cut_and_capped() {
        let w = window(utc(S), 60);
        // Started 16:05, left 16:55: 50 minutes.
        assert_eq!(
            held_seconds(
                utc("2030-01-06T16:05:00Z"),
                Some(utc("2030-01-06T16:55:00Z")),
                w,
                60
            ),
            50 * 60
        );
        // Ran over to 17:20: capped at the scheduled 60 minutes.
        assert_eq!(
            held_seconds(utc(S), Some(utc("2030-01-06T17:20:00Z")), w, 60),
            60 * 60
        );
        // Nobody there.
        assert_eq!(held_seconds(utc(S), None, w, 60), 0);
        // Left before the start.
        assert_eq!(
            held_seconds(utc(S), Some(utc("2030-01-06T15:50:00Z")), w, 60),
            0
        );
    }

    #[test]
    fn the_minimum_at_its_edge() {
        // 40 minutes held at 50%: 20 minutes exactly counts, a second less does not.
        assert!(meets_minimum(20 * 60, 40 * 60, 50));
        assert!(!meets_minimum(20 * 60 - 1, 40 * 60, 50));
        assert_eq!(min_seconds(40 * 60, 50), 20 * 60);
        assert_eq!(min_seconds(55 * 60 + 1, 50), 1651);
        // 0%: any stay counts, no stay never does.
        assert!(meets_minimum(1, 3600, 0));
        assert!(!meets_minimum(0, 3600, 0));
        // Nothing held never counts.
        assert!(!meets_minimum(3600, 0, 50));
        assert!(meets_minimum(3600, 3600, 100));
        assert!(!meets_minimum(3599, 3600, 100));
    }

    #[test]
    fn lateness_against_the_later_of_the_two_starts() {
        let s = utc(S);
        // She started at 16:12: a student in at 16:20 is on time (16:22 is the line).
        assert_eq!(
            arrival_status(
                utc("2030-01-06T16:20:00Z"),
                s,
                Some(utc("2030-01-06T16:12:00Z")),
                10
            ),
            Status::Present
        );
        assert_eq!(
            arrival_status(
                utc("2030-01-06T16:22:00Z"),
                s,
                Some(utc("2030-01-06T16:12:00Z")),
                10
            ),
            Status::Present
        );
        assert_eq!(
            arrival_status(
                utc("2030-01-06T16:22:01Z"),
                s,
                Some(utc("2030-01-06T16:12:00Z")),
                10
            ),
            Status::Late
        );
        // Started early: the scheduled start is the later one.
        assert_eq!(
            arrival_status(
                utc("2030-01-06T16:11:00Z"),
                s,
                Some(utc("2030-01-06T15:55:00Z")),
                10
            ),
            Status::Late
        );
        // No start recorded: the scheduled start.
        assert_eq!(
            arrival_status(utc("2030-01-06T16:10:00Z"), s, None, 10),
            Status::Present
        );
        assert_eq!(
            arrival_status(utc("2030-01-06T16:25:00Z"), s, None, 10),
            Status::Late
        );
    }

    #[test]
    fn the_reading_schedule() {
        let end = utc("2030-01-06T17:00:00Z");
        // Nothing found at +5: next at +35, then +2 h, +24 h, then none.
        assert_eq!(
            after_empty(end, 1, utc("2030-01-06T17:05:00Z")),
            Next::At(utc("2030-01-06T17:35:00Z"))
        );
        assert_eq!(
            after_empty(end, 2, utc("2030-01-06T17:35:00Z")),
            Next::At(utc("2030-01-06T19:00:00Z"))
        );
        assert_eq!(
            after_empty(end, 3, utc("2030-01-06T19:00:00Z")),
            Next::At(utc("2030-01-07T17:00:00Z"))
        );
        assert_eq!(after_empty(end, 4, utc("2030-01-07T17:00:00Z")), Next::Done);
        // A late first try skips the slots already past.
        assert_eq!(
            after_empty(end, 1, utc("2030-01-06T20:00:00Z")),
            Next::At(utc("2030-01-07T17:00:00Z"))
        );
        // Ended early on its page and read at once: the first slot still comes.
        assert_eq!(
            after_empty(end, 1, utc("2030-01-06T16:40:00Z")),
            Next::At(utc("2030-01-06T17:05:00Z"))
        );
        assert_eq!(
            after_empty(end, 2, utc("2030-01-06T17:05:00Z")),
            Next::At(utc("2030-01-06T17:35:00Z"))
        );
        assert_eq!(after_empty(end, 5, utc("2030-01-07T17:00:00Z")), Next::Done);
        // Read at an early end: the first reading still comes at +5.
        assert_eq!(
            after_found(end, utc("2030-01-06T16:41:00Z")),
            Next::At(utc("2030-01-06T17:05:00Z"))
        );
        // Found at +5: the last reading at +35; found at +35: done.
        assert_eq!(
            after_found(end, utc("2030-01-06T17:05:00Z")),
            Next::At(utc("2030-01-06T17:35:00Z"))
        );
        assert_eq!(after_found(end, utc("2030-01-06T17:35:00Z")), Next::Done);
        // Refused: backed off 5, 10, 20, 40, 80 minutes, then 2 hours, never
        // past 25 hours; Done from there (fix pass 1, review 3).
        let now = utc("2030-01-06T17:05:00Z");
        let waits: Vec<i64> = (1..=8)
            .map(|n| match after_failure(end, n, now) {
                Next::At(at) => (at - now).num_minutes(),
                Next::Done => -1,
            })
            .collect();
        assert_eq!(waits, vec![5, 10, 20, 40, 80, 120, 120, 120]);
        assert_eq!(
            after_failure(end, 0, now),
            Next::At(utc("2030-01-06T17:10:00Z"))
        );
        assert_eq!(
            after_failure(end, i16::MAX, now),
            Next::At(utc("2030-01-06T19:05:00Z"))
        );
        // One last try at the give-up instant, then Done.
        let give_up = utc("2030-01-07T18:00:00Z");
        assert_eq!(
            after_failure(end, 6, give_up - Duration::minutes(30)),
            Next::At(give_up)
        );
        assert_eq!(after_failure(end, 1, give_up), Next::Done);
        assert_eq!(
            after_failure(end, 1, utc("2030-01-07T19:00:00Z")),
            Next::Done
        );
    }

    #[test]
    fn arabic_names_are_normalised() {
        assert_eq!(normalise_name("  أُمّ   ريم "), "ام ريم");
        assert_eq!(normalise_name("فاطمة"), normalise_name("فاطمه"));
        assert_eq!(normalise_name("ليلى"), normalise_name("ليلي"));
        assert_eq!(normalise_name("إيمان"), normalise_name("ايمان"));
        assert_eq!(normalise_name("آمنة"), normalise_name("امنه"));
        assert_eq!(normalise_name("ســـارة"), normalise_name("سارة"));
        assert_eq!(normalise_name("مَرْيَم"), "مريم");
        assert_eq!(normalise_name("«Fatma A.»"), "fatma a.");
        assert_eq!(normalise_name("\u{200F}ريم"), "ريم");
    }

    #[test]
    fn a_typed_name_fits_a_student() {
        assert!(name_fits("ريم", "ريم سالم الحارثية"));
        assert!(name_fits("ريم سالم", "ريم سالم الحارثيه"));
        assert!(name_fits("فاطمه علي البلوشيه", "فاطمة علي البلوشية"));
        assert!(name_fits("الحارثية", "ريم سالم الحارثية"));
        assert!(!name_fits("ري", "ريم سالم"));
        assert!(
            name_fits("أم ريم", "ريم سالم الحارثية"),
            "the plan's example"
        );
        assert!(
            !name_fits("أم سالم", "ريم سالم الحارثية"),
            "not her first name"
        );
        assert!(!name_fits("أخت", "ريم أخت"), "a kinship word alone");
        assert!(!name_fits("سالمة", "ريم سالم"));
        assert!(!name_fits("", "ريم"));
    }
}
