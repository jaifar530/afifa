// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase D: the attendance rules as pure functions of their facts and
//! `now` (build note B5), so the tests can move the clock.
//!
//! Study section 12: D27 (four statuses), D28 (taken = confirmed; due from
//! the scheduled end), D29-D31 (the proposal per kind of حلقة), D32 (the
//! reminder to the أميرة), D33 (the notice to her مشرفة on the day after),
//! D34 (who edits, the window), D36 (what a certificate counts).

use chrono::{DateTime, Duration, NaiveDate, Utc};
use chrono_tz::Tz;
use serde::Serialize;

use crate::courses::schedule::local_instant;

/// D27: a decided row. `None` in the database (and in the API) is undecided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// حاضرة
    Present,
    /// متأخرة: counts as attended.
    Late,
    /// غائبة بعذر: left out of the shares.
    Excused,
    /// غائبة
    Absent,
}

impl Status {
    pub const ALL: [Status; 4] = [Status::Present, Status::Late, Status::Excused, Status::Absent];

    pub fn as_str(self) -> &'static str {
        match self {
            Status::Present => "present",
            Status::Late => "late",
            Status::Excused => "excused",
            Status::Absent => "absent",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|v| v.as_str() == s)
    }

    /// Present and late are attended (`session_attendance.attended`).
    pub fn attended(self) -> bool {
        matches!(self, Status::Present | Status::Late)
    }

    /// Counted in an attendance share (D36): everything but an excused absence.
    pub fn counted(self) -> bool {
        !matches!(self, Status::Excused)
    }
}

/// The three kinds of حلقة (study 12.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetKind {
    /// The live room inside Afifa: join times are known.
    Live,
    /// Google Meet: only the openings of the join link are known (the first
    /// one is her arrival).
    Meet,
    /// حضوري: nothing is known.
    InPerson,
}

impl SheetKind {
    pub fn key(self) -> &'static str {
        match self {
            SheetKind::Live => "live",
            SheetKind::Meet => "meet",
            SheetKind::InPerson => "in_person",
        }
    }

    /// AF-030: the mode of the join link this kind of sheet is held in
    /// (`join_link_hits.mode`).
    pub fn join_mode(self) -> crate::join_link::Mode {
        match self {
            SheetKind::Live => crate::join_link::Mode::Livekit,
            SheetKind::Meet => crate::join_link::Mode::GoogleMeet,
            SheetKind::InPerson => crate::join_link::Mode::InPerson,
        }
    }
}

/// D29-D31, AF-030 (plan 6.2): what the sheet proposes for an undecided
/// row. Live and Meet follow one rule on her arrival (`joined_at`: entering
/// the room, or the first opening of the link on a Meet حلقة): up to
/// `late_after_minutes` after the scheduled start (inclusive) → present,
/// later → late, never → absent. An arrival before the start (the window
/// opens early) is on time. A حلقة switched midway has one arrival, the
/// earliest whichever way it came (both writers keep the first one).
/// حضوري: nothing. A proposal is never stored and never counts as taken
/// (D28).
pub fn proposal(
    kind: SheetKind,
    scheduled_at: DateTime<Utc>,
    late_after_minutes: i32,
    joined_at: Option<DateTime<Utc>>,
) -> Option<Status> {
    match kind {
        SheetKind::Live | SheetKind::Meet => Some(match joined_at {
            None => Status::Absent,
            Some(j) if j <= scheduled_at + Duration::minutes(i64::from(late_after_minutes.max(0))) => Status::Present,
            Some(_) => Status::Late,
        }),
        SheetKind::InPerson => None,
    }
}

/// D28: attendance is due from the scheduled end (start + duration).
pub fn due_at(scheduled_at: DateTime<Utc>, duration_minutes: i32) -> DateTime<Utc> {
    scheduled_at + Duration::minutes(i64::from(duration_minutes.max(0)))
}

/// D32: the one e-mail to the أميرة, `after_minutes` after the scheduled end.
pub fn reminder_at(scheduled_at: DateTime<Utc>, duration_minutes: i32, after_minutes: i32) -> DateTime<Utc> {
    due_at(scheduled_at, duration_minutes) + Duration::minutes(i64::from(after_minutes.max(0)))
}

/// The calendar day of an instant in the course zone.
pub fn local_date(tz: Tz, at: DateTime<Utc>) -> NaiveDate {
    at.with_timezone(&tz).date_naive()
}

/// D33: the notice to the مشرفة goes at `hour`:00 (course zone) on the
/// calendar day after the حلقة's **date** (not after its end: a حلقة at 23:30
/// that ends after midnight is still told the next morning).
pub fn notice_at(tz: Tz, scheduled_at: DateTime<Utc>, hour: i16) -> DateTime<Utc> {
    let next = local_date(tz, scheduled_at) + Duration::days(1);
    local_instant(tz, next, hour.clamp(0, 23) * 60)
}

/// D35: "confirmed on the day" means before the notice moment; at or after
/// it the حلقة was confirmed late (it had entered its second day open).
pub fn confirmed_on_time(confirmed_at: DateTime<Utc>, notice_at: DateTime<Utc>) -> bool {
    confirmed_at < notice_at
}

/// D34: the أميرة corrects her confirmed sheet through the `edit_days`-th
/// calendar day after the day she confirmed it (course zone): confirmed on
/// day C, corrections are allowed through day C+7 and refused from C+8.
pub fn edit_until(tz: Tz, confirmed_at: DateTime<Utc>, edit_days: i32) -> DateTime<Utc> {
    let last = local_date(tz, confirmed_at) + Duration::days(i64::from(edit_days.max(0)));
    local_instant(tz, last + Duration::days(1), 0)
}

/// The values of the مقرر a حلقة belongs to (study 12.4).
#[derive(Clone, Copy, Debug)]
pub struct CourseRules {
    pub tz: Tz,
    pub late_after_minutes: i32,
    pub reminder_after_minutes: i32,
    pub notice_hour: i16,
    pub edit_days: i32,
    pub certificate_percent: i16,
    pub archived: bool,
    /// Midnight after the last teaching day.
    pub teaching_end: DateTime<Utc>,
}

impl CourseRules {
    pub fn from_course(c: &crate::courses::Course) -> CourseRules {
        CourseRules {
            tz: c.tz(),
            late_after_minutes: c.late_after_minutes,
            reminder_after_minutes: c.attendance_reminder_after_minutes,
            notice_hour: c.attendance_notice_hour,
            edit_days: c.teacher_attendance_edit_days,
            certificate_percent: c.attendance_certificate_percent,
            archived: c.archived_at.is_some(),
            teaching_end: c.teaching_end_instant(),
        }
    }
}

/// Free rooms (no مقرر) keep today's lateness line.
pub const DEFAULT_LATE_AFTER_MINUTES: i32 = 10;

/// D34 "a finished مقرر is read-only", made workable: an archived مقرر is
/// read-only; a finished one keeps its **open** sheets takeable (the last
/// week ends at midnight, and a certificate waits for every sheet), and its
/// resolved sheets close `edit_days` days after the last teaching day.
pub fn sheet_locked(course: Option<&CourseRules>, resolved: bool, now: DateTime<Utc>) -> bool {
    let Some(c) = course else { return false };
    if c.archived {
        return true;
    }
    resolved && now >= c.teaching_end + Duration::days(i64::from(c.edit_days.max(0)))
}

/// Who is writing a sheet, from her relation to the حلقة's series.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editor {
    /// The admin.
    Admin,
    /// The series' own أميرة (also a مشرفة who teaches it herself).
    Owner,
    /// The مشرفة of the series' أميرة (behind `supervisor_edit_attendance`).
    Supervisor,
}

pub const CODE_READ_ONLY: &str = "attendance_read_only";
pub const CODE_WINDOW_CLOSED: &str = "attendance_edit_window_closed";

/// D34: the refusal code for this editor, or `None`. Before the sheet is
/// resolved, everyone who may edit it may; after, the أميرة only inside her
/// window (a free room has none), her مشرفة and the admin at any time.
pub fn edit_refusal(
    editor: Editor,
    course: Option<&CourseRules>,
    confirmed_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<&'static str> {
    if sheet_locked(course, confirmed_at.is_some(), now) {
        return Some(CODE_READ_ONLY);
    }
    match (editor, confirmed_at, course) {
        (Editor::Admin | Editor::Supervisor, _, _) => None,
        (Editor::Owner, None, _) | (Editor::Owner, Some(_), None) => None,
        (Editor::Owner, Some(at), Some(c)) => {
            if now < edit_until(c.tz, at, c.edit_days) {
                None
            } else {
                Some(CODE_WINDOW_CLOSED)
            }
        }
    }
}

/// D35: the current run of unexcused absences, newest first (an excused
/// absence or a presence ends it).
pub fn unexcused_streak(newest_first: &[Status]) -> usize {
    newest_first.iter().take_while(|s| **s == Status::Absent).count()
}

/// D35 "students with 3 unexcused absences in a row".
pub const ABSENCE_STREAK: usize = 3;

/// D36: (attended, counted) over the decided rows of confirmed حلقات.
pub fn share(statuses: &[Status]) -> (u32, u32) {
    statuses.iter().fold((0, 0), |(a, c), s| {
        (a + u32::from(s.attended()), c + u32::from(s.counted()))
    })
}

/// D36: is the share at least `percent`? Nothing counted is not enough.
pub fn meets_share(attended: u32, counted: u32, percent: i16) -> bool {
    counted > 0 && u64::from(attended) * 100 >= u64::from(counted) * u64::from(percent.clamp(0, 100) as u16)
}

/// The share as a whole percent, rounded down (`None` when nothing counted).
pub fn percent(attended: u32, counted: u32) -> Option<u32> {
    (counted > 0).then(|| attended * 100 / counted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    const MUSCAT: Tz = chrono_tz::Asia::Muscat;

    fn rules() -> CourseRules {
        CourseRules {
            tz: MUSCAT,
            late_after_minutes: 10,
            reminder_after_minutes: 60,
            notice_hour: 8,
            edit_days: 7,
            certificate_percent: 75,
            archived: false,
            teaching_end: utc("2030-06-01T20:00:00Z"),
        }
    }

    #[test]
    fn statuses_round_trip_and_count() {
        for s in Status::ALL {
            assert_eq!(Status::parse(s.as_str()), Some(s));
        }
        assert_eq!(Status::parse("attended"), None);
        assert!(Status::Present.attended() && Status::Late.attended());
        assert!(!Status::Excused.attended() && !Status::Absent.attended());
        assert!(!Status::Excused.counted() && Status::Absent.counted());
    }

    #[test]
    fn live_proposal_has_its_line_at_ten_minutes() {
        let start = utc("2030-01-06T16:00:00Z");
        let p = |j: Option<&str>| proposal(SheetKind::Live, start, 10, j.map(utc));
        assert_eq!(p(Some("2030-01-06T15:55:00Z")), Some(Status::Present), "early");
        assert_eq!(p(Some("2030-01-06T16:10:00Z")), Some(Status::Present), "exactly 10 minutes");
        assert_eq!(p(Some("2030-01-06T16:10:01Z")), Some(Status::Late), "a second after");
        assert_eq!(p(None), Some(Status::Absent), "never joined");
        // The line is a value of the مقرر.
        assert_eq!(
            proposal(SheetKind::Live, start, 0, Some(utc("2030-01-06T16:00:01Z"))),
            Some(Status::Late)
        );
    }

    #[test]
    fn meet_proposal_follows_the_late_limit_and_in_person_is_undecided() {
        // AF-030 (plan 6.2): the first opening up to the limit → present.
        let start = utc("2030-01-06T16:00:00Z");
        let p = |j: Option<&str>| proposal(SheetKind::Meet, start, 10, j.map(utc));
        assert_eq!(p(Some("2030-01-06T15:46:00Z")), Some(Status::Present), "opened before the start");
        assert_eq!(p(Some("2030-01-06T16:10:00Z")), Some(Status::Present), "exactly 10 minutes");
        assert_eq!(p(Some("2030-01-06T16:10:01Z")), Some(Status::Late), "a second after");
        assert_eq!(p(None), Some(Status::Absent), "never opened");
        // An opening an hour late is late, not present.
        assert_eq!(
            proposal(SheetKind::Meet, start, 10, Some(start + Duration::hours(1))),
            Some(Status::Late)
        );
        // The limit is the مقرر's value.
        assert_eq!(proposal(SheetKind::Meet, start, 25, Some(utc("2030-01-06T16:25:00Z"))), Some(Status::Present));
        assert_eq!(proposal(SheetKind::InPerson, start, 10, Some(start)), None);
    }

    #[test]
    fn due_reminder_and_notice_instants() {
        // Sunday 2030-01-06 20:00 Muscat = 16:00 UTC, 60 minutes.
        let start = utc("2030-01-06T16:00:00Z");
        assert_eq!(due_at(start, 60), utc("2030-01-06T17:00:00Z"));
        assert_eq!(reminder_at(start, 60, 60), utc("2030-01-06T18:00:00Z"));
        // The next day at 08:00 Muscat = 04:00 UTC.
        assert_eq!(notice_at(MUSCAT, start, 8), utc("2030-01-07T04:00:00Z"));
    }

    #[test]
    fn a_halqa_at_23_30_is_told_the_morning_after_its_date() {
        // Monday 2030-01-07 23:30 Muscat = 19:30 UTC; ends 00:30 Tuesday.
        let start = utc("2030-01-07T19:30:00Z");
        assert_eq!(due_at(start, 60), utc("2030-01-07T20:30:00Z"));
        assert_eq!(local_date(MUSCAT, due_at(start, 60)), NaiveDate::from_ymd_opt(2030, 1, 8).unwrap());
        // Counted from the date (Monday), not from the end (Tuesday): Tuesday 08:00.
        assert_eq!(notice_at(MUSCAT, start, 8), utc("2030-01-08T04:00:00Z"));
        // The reminder still comes an hour after the end, before the notice.
        assert_eq!(reminder_at(start, 60, 60), utc("2030-01-07T21:30:00Z"));
    }

    #[test]
    fn saturday_and_sunday_across_the_week_boundary() {
        // Saturday 2030-01-12 20:00 Muscat: the notice is Sunday 08:00, the
        // first day of the Omani week.
        let sat = utc("2030-01-12T16:00:00Z");
        assert_eq!(sat.with_timezone(&MUSCAT).format("%a").to_string(), "Sat");
        let n = notice_at(MUSCAT, sat, 8);
        assert_eq!(n, utc("2030-01-13T04:00:00Z"));
        assert_eq!(n.with_timezone(&MUSCAT).format("%a %H:%M").to_string(), "Sun 08:00");
        // Riyadh is an hour behind: the same wall clock is an hour later in UTC.
        let riyadh: Tz = chrono_tz::Asia::Riyadh;
        assert_eq!(notice_at(riyadh, utc("2030-01-12T17:00:00Z"), 8), utc("2030-01-13T05:00:00Z"));
    }

    #[test]
    fn on_time_is_before_the_notice() {
        let n = utc("2030-01-07T04:00:00Z");
        assert!(confirmed_on_time(n - Duration::seconds(1), n));
        assert!(!confirmed_on_time(n, n));
    }

    #[test]
    fn the_window_is_day_7_ok_day_8_refused() {
        let c = rules();
        // Confirmed Sunday 2030-01-06 21:30 Muscat (17:30 UTC).
        let confirmed = utc("2030-01-06T17:30:00Z");
        let until = edit_until(MUSCAT, confirmed, 7);
        // Day 7 = Sunday 2030-01-13, all of it (Muscat); day 8 from 20:00 UTC on the 13th.
        assert_eq!(until, utc("2030-01-13T20:00:00Z"));
        let day7_late = utc("2030-01-13T19:59:00Z");
        let day8 = utc("2030-01-13T20:00:00Z");
        assert_eq!(edit_refusal(Editor::Owner, Some(&c), Some(confirmed), day7_late), None);
        assert_eq!(edit_refusal(Editor::Owner, Some(&c), Some(confirmed), day8), Some(CODE_WINDOW_CLOSED));
        // Her مشرفة and the admin: any time.
        assert_eq!(edit_refusal(Editor::Supervisor, Some(&c), Some(confirmed), day8 + Duration::days(30)), None);
        assert_eq!(edit_refusal(Editor::Admin, Some(&c), Some(confirmed), day8), None);
        // Before confirmation she always may; a free room has no window.
        assert_eq!(edit_refusal(Editor::Owner, Some(&c), None, day8 + Duration::days(60)), None);
        assert_eq!(edit_refusal(Editor::Owner, None, Some(confirmed), day8 + Duration::days(60)), None);
    }

    #[test]
    fn locked_when_archived_or_resolved_after_the_last_week() {
        let mut c = rules();
        let end = c.teaching_end;
        // Open sheets of a finished مقرر stay takeable.
        assert!(!sheet_locked(Some(&c), false, end + Duration::days(40)));
        // Resolved ones close edit_days after the last teaching day.
        assert!(!sheet_locked(Some(&c), true, end + Duration::days(7) - Duration::seconds(1)));
        assert!(sheet_locked(Some(&c), true, end + Duration::days(7)));
        assert_eq!(
            edit_refusal(Editor::Admin, Some(&c), Some(end), end + Duration::days(8)),
            Some(CODE_READ_ONLY)
        );
        c.archived = true;
        assert!(sheet_locked(Some(&c), false, end - Duration::days(30)));
        assert!(!sheet_locked(None, true, end + Duration::days(400)));
    }

    #[test]
    fn streaks_and_shares() {
        use Status::*;
        assert_eq!(unexcused_streak(&[Absent, Absent, Absent, Present]), 3);
        assert_eq!(unexcused_streak(&[Absent, Excused, Absent, Absent]), 1);
        assert_eq!(unexcused_streak(&[Late, Absent, Absent, Absent]), 0);
        assert_eq!(unexcused_streak(&[]), 0);
        // 3 present, 1 late, 1 excused (left out), 1 absent: 4 of 5.
        let (a, n) = share(&[Present, Present, Present, Late, Excused, Absent]);
        assert_eq!((a, n), (4, 5));
        assert_eq!(percent(a, n), Some(80));
        assert!(meets_share(a, n, 75));
        assert!(meets_share(3, 4, 75), "exactly 75%");
        assert!(!meets_share(2, 3, 75));
        assert!(!meets_share(0, 0, 0), "nothing counted");
        assert_eq!(percent(0, 0), None);
    }

    #[test]
    fn local_dates_use_the_course_zone() {
        // 21:00 UTC on the 6th is already the 7th in Muscat.
        let at = Utc.with_ymd_and_hms(2030, 1, 6, 21, 0, 0).unwrap();
        assert_eq!(local_date(MUSCAT, at), NaiveDate::from_ymd_opt(2030, 1, 7).unwrap());
    }
}
