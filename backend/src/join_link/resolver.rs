// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-030 (plan 3.2, D4, D7): which حلقة of a series the join link means now.
//!
//! Pure: the series' sessions, the instant, the series' time zone and the set
//! of sessions whose Afifa room is held in the server's memory. Among the
//! sessions:
//!
//! 1. an `in_progress` one that is still current: its room is in memory, or
//!    its scheduled end plus 30 minutes has not passed (the same test as the
//!    stuck-حلقة job, D7); several: the latest start. Exception (review M1):
//!    once past its scheduled end with its room not in memory, it gives way
//!    to a later `scheduled` حلقة whose window is open (rule 2);
//! 2. else a `scheduled` one inside its join window (15 minutes before the
//!    start until 30 minutes after the scheduled end, both ends included); the
//!    nearest start wins;
//! 3. else today's (in the series' zone, D4) last حلقة that is over: completed,
//!    or past its window, or `in_progress` but no longer current; or that was
//!    cancelled and whose time has come (its window opened): "ended" or
//!    "cancelled", with the next one;
//! 4. else the next `scheduled` one: "not open yet";
//! 5. else nothing.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use uuid::Uuid;

/// Minutes before the start when joining opens (the existing window).
pub const OPENS_BEFORE_MIN: i64 = crate::google::handlers::JOIN_OPENS_BEFORE_MIN;
/// Minutes after the scheduled end when joining closes.
pub const CLOSES_AFTER_END_MIN: i64 = crate::google::handlers::JOIN_CLOSES_AFTER_END_MIN;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Scheduled,
    InProgress,
    Completed,
    Cancelled,
}

impl Status {
    /// `session_status` text; anything unknown is treated as cancelled (it
    /// is never joined).
    pub fn parse(s: &str) -> Status {
        match s {
            "scheduled" => Status::Scheduled,
            "in_progress" => Status::InProgress,
            "completed" => Status::Completed,
            _ => Status::Cancelled,
        }
    }
}

/// The facts of one حلقة the rules read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub id: Uuid,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i32,
    pub status: Status,
}

impl Slot {
    pub fn opens_at(&self) -> DateTime<Utc> {
        self.scheduled_at - Duration::minutes(OPENS_BEFORE_MIN)
    }

    /// The scheduled end (start plus duration).
    pub fn scheduled_end(&self) -> DateTime<Utc> {
        self.scheduled_at + Duration::minutes(self.duration_minutes.max(0) as i64)
    }

    /// Scheduled end plus 30 minutes.
    pub fn closes_at(&self) -> DateTime<Utc> {
        self.scheduled_at
            + Duration::minutes(self.duration_minutes.max(0) as i64 + CLOSES_AFTER_END_MIN)
    }

    fn in_window(&self, now: DateTime<Utc>) -> bool {
        now >= self.opens_at() && now <= self.closes_at()
    }
}

/// An `in_progress` حلقة is still current (rule 1, and the stuck-حلقة job):
/// its room is held in memory, or its scheduled end plus 30 minutes has not
/// passed.
pub fn in_progress_is_current(slot: &Slot, now: DateTime<Utc>, live: &HashSet<Uuid>) -> bool {
    slot.status == Status::InProgress && (live.contains(&slot.id) || now <= slot.closes_at())
}

/// What the rules found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Rule 1.
    InProgress,
    /// Rule 2.
    InWindow,
    /// Rule 3, a حلقة that is over.
    Ended,
    /// Rule 3, a cancelled حلقة.
    Cancelled,
    /// Rule 4.
    NotOpen,
    /// Rule 5.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub pick: Pick,
    /// The حلقة the rule picked (`None` only for [`Pick::Nothing`]).
    pub session: Option<Slot>,
    /// The next `scheduled` حلقة after this one, for "ended" and "cancelled".
    pub next: Option<Slot>,
}

/// The next `scheduled` حلقة whose window has not opened yet.
fn next_scheduled(slots: &[Slot], now: DateTime<Utc>) -> Option<Slot> {
    slots
        .iter()
        .filter(|s| s.status == Status::Scheduled && s.opens_at() > now)
        .min_by_key(|s| (s.scheduled_at, s.id))
        .copied()
}

/// Applies the rules of plan 3.2 (see the module).
pub fn resolve(slots: &[Slot], now: DateTime<Utc>, tz: Tz, live: &HashSet<Uuid>) -> Resolution {
    // 2. (read first) A scheduled حلقة inside its window; the nearest start.
    let in_window = slots
        .iter()
        .filter(|s| s.status == Status::Scheduled && s.in_window(now))
        .min_by_key(|s| {
            (
                (s.scheduled_at - now).num_seconds().abs(),
                s.scheduled_at,
                s.id,
            )
        });
    // 1. A حلقة in progress that is still current; the latest start.
    if let Some(s) = slots
        .iter()
        .filter(|s| in_progress_is_current(s, now, live))
        .max_by_key(|s| (s.scheduled_at, s.id))
    {
        // Review M1: past its scheduled end with nobody in its room, it
        // yields to a later حلقة of the series whose window is open (two
        // حلقات less than 45 minutes apart). While its room is live, the
        // running one wins (plan 3.2).
        let stale = !live.contains(&s.id) && now > s.scheduled_end();
        let later_open = in_window.is_some_and(|w| w.scheduled_at > s.scheduled_at);
        if !(stale && later_open) {
            return Resolution {
                pick: Pick::InProgress,
                session: Some(*s),
                next: None,
            };
        }
    }
    if let Some(s) = in_window {
        return Resolution {
            pick: Pick::InWindow,
            session: Some(*s),
            next: None,
        };
    }
    // 3. Today's last حلقة that is over or cancelled (D4: today in the
    // series' zone).
    let today = now.with_timezone(&tz).date_naive();
    let over_today = slots
        .iter()
        .filter(|s| s.scheduled_at.with_timezone(&tz).date_naive() == today)
        .filter(|s| match s.status {
            Status::Completed => true,
            Status::Scheduled => now > s.closes_at(),
            Status::InProgress => !in_progress_is_current(s, now, live),
            Status::Cancelled => now >= s.opens_at(),
        })
        .max_by_key(|s| (s.scheduled_at, s.id));
    if let Some(s) = over_today {
        let pick = if s.status == Status::Cancelled {
            Pick::Cancelled
        } else {
            Pick::Ended
        };
        return Resolution {
            pick,
            session: Some(*s),
            next: next_scheduled(slots, now),
        };
    }
    // 4. The next scheduled حلقة.
    if let Some(s) = next_scheduled(slots, now) {
        return Resolution {
            pick: Pick::NotOpen,
            session: Some(s),
            next: None,
        };
    }
    // 5. Nothing.
    Resolution {
        pick: Pick::Nothing,
        session: None,
        next: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const MUSCAT: Tz = chrono_tz::Asia::Muscat;

    /// Muscat wall clock on 2030-01-07 (a Monday) → UTC.
    fn at(h: u32, m: u32) -> DateTime<Utc> {
        day_at(7, h, m)
    }

    fn day_at(d: u32, h: u32, m: u32) -> DateTime<Utc> {
        MUSCAT
            .with_ymd_and_hms(2030, 1, d, h, m, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc)
    }

    fn slot(n: u128, start: DateTime<Utc>, status: Status) -> Slot {
        Slot {
            id: Uuid::from_u128(n),
            scheduled_at: start,
            duration_minutes: 60,
            status,
        }
    }

    fn none() -> HashSet<Uuid> {
        HashSet::new()
    }

    fn pick(slots: &[Slot], now: DateTime<Utc>) -> (Pick, Option<u128>, Option<u128>) {
        pick_live(slots, now, &none())
    }

    fn pick_live(
        slots: &[Slot],
        now: DateTime<Utc>,
        live: &HashSet<Uuid>,
    ) -> (Pick, Option<u128>, Option<u128>) {
        let r = resolve(slots, now, MUSCAT, live);
        (
            r.pick,
            r.session.map(|s| s.id.as_u128()),
            r.next.map(|s| s.id.as_u128()),
        )
    }

    #[test]
    fn the_window_opens_15_minutes_before_and_closes_30_after_the_end() {
        let s = [
            slot(1, at(16, 0), Status::Scheduled),
            slot(2, day_at(14, 16, 0), Status::Scheduled),
        ];
        assert_eq!(pick(&s, at(15, 44)), (Pick::NotOpen, Some(1), None));
        assert_eq!(
            pick(&s, at(15, 44) + Duration::seconds(59)),
            (Pick::NotOpen, Some(1), None)
        );
        assert_eq!(pick(&s, at(15, 45)), (Pick::InWindow, Some(1), None));
        assert_eq!(pick(&s, at(16, 59)), (Pick::InWindow, Some(1), None));
        assert_eq!(pick(&s, at(17, 30)), (Pick::InWindow, Some(1), None));
        // One second after end + 30: today's حلقة has ended, the next is next week.
        assert_eq!(
            pick(&s, at(17, 30) + Duration::seconds(1)),
            (Pick::Ended, Some(1), Some(2))
        );
        assert_eq!(pick(&s, at(23, 59)), (Pick::Ended, Some(1), Some(2)));
        // The next day the ended one is no longer "today".
        assert_eq!(pick(&s, day_at(8, 0, 1)), (Pick::NotOpen, Some(2), None));
    }

    #[test]
    fn in_progress_beats_the_window_and_ends_at_end_plus_30() {
        let s = [
            slot(1, at(16, 0), Status::InProgress),
            slot(2, day_at(14, 16, 0), Status::Scheduled),
        ];
        // Started early: before the start it is already the one.
        assert_eq!(pick(&s, at(15, 50)), (Pick::InProgress, Some(1), None));
        assert_eq!(pick(&s, at(17, 30)), (Pick::InProgress, Some(1), None));
        // Past end + 30 with nobody in memory: no longer current (D7); today's, so "ended".
        assert_eq!(pick(&s, at(17, 31)), (Pick::Ended, Some(1), Some(2)));
        // Running over time with its room in memory: still the one.
        let live: HashSet<Uuid> = [Uuid::from_u128(1)].into();
        assert_eq!(
            pick_live(&s, at(18, 30), &live),
            (Pick::InProgress, Some(1), None)
        );
        // A حلقة left in progress last week does not capture the link.
        let stuck = [
            slot(3, day_at(1, 16, 0), Status::InProgress),
            slot(1, at(16, 0), Status::Scheduled),
        ];
        assert_eq!(pick(&stuck, at(15, 50)), (Pick::InWindow, Some(1), None));
        assert_eq!(pick(&stuck, at(10, 0)), (Pick::NotOpen, Some(1), None));
    }

    #[test]
    fn in_progress_and_in_window_together_the_running_one_wins() {
        // A 10:00 حلقة running late (its room live) and an 11:15 one whose
        // window opened.
        let s = [
            slot(1, at(10, 0), Status::InProgress),
            slot(2, at(11, 15), Status::Scheduled),
        ];
        let live: HashSet<Uuid> = [Uuid::from_u128(1)].into();
        assert_eq!(
            pick_live(&s, at(11, 5), &live),
            (Pick::InProgress, Some(1), None)
        );
        // Before its scheduled end it wins even with nobody in memory (a Meet
        // حلقة is never in memory).
        assert_eq!(pick(&s, at(10, 59)), (Pick::InProgress, Some(1), None));
        // Several running (not possible today): the latest start.
        let s = [
            slot(1, at(10, 0), Status::InProgress),
            slot(2, at(11, 15), Status::InProgress),
        ];
        assert_eq!(pick(&s, at(11, 20)), (Pick::InProgress, Some(2), None));
    }

    #[test]
    fn a_finished_but_not_ended_halaqa_yields_to_the_next_one() {
        // Review M1: 16:00-17:00 left in progress (a Meet حلقة, or a room
        // nobody ended), the next at 17:20 (its window opens 17:05).
        let s = [
            slot(1, at(16, 0), Status::InProgress),
            slot(2, at(17, 20), Status::Scheduled),
        ];
        // 17:04: B's window is not open yet; A is still current.
        assert_eq!(pick(&s, at(17, 4)), (Pick::InProgress, Some(1), None));
        // 17:05 onwards: B, although A is current until 17:30.
        assert_eq!(pick(&s, at(17, 5)), (Pick::InWindow, Some(2), None));
        assert_eq!(pick(&s, at(17, 25)), (Pick::InWindow, Some(2), None));
        // Someone still in A's room: A keeps the link (the running one wins).
        let live: HashSet<Uuid> = [Uuid::from_u128(1)].into();
        assert_eq!(
            pick_live(&s, at(17, 10), &live),
            (Pick::InProgress, Some(1), None)
        );
        // An earlier scheduled حلقة whose window is still open never takes
        // over a running later one.
        let s = [
            slot(1, at(16, 0), Status::Scheduled),
            slot(2, at(16, 10), Status::InProgress),
        ];
        // 17:20: 16:10 is past its end, 16:00's window is open until 17:30.
        assert_eq!(pick(&s, at(17, 20)), (Pick::InProgress, Some(2), None));
    }

    #[test]
    fn two_windows_open_the_nearest_start_wins() {
        let s = [
            slot(1, at(10, 0), Status::Scheduled),
            slot(2, at(11, 15), Status::Scheduled),
        ];
        // 11:05: both windows are open (10:00's closes 11:30); 11:15 is nearer.
        assert_eq!(pick(&s, at(11, 5)), (Pick::InWindow, Some(2), None));
        assert_eq!(pick(&s, at(10, 20)), (Pick::InWindow, Some(1), None));
    }

    #[test]
    fn two_sessions_a_day_in_a_free_halaqah() {
        let s = [
            slot(1, at(10, 0), Status::Completed),
            slot(2, at(16, 0), Status::Scheduled),
            slot(3, day_at(8, 10, 0), Status::Scheduled),
        ];
        // Between the two: the morning one has ended, the next is this afternoon.
        assert_eq!(pick(&s, at(12, 0)), (Pick::Ended, Some(1), Some(2)));
        assert_eq!(pick(&s, at(15, 45)), (Pick::InWindow, Some(2), None));
        // The morning one ended early (completed at 10:40): "ended" right away.
        assert_eq!(pick(&s, at(10, 45)), (Pick::Ended, Some(1), Some(2)));
        // The afternoon one never started: past its window it is today's last.
        assert_eq!(pick(&s, at(17, 31)), (Pick::Ended, Some(2), Some(3)));
        // Before the first of the day: the morning one (not yet open).
        let s = [
            slot(1, at(10, 0), Status::Scheduled),
            slot(2, at(16, 0), Status::Scheduled),
        ];
        assert_eq!(pick(&s, at(8, 0)), (Pick::NotOpen, Some(1), None));
    }

    #[test]
    fn cancelled_today_is_reported_with_the_next_one() {
        let s = [
            slot(1, at(16, 0), Status::Cancelled),
            slot(2, day_at(14, 16, 0), Status::Scheduled),
        ];
        // Before its time: the next one (not open yet).
        assert_eq!(pick(&s, at(15, 44)), (Pick::NotOpen, Some(2), None));
        // From its window on, for the rest of the day: cancelled, with the next.
        assert_eq!(pick(&s, at(15, 45)), (Pick::Cancelled, Some(1), Some(2)));
        assert_eq!(pick(&s, at(20, 0)), (Pick::Cancelled, Some(1), Some(2)));
        // Without a next one.
        let s = [slot(1, at(16, 0), Status::Cancelled)];
        assert_eq!(pick(&s, at(16, 10)), (Pick::Cancelled, Some(1), None));
        // A cancelled one does not hide a scheduled one in its window.
        let s = [
            slot(1, at(10, 0), Status::Cancelled),
            slot(2, at(16, 0), Status::Scheduled),
        ];
        assert_eq!(pick(&s, at(15, 50)), (Pick::InWindow, Some(2), None));
        assert_eq!(pick(&s, at(12, 0)), (Pick::Cancelled, Some(1), Some(2)));
    }

    #[test]
    fn nothing_scheduled() {
        assert_eq!(pick(&[], at(12, 0)), (Pick::Nothing, None, None));
        // Only old حلقات.
        let s = [
            slot(1, day_at(1, 16, 0), Status::Completed),
            slot(2, day_at(2, 16, 0), Status::Cancelled),
        ];
        assert_eq!(pick(&s, at(12, 0)), (Pick::Nothing, None, None));
        // Ended today and nothing after it.
        let s = [slot(1, at(10, 0), Status::Completed)];
        assert_eq!(pick(&s, at(12, 0)), (Pick::Ended, Some(1), None));
    }

    #[test]
    fn today_is_the_series_zone_day() {
        // 23:30 in Muscat on the 7th is 19:30 UTC; a حلقة at 00:30 Muscat on
        // the 8th that already ended is not "today" on the 7th.
        let s = [slot(1, day_at(7, 1, 0), Status::Completed)];
        assert_eq!(pick(&s, day_at(7, 23, 30)), (Pick::Ended, Some(1), None));
        assert_eq!(pick(&s, day_at(8, 0, 30)), (Pick::Nothing, None, None));
    }

    #[test]
    fn status_parse() {
        assert_eq!(Status::parse("scheduled"), Status::Scheduled);
        assert_eq!(Status::parse("in_progress"), Status::InProgress);
        assert_eq!(Status::parse("completed"), Status::Completed);
        assert_eq!(Status::parse("cancelled"), Status::Cancelled);
        assert_eq!(Status::parse("other"), Status::Cancelled);
    }
}
