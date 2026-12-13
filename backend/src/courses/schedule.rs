// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024: the weeks of a series (study 4.2 "Weekly rule", D3, D4).
//!
//! A course series has one weekly slot: a weekday (0 = Monday … 6 = Sunday,
//! as `schedules.day_of_week`), a start minute and a duration, all read as
//! wall-clock time in the course zone. [`generate`] lists every week from the
//! first teaching day to the last on that weekday, skipping the break ranges,
//! numbered 1..N. A local time that does not exist (a daylight-saving gap)
//! takes the next valid instant; an ambiguous one the earlier.
//!
//! [`plan_sync`] compares the wanted weeks with the series' future حلقات
//! (after a change of the course's dates or breaks, or of the slot) and says
//! which to keep (with their new week number), which to cancel and which to
//! add. Past حلقات are never part of it. Pure: `now` is a parameter.

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use uuid::Uuid;

/// The weekly slot of a series.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    /// 0 = Monday … 6 = Sunday.
    pub weekday: i16,
    /// Minutes after local midnight, 0..1440.
    pub start_minute: i16,
    pub duration_minutes: i32,
}

impl Slot {
    pub fn is_valid(&self) -> bool {
        (0..=6).contains(&self.weekday)
            && (0..1440).contains(&self.start_minute)
            && (10..=300).contains(&self.duration_minutes)
    }
}

/// A date range without حلقات (inclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BreakRange {
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
}

impl BreakRange {
    pub fn contains(&self, d: NaiveDate) -> bool {
        self.starts_on <= d && d <= self.ends_on
    }
}

/// One generated week of a series.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Week {
    /// 1..N in date order, breaks skipped.
    pub sequence_no: i32,
    /// The حلقة's date in the course zone.
    pub local_date: NaiveDate,
    pub starts_at: DateTime<Utc>,
}

/// The UTC instant of `date` at `minute` in `tz`. A local time inside a gap
/// (it does not exist) takes the first valid minute after it; an ambiguous
/// one (it exists twice) the earlier instant.
pub fn local_instant(tz: Tz, date: NaiveDate, minute: i16) -> DateTime<Utc> {
    let time = NaiveTime::from_hms_opt((minute / 60) as u32, (minute % 60) as u32, 0)
        .unwrap_or(NaiveTime::MIN);
    let mut naive = NaiveDateTime::new(date, time);
    // A gap is at most a few hours; step a minute at a time to its end.
    for _ in 0..(24 * 60) {
        let mapped = tz.from_local_datetime(&naive);
        if let Some(dt) = mapped.earliest() {
            return dt.with_timezone(&Utc);
        }
        naive += Duration::minutes(1);
    }
    // Unreachable for real zones; fall back to reading it as UTC.
    Utc.from_utc_datetime(&NaiveDateTime::new(date, time))
}

/// The first date on or after `from` that falls on `weekday` (0 = Monday).
pub fn first_on_weekday(from: NaiveDate, weekday: i16) -> NaiveDate {
    let have = from.weekday().num_days_from_monday() as i64;
    let want = weekday.clamp(0, 6) as i64;
    from + Duration::days((want - have).rem_euclid(7))
}

/// Every week of the series from `starts_on` to `ends_on` (inclusive) on the
/// slot's weekday, skipping dates inside a break, numbered 1..N.
pub fn generate(
    tz: Tz,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    breaks: &[BreakRange],
    slot: Slot,
) -> Vec<Week> {
    let mut out = Vec::new();
    if ends_on < starts_on {
        return out;
    }
    let mut date = first_on_weekday(starts_on, slot.weekday);
    let mut n = 0;
    while date <= ends_on {
        if !breaks.iter().any(|b| b.contains(date)) {
            n += 1;
            out.push(Week {
                sequence_no: n,
                local_date: date,
                starts_at: local_instant(tz, date, slot.start_minute),
            });
        }
        date += Duration::days(7);
    }
    out
}

/// The weeks still to come: those that start after `now`. A series created
/// after teaching began gets only these (decision recorded in the report:
/// a week in the past is never generated, since attendance would be due for
/// it at once).
pub fn future_weeks(weeks: &[Week], now: DateTime<Utc>) -> Vec<Week> {
    weeks.iter().copied().filter(|w| w.starts_at > now).collect()
}

/// A future, not cancelled حلقة of a series as stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Existing {
    pub id: Uuid,
    pub scheduled_at: DateTime<Utc>,
    pub sequence_no: Option<i32>,
}

/// What to do with a series' future حلقات.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncPlan {
    /// Kept, with the week they now stand for. When the slot changed the
    /// caller moves them to `week.starts_at`.
    pub keep: Vec<(Uuid, Week)>,
    /// To cancel (no week of the new calendar for them).
    pub cancel: Vec<Uuid>,
    /// Weeks with no حلقة yet.
    pub add: Vec<Week>,
}

impl SyncPlan {
    /// Kept حلقات whose time or number changes.
    pub fn changed_keeps(&self, existing: &[Existing], move_kept: bool) -> usize {
        self.keep
            .iter()
            .filter(|(id, w)| {
                existing.iter().any(|e| {
                    e.id == *id
                        && (e.sequence_no != Some(w.sequence_no) || (move_kept && e.scheduled_at != w.starts_at))
                })
            })
            .count()
    }

    pub fn is_noop(&self, existing: &[Existing], move_kept: bool) -> bool {
        self.cancel.is_empty() && self.add.is_empty() && self.changed_keeps(existing, move_kept) == 0
    }
}

/// The Monday that starts the week of `d` (the matching key between a stored
/// حلقة and a wanted week).
fn week_key(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

/// Compares the wanted weeks (`weeks`: the full new calendar) with the
/// series' stored future حلقات (`existing`: not cancelled, starting after
/// `now`). Each stored حلقة is matched to the wanted week of its calendar
/// week (so one moved inside its week by a request stays); unmatched stored
/// ones are cancelled; unmatched future weeks are added. Past weeks are never
/// added and past حلقات never appear here.
pub fn plan_sync(tz: Tz, weeks: &[Week], existing: &[Existing], now: DateTime<Utc>) -> SyncPlan {
    let wanted = future_weeks(weeks, now);
    let mut taken = vec![false; wanted.len()];
    let mut plan = SyncPlan::default();
    let mut sorted: Vec<Existing> = existing.iter().copied().filter(|e| e.scheduled_at > now).collect();
    sorted.sort_by_key(|e| e.scheduled_at);
    for e in sorted {
        let key = week_key(e.scheduled_at.with_timezone(&tz).date_naive());
        let hit = wanted
            .iter()
            .enumerate()
            .position(|(i, w)| !taken[i] && week_key(w.local_date) == key);
        match hit {
            Some(i) => {
                taken[i] = true;
                plan.keep.push((e.id, wanted[i]));
            }
            None => plan.cancel.push(e.id),
        }
    }
    for (i, w) in wanted.iter().enumerate() {
        if !taken[i] {
            plan.add.push(*w);
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    const MUSCAT: Tz = chrono_tz::Asia::Muscat;
    const RIYADH: Tz = chrono_tz::Asia::Riyadh;

    fn slot(weekday: i16, start_minute: i16) -> Slot {
        Slot { weekday, start_minute, duration_minutes: 60 }
    }

    /// 2027-01-03 is a Sunday (weekday 6); teaching 2027-01-03 .. 2027-01-31.
    #[test]
    fn sunday_evening_every_week_in_muscat() {
        let weeks = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 31), &[], slot(6, 20 * 60));
        let starts: Vec<_> = weeks.iter().map(|w| w.starts_at).collect();
        assert_eq!(
            starts,
            vec![
                utc("2027-01-03T16:00:00Z"),
                utc("2027-01-10T16:00:00Z"),
                utc("2027-01-17T16:00:00Z"),
                utc("2027-01-24T16:00:00Z"),
                utc("2027-01-31T16:00:00Z"),
            ]
        );
        assert_eq!(weeks.iter().map(|w| w.sequence_no).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
    }

    /// A 23:30 slot stays on its local date; in UTC it is 19:30 the same day.
    /// A 00:15 slot on Monday is 20:15 UTC on the Sunday before.
    #[test]
    fn around_midnight() {
        let late = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 10), &[], slot(6, 23 * 60 + 30));
        assert_eq!(late[0].local_date, d(2027, 1, 3));
        assert_eq!(late[0].starts_at, utc("2027-01-03T19:30:00Z"));
        let early = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 12), &[], slot(0, 15));
        assert_eq!(early.len(), 2);
        assert_eq!(early[0].local_date, d(2027, 1, 4));
        assert_eq!(early[0].starts_at, utc("2027-01-03T20:15:00Z"));
        assert_eq!(early[1].starts_at, utc("2027-01-10T20:15:00Z"));
    }

    /// A slot on the first and on the last teaching day is generated; a day
    /// after the last is not.
    #[test]
    fn week_boundaries() {
        // 2027-01-06 is a Wednesday (2); 2027-01-27 too.
        let weeks = generate(MUSCAT, d(2027, 1, 6), d(2027, 1, 27), &[], slot(2, 18 * 60));
        assert_eq!(weeks.first().unwrap().local_date, d(2027, 1, 6));
        assert_eq!(weeks.last().unwrap().local_date, d(2027, 1, 27));
        assert_eq!(weeks.len(), 4);
        // Thursday slot: the first is the next day, the last teaching day
        // (a Wednesday) has none.
        let thu = generate(MUSCAT, d(2027, 1, 6), d(2027, 1, 27), &[], slot(3, 18 * 60));
        assert_eq!(thu.first().unwrap().local_date, d(2027, 1, 7));
        assert_eq!(thu.last().unwrap().local_date, d(2027, 1, 21));
        assert_eq!(thu.len(), 3);
        // One day of teaching that is the slot's weekday: one week.
        assert_eq!(generate(MUSCAT, d(2027, 1, 6), d(2027, 1, 6), &[], slot(2, 0)).len(), 1);
        // Ends before it starts: nothing.
        assert!(generate(MUSCAT, d(2027, 1, 6), d(2027, 1, 5), &[], slot(2, 0)).is_empty());
    }

    /// A break covering the first week moves week 1 to the next date; a break
    /// in the middle is skipped and the numbering stays 1..N.
    #[test]
    fn breaks_are_skipped() {
        let first = BreakRange { starts_on: d(2027, 1, 3), ends_on: d(2027, 1, 9) };
        let weeks = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 31), &[first], slot(6, 20 * 60));
        assert_eq!(weeks.len(), 4);
        assert_eq!(weeks[0].local_date, d(2027, 1, 10));
        assert_eq!(weeks[0].sequence_no, 1);
        let middle = BreakRange { starts_on: d(2027, 1, 15), ends_on: d(2027, 1, 22) };
        let weeks = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 31), &[middle], slot(6, 20 * 60));
        let dates: Vec<_> = weeks.iter().map(|w| w.local_date).collect();
        assert_eq!(dates, vec![d(2027, 1, 3), d(2027, 1, 10), d(2027, 1, 24), d(2027, 1, 31)]);
        assert_eq!(weeks.iter().map(|w| w.sequence_no).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
    }

    /// The same wall-clock slot in Riyadh (UTC+3) is one hour later in UTC
    /// than in Muscat (UTC+4): the zone is honoured.
    #[test]
    fn riyadh_is_one_hour_behind() {
        let m = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 10), &[], slot(6, 20 * 60));
        let r = generate(RIYADH, d(2027, 1, 3), d(2027, 1, 10), &[], slot(6, 20 * 60));
        assert_eq!(r[0].starts_at, utc("2027-01-03T17:00:00Z"));
        assert_eq!(r[0].starts_at - m[0].starts_at, Duration::hours(1));
        // Midnight in Riyadh: 21:00 UTC the day before.
        let r0 = generate(RIYADH, d(2027, 1, 3), d(2027, 1, 10), &[], slot(0, 15));
        assert_eq!(r0[0].starts_at, utc("2027-01-03T21:15:00Z"));
    }

    /// Daylight saving: 02:30 does not exist on 2027-03-14 in New York (the
    /// clock jumps from 02:00 to 03:00): the next valid instant, 03:00 EDT.
    /// 01:30 on 2027-11-07 exists twice: the earlier (EDT).
    #[test]
    fn gap_and_ambiguity() {
        let ny: Tz = chrono_tz::America::New_York;
        assert_eq!(local_instant(ny, d(2027, 3, 14), 2 * 60 + 30), utc("2027-03-14T07:00:00Z"));
        assert_eq!(local_instant(ny, d(2027, 11, 7), 60 + 30), utc("2027-11-07T05:30:00Z"));
        // A weekly 20:00 keeps its wall-clock time across the change.
        let weeks = generate(ny, d(2027, 3, 7), d(2027, 3, 14), &[], slot(6, 20 * 60));
        assert_eq!(weeks[0].starts_at, utc("2027-03-08T01:00:00Z"));
        assert_eq!(weeks[1].starts_at, utc("2027-03-15T00:00:00Z"));
    }

    fn existing(weeks: &[Week]) -> Vec<Existing> {
        weeks
            .iter()
            .enumerate()
            .map(|(i, w)| Existing {
                id: Uuid::from_u128(i as u128 + 1),
                scheduled_at: w.starts_at,
                sequence_no: Some(w.sequence_no),
            })
            .collect()
    }

    /// The same calendar: nothing to do. Extending the end adds weeks;
    /// shortening it cancels; past حلقات are never listed.
    #[test]
    fn sync_after_date_change() {
        let s = slot(6, 20 * 60);
        let old = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 31), &[], s);
        let have = existing(&old);
        let now = utc("2027-01-12T00:00:00Z"); // after weeks 1 and 2
        let same = plan_sync(MUSCAT, &old, &have, now);
        assert!(same.is_noop(&have, false), "{same:?}");
        assert_eq!(same.keep.len(), 3);

        let longer = generate(MUSCAT, d(2027, 1, 3), d(2027, 2, 14), &[], s);
        let plan = plan_sync(MUSCAT, &longer, &have, now);
        assert_eq!(plan.add.len(), 2);
        assert!(plan.cancel.is_empty());
        assert_eq!(plan.add[0].sequence_no, 6);

        let shorter = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 20), &[], s);
        let plan = plan_sync(MUSCAT, &shorter, &have, now);
        assert_eq!(plan.cancel, vec![have[3].id, have[4].id]);
        assert!(plan.add.is_empty());
        // Week 1 and 2 are past: never cancelled.
        assert!(!plan.cancel.contains(&have[0].id) && !plan.cancel.contains(&have[1].id));

        // A break added over a future week cancels it and renumbers the rest.
        let br = BreakRange { starts_on: d(2027, 1, 17), ends_on: d(2027, 1, 17) };
        let with_break = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 31), &[br], s);
        let plan = plan_sync(MUSCAT, &with_break, &have, now);
        assert_eq!(plan.cancel, vec![have[2].id]);
        assert_eq!(plan.keep.iter().map(|(_, w)| w.sequence_no).collect::<Vec<_>>(), vec![3, 4]);
        assert_eq!(plan.changed_keeps(&have, false), 2);

        // Starting earlier while the course already runs adds nothing in the past.
        let earlier = generate(MUSCAT, d(2026, 12, 20), d(2027, 1, 31), &[], s);
        let plan = plan_sync(MUSCAT, &earlier, &have, now);
        assert!(plan.add.is_empty() && plan.cancel.is_empty());
    }

    /// A slot change (Sunday 20:00 → Tuesday 18:00) keeps each week's حلقة
    /// and gives it the new instant.
    #[test]
    fn sync_after_slot_change() {
        let old = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 31), &[], slot(6, 20 * 60));
        let have = existing(&old);
        let now = utc("2027-01-01T00:00:00Z");
        let new = generate(MUSCAT, d(2027, 1, 3), d(2027, 1, 31), &[], slot(1, 18 * 60));
        let plan = plan_sync(MUSCAT, &new, &have, now);
        // Week of 2027-01-03 (Mon 12-28 .. Sun 01-03) has no Tuesday in the
        // teaching period: that حلقة is cancelled; the others move.
        assert_eq!(plan.cancel, vec![have[0].id]);
        assert_eq!(plan.keep.len(), 4);
        assert_eq!(plan.keep[0].1.local_date, d(2027, 1, 5));
        assert!(plan.add.is_empty());
        assert!(!plan.is_noop(&have, true));
    }
}
