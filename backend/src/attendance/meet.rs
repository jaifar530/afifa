// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 (plan 5.9, build notes 1.4 "Attendance from Meet", 1.6): real
//! attendance read from Google Meet for a حلقة held in a room Afifa made.
//!
//! Three layers:
//! - [`super::meet_rules`]: the numbers as pure functions.
//! - [`fetch`]: Google's lists for the حلقة's window (no transaction is open
//!   while Google is asked).
//! - [`store`] / [`apply`]: one transaction with the session row locked (as
//!   `attendance::write` locks it): the participants are stored with their
//!   times cut to the window, everyone is placed in the first of the seven
//!   rows of 5.9.2 that fits, and the rows of recognised students who stayed
//!   the minimum are written (`present`/`late`, source `google_meet_api`,
//!   marked by nobody). A row a person set is never overwritten (only its
//!   Google facts are refreshed); a written row is never lowered.
//!
//! The sheet's answer and the actions of the leftovers screen work from the
//! stored participants; only the reader job and «أعيدي الجلب» ask Google.
//!
//! Jobs ([`spawn`], all take `now`): the reader (60 s), the closing after
//! `meet_attendance_auto_close_hours` (10 min), the in-app line of AF-024's
//! reminder when leftovers remain, and the daily clean-up (30-day participant
//! rows of non-users; remembered accounts of students who left or of series
//! that ended).

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::meet_rules::{self as mr, Interval, Next};
use super::rules::Status;
use crate::api::AppState;
use crate::google::meet::{MeetError, Participant, ParticipantSession};
use crate::google::meet_space::meet_credential;
use crate::google::settings as gsettings;
use crate::in_app;

/// `session_attendance.attendance_source` of a row written from Google's list.
pub const SOURCE: &str = "google_meet_api";

/// `sessions.meet_attendance_state`: not read yet (B2 writes `waiting` on an
/// early end; both mean the same).
pub const STATE_PENDING: &str = "pending";
pub const STATE_WAITING: &str = "waiting";
pub const STATE_READ: &str = "read";
pub const STATE_NONE: &str = "none";

/// `sessions.attendance_confirmed_how`.
pub const HOW_TEACHER: &str = "teacher";
pub const HOW_AUTO_MATCHED: &str = "auto_matched";
pub const HOW_AUTO_CLOSED: &str = "auto_closed";

/// `session_attendance.matched_by` / `meet_participants.matched_by`.
pub const BY_GOOGLE_ID: &str = "google_id";
pub const BY_REMEMBERED: &str = "remembered";
pub const BY_TEACHER: &str = "teacher";

/// Rows of non-users are deleted this long after the حلقة (plan 5.9.10).
pub const PARTICIPANT_DAYS: i64 = 30;
/// The reader looks back this far for حلقات it has never seen (so a deploy
/// does not read old ones).
const READER_LOOKBACK_DAYS: i64 = 2;
/// حلقات read per run.
const READER_BATCH: i64 = 50;

/// SQL (on `sessions s`, `rooms r`): the link in effect for the حلقة was
/// made by Afifa in Google (AF-035 5.3).
pub const GOOGLE_MADE_SQL: &str = "(CASE WHEN NULLIF(btrim(s.meet_link), '') IS NOT NULL \
     THEN COALESCE(s.meet_link_source, 'pasted') = 'google' \
     ELSE NULLIF(btrim(r.meet_link), '') IS NOT NULL AND r.meet_link_source = 'google' END)";

/// SQL (on `sessions s`): a Meet room of Afifa was attached to the حلقة or
/// to its series.
const HAS_SPACE_SQL: &str = "EXISTS (SELECT 1 FROM meet_spaces ms WHERE ms.session_id = s.id \
     OR (ms.session_id IS NULL AND ms.room_id = s.room_id))";

// ---------------------------------------------------------------------------
// Facts
// ---------------------------------------------------------------------------

/// What the reading of one حلقة needs.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct MeetFacts {
    pub id: Uuid,
    pub room_id: Uuid,
    pub teacher_id: Uuid,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i32,
    pub status: String,
    pub started_at: Option<DateTime<Utc>>,
    pub venue_changed_at: Option<DateTime<Utc>>,
    pub course_id: Option<Uuid>,
    pub min_percent: i16,
    pub late_after: i32,
    pub state: Option<String>,
    pub next_at: Option<DateTime<Utc>>,
    pub tries: i16,
    /// Failed tries in a row (Google refused or was slow), for the back-off.
    pub failures: i16,
    pub read_at: Option<DateTime<Utc>>,
    pub expire_at: Option<DateTime<Utc>>,
    pub confirmed_at: Option<DateTime<Utc>>,
    pub confirmed_how: Option<String>,
    pub not_held_reason: Option<String>,
    pub unregistered_count: i32,
    /// Meet is the mode of the حلقة and its link in effect is Google-made.
    pub google_made: bool,
}

fn facts_select() -> String {
    format!(
        "SELECT s.id, s.room_id, r.teacher_id, s.scheduled_at, s.duration_minutes, s.status::text AS status, \
         s.started_at, s.venue_changed_at, r.course_id, \
         COALESCE(c.meet_min_presence_percent, {pct})::smallint AS min_percent, \
         COALESCE(c.late_after_minutes, {late})::int AS late_after, \
         s.meet_attendance_state AS state, s.meet_attendance_next_at AS next_at, s.meet_attendance_tries AS tries, \
         s.meet_attendance_failures AS failures, s.meet_attendance_read_at AS read_at, s.meet_records_expire_at AS expire_at, \
         s.attendance_confirmed_at AS confirmed_at, s.attendance_confirmed_how AS confirmed_how, \
         s.not_held_reason, s.meet_unregistered_count AS unregistered_count, \
         (COALESCE(s.venue, r.venue, 'livekit') = 'google_meet' AND r.delivery_mode <> '{in_person}' \
          AND {made}) AS google_made \
         FROM sessions s JOIN rooms r ON r.id = s.room_id LEFT JOIN courses c ON c.id = r.course_id",
        pct = mr::DEFAULT_MIN_PRESENCE_PERCENT,
        late = super::rules::DEFAULT_LATE_AFTER_MINUTES,
        in_person = crate::courses::DELIVERY_IN_PERSON,
        made = GOOGLE_MADE_SQL,
    )
}

pub async fn load_facts(
    conn: &mut PgConnection,
    id: Uuid,
    lock: bool,
) -> Result<Option<MeetFacts>, sqlx::Error> {
    let lock = if lock { " FOR UPDATE OF s" } else { "" };
    sqlx::query_as::<_, MeetFacts>(&format!("{} WHERE s.id = $1{lock}", facts_select()))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
}

impl MeetFacts {
    pub fn end(&self) -> DateTime<Utc> {
        mr::scheduled_end(self.scheduled_at, self.duration_minutes)
    }

    pub fn window(&self) -> (DateTime<Utc>, DateTime<Utc>) {
        mr::window(self.scheduled_at, self.duration_minutes)
    }

    pub fn is_read(&self) -> bool {
        self.state.as_deref() == Some(STATE_READ)
    }

    /// The sheet's `meet.state`: `waiting` | `read` | `none`.
    pub fn sheet_state(&self) -> &'static str {
        match self.state.as_deref() {
            Some(STATE_READ) => "read",
            Some(STATE_NONE) => "none",
            _ => "waiting",
        }
    }

    /// The حلقة is held in a Google-made room, or was read before (the
    /// state stays when the link changes afterwards).
    pub fn has_meet_block(&self) -> bool {
        self.google_made || self.state.is_some()
    }

    fn cancelled(&self) -> bool {
        self.status == "cancelled"
    }

    /// The أميرة's start, or the scheduled one; a switch to Meet midway (AF-030)
    /// moves it to the switch (the minimum is measured on the Meet part).
    fn held_from(&self) -> DateTime<Utc> {
        let start = self.started_at.unwrap_or(self.scheduled_at);
        self.switched_at().filter(|v| *v > start).unwrap_or(start)
    }

    /// AF-030: the حلقة was switched (to Meet, the mode it is read in) inside
    /// its scheduled time.
    fn switched_at(&self) -> Option<DateTime<Utc>> {
        self.venue_changed_at
            .filter(|v| *v > self.scheduled_at && *v < self.end())
    }

    /// Records are gone at Google (the stored expiry, or 30 days after the
    /// end when nothing was ever stored).
    pub fn records_expired(&self, now: DateTime<Utc>) -> bool {
        let until = self
            .expire_at
            .unwrap_or_else(|| self.end() + Duration::days(mr::RECORDS_KEPT_DAYS));
        now >= until
    }
}

// ---------------------------------------------------------------------------
// Fetch (Google)
// ---------------------------------------------------------------------------

/// One meeting of the window and everyone Google reported in it.
#[derive(Clone, Debug)]
pub struct FetchedRecord {
    pub name: String,
    pub people: Vec<(Participant, Vec<ParticipantSession>)>,
}

/// What Google answered for the window.
#[derive(Debug)]
pub enum Fetch {
    /// At least one meeting overlapping the window.
    Found {
        records: Vec<FetchedRecord>,
        expire: DateTime<Utc>,
    },
    /// No meeting (or nothing Afifa may read: no credential, a dead one, a
    /// room Google no longer knows).
    Empty,
    /// Google refused or was slow, or the reader's share of the أميرة's
    /// minute ran out: tried again after a back-off. `progressed`: this try
    /// kept lists it had not kept before ([`ReadProgress`]).
    Failed { error: MeetError, progressed: bool },
}

/// How long the lists of an ended meeting are kept between the runs of one
/// reading.
const PROGRESS_KEPT: std::time::Duration = std::time::Duration::from_secs(3 * 3600);

/// Fix pass 1 (review 3): what the reader already got from Google for
/// meetings that have ended (their participants and each one's sessions do
/// not change any more), kept in memory between the runs of a reading that
/// Google or the limiter cut short, so a large reading (one call per
/// participant) completes over a few runs instead of starting again each
/// time. A reading that stores its result forgets its meetings, so the
/// next scheduled reading (end + 35) asks Google again; entries older than
/// [`PROGRESS_KEPT`] are dropped. A restart forgets everything (the
/// reading then asks again).
#[derive(Default)]
pub struct ReadProgress {
    kept: std::sync::Mutex<HashMap<String, KeptRecord>>,
}

struct KeptRecord {
    at: std::time::Instant,
    participants: Option<Vec<Participant>>,
    sessions: HashMap<String, Vec<ParticipantSession>>,
}

impl ReadProgress {
    /// Reads what is kept for `record` (entries past [`PROGRESS_KEPT`] are
    /// dropped first).
    fn read<T>(&self, record: &str, f: impl FnOnce(&KeptRecord) -> Option<T>) -> Option<T> {
        let mut kept = self.kept.lock().expect("meet read progress");
        let now = std::time::Instant::now();
        kept.retain(|_, k| now.duration_since(k.at) < PROGRESS_KEPT);
        kept.get(record).and_then(f)
    }

    /// Changes what is kept for `record`, making the entry when needed.
    fn write(&self, record: &str, f: impl FnOnce(&mut KeptRecord)) {
        let mut kept = self.kept.lock().expect("meet read progress");
        let entry = kept
            .entry(record.to_string())
            .or_insert_with(|| KeptRecord {
                at: std::time::Instant::now(),
                participants: None,
                sessions: HashMap::new(),
            });
        f(entry);
    }

    fn participants(&self, record: &str) -> Option<Vec<Participant>> {
        self.read(record, |k| k.participants.clone())
    }

    fn keep_participants(&self, record: &str, list: &[Participant]) {
        self.write(record, |k| k.participants = Some(list.to_vec()));
    }

    fn sessions(&self, record: &str, participant: &str) -> Option<Vec<ParticipantSession>> {
        self.read(record, |k| k.sessions.get(participant).cloned())
    }

    fn keep_sessions(&self, record: &str, participant: &str, list: &[ParticipantSession]) {
        self.write(record, |k| {
            k.sessions.insert(participant.to_string(), list.to_vec());
        });
    }

    /// A reading stored its result: its meetings are asked again next time.
    fn forget<'a>(&self, records: impl IntoIterator<Item = &'a str>) {
        let mut kept = self.kept.lock().expect("meet read progress");
        for r in records {
            kept.remove(r);
        }
    }

    /// Meetings with something kept (for tests and logs).
    pub fn len(&self) -> usize {
        self.kept.lock().expect("meet read progress").len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The rooms of the حلقة in the window: its own, and the series' ones that
/// were live at some point of it (a room replaced mid-حلقة counts too).
async fn spaces_of(db: &PgPool, f: &MeetFacts) -> Result<Vec<(String, Uuid)>, sqlx::Error> {
    let (open, close) = f.window();
    sqlx::query_as(
        "SELECT space_name, owner_id FROM meet_spaces \
         WHERE (session_id = $1 OR (session_id IS NULL AND room_id = $2)) \
         AND created_at <= $4 AND (retired_at IS NULL OR retired_at >= $3) \
         ORDER BY created_at",
    )
    .bind(f.id)
    .bind(f.room_id)
    .bind(open)
    .bind(close)
    .fetch_all(db)
    .await
}

fn transient(e: &MeetError) -> bool {
    matches!(
        e,
        MeetError::RateLimited | MeetError::Unavailable(_) | MeetError::Other(_)
    )
}

/// Asks Google for every meeting of the حلقة's rooms that overlaps its window,
/// with its participants and their sessions. Fix pass 1 (review 3): the
/// calls are the reader's ([`MeetCredential::for_reader`]: a share of the
/// أميرة's minute is left to her other Google calls), and the lists of an
/// ended meeting are kept between runs ([`ReadProgress`]), so a reading cut
/// short goes on where it stopped.
///
/// [`MeetCredential::for_reader`]: crate::google::meet::MeetCredential::for_reader
pub async fn fetch(state: &AppState, f: &MeetFacts) -> Result<Fetch, sqlx::Error> {
    let (open, close) = f.window();
    let progress = &state.meet_reading;
    let mut progressed = false;
    let mut out = Vec::new();
    let mut expire: Option<DateTime<Utc>> = None;
    for (space, owner) in spaces_of(&state.db, f).await? {
        let Some((cred, status)) = meet_credential(&state.db, owner).await? else {
            continue;
        };
        if status == "error" {
            continue;
        }
        let cred = cred.for_reader();
        let records = match state
            .meet
            .list_conference_records(&cred, &space, close)
            .await
        {
            Ok(r) => r,
            Err(error) if transient(&error) => return Ok(Fetch::Failed { error, progressed }),
            Err(_) => continue,
        };
        for rec in records {
            let Some(start) = rec.start_time else {
                continue;
            };
            if start > close || rec.end_time.is_some_and(|e| e <= open) {
                continue;
            }
            // Google's lists of an ended meeting no longer change.
            let ended = rec.end_time.is_some();
            let kept = if ended {
                progress.participants(&rec.name)
            } else {
                None
            };
            let participants = match kept {
                Some(p) => p,
                None => match state.meet.list_participants(&cred, &rec.name).await {
                    Ok(p) => {
                        if ended {
                            progress.keep_participants(&rec.name, &p);
                            progressed = true;
                        }
                        p
                    }
                    Err(error) if transient(&error) => {
                        return Ok(Fetch::Failed { error, progressed })
                    }
                    Err(_) => continue,
                },
            };
            let mut people = Vec::with_capacity(participants.len());
            for p in participants {
                let kept = if ended {
                    progress.sessions(&rec.name, &p.name)
                } else {
                    None
                };
                let sessions = match kept {
                    Some(s) => s,
                    None => match state.meet.list_participant_sessions(&cred, &p.name).await {
                        Ok(s) => {
                            if ended {
                                progress.keep_sessions(&rec.name, &p.name, &s);
                                progressed = true;
                            }
                            s
                        }
                        Err(error) if transient(&error) => {
                            return Ok(Fetch::Failed { error, progressed })
                        }
                        Err(_) => Vec::new(),
                    },
                };
                people.push((p, sessions));
            }
            let exp = rec.expire_time.unwrap_or_else(|| {
                rec.end_time.unwrap_or(start) + Duration::days(mr::RECORDS_KEPT_DAYS)
            });
            expire = Some(expire.map_or(exp, |e| e.max(exp)));
            out.push(FetchedRecord {
                name: rec.name,
                people,
            });
        }
    }
    Ok(match expire {
        Some(expire) if !out.is_empty() => Fetch::Found {
            records: out,
            expire,
        },
        _ => Fetch::Empty,
    })
}

/// A participant's times, cut to the window (an open session to `read_at`).
fn intervals_of(
    p: &Participant,
    sessions: &[ParticipantSession],
    window: (DateTime<Utc>, DateTime<Utc>),
    read_at: DateTime<Utc>,
) -> Vec<Interval> {
    let raw: Vec<(DateTime<Utc>, Option<DateTime<Utc>>)> = if sessions.is_empty() {
        p.earliest_start_time
            .map(|s| (s, p.latest_end_time))
            .into_iter()
            .collect()
    } else {
        sessions
            .iter()
            .filter_map(|s| s.start_time.map(|st| (st, s.end_time)))
            .collect()
    };
    let cut: Vec<Interval> = raw
        .into_iter()
        .filter_map(|(s, e)| mr::cut(s, e, window.0, window.1, read_at))
        .collect();
    mr::merge(&cut)
}

/// Stores Google's lists for the حلقة (inside the caller's transaction): one
/// row per participant of each meeting, times cut to the window. The
/// decisions a person made on a row (assigned, «غير مسجّلة») are kept.
pub async fn store(
    conn: &mut PgConnection,
    f: &MeetFacts,
    records: &[FetchedRecord],
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let window = f.window();
    for rec in records {
        for (p, sessions) in &rec.people {
            let iv = intervals_of(p, sessions, window, now);
            let first = sessions
                .iter()
                .filter_map(|s| s.start_time)
                .min()
                .or(p.earliest_start_time);
            let still_in = sessions
                .iter()
                .any(|s| s.start_time.is_some() && s.end_time.is_none())
                || (sessions.is_empty() && p.latest_end_time.is_none());
            let last = if still_in {
                None
            } else {
                sessions
                    .iter()
                    .filter_map(|s| s.end_time)
                    .max()
                    .or(p.latest_end_time)
            };
            let present = i32::try_from(mr::union_seconds(&iv)).unwrap_or(i32::MAX);
            sqlx::query(
                "INSERT INTO meet_participants (session_id, conference_record, participant, kind, google_user_id, \
                 display_name, first_joined_at, last_left_at, present_seconds, intervals) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
                 ON CONFLICT (session_id, conference_record, participant) DO UPDATE SET kind = EXCLUDED.kind, \
                 google_user_id = EXCLUDED.google_user_id, display_name = EXCLUDED.display_name, \
                 first_joined_at = EXCLUDED.first_joined_at, last_left_at = EXCLUDED.last_left_at, \
                 present_seconds = EXCLUDED.present_seconds, intervals = EXCLUDED.intervals",
            )
            .bind(f.id)
            .bind(&rec.name)
            .bind(&p.name)
            .bind(p.kind())
            .bind(p.google_user_id())
            .bind(p.display_name())
            .bind(first)
            .bind(last)
            .bind(present)
            .bind(serde_json::to_value(&iv).unwrap_or(Value::Null))
            .execute(&mut *conn)
            .await?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Who is who (plan 5.9.2) and the sums (5.9.3)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct PartRow {
    pub id: Uuid,
    pub conference_record: String,
    pub kind: String,
    pub google_user_id: Option<String>,
    pub display_name: Option<String>,
    pub first_joined_at: Option<DateTime<Utc>>,
    pub last_left_at: Option<DateTime<Utc>>,
    pub intervals: Option<Value>,
    pub matched_user_id: Option<Uuid>,
    pub matched_as: Option<String>,
    pub resolution: Option<String>,
}

impl PartRow {
    fn intervals(&self) -> Vec<Interval> {
        self.intervals
            .clone()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }

    fn signed_in(&self) -> bool {
        self.kind == "signed_in" && self.google_user_id.is_some()
    }
}

/// A student's row on the sheet, with what the reading needs.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct SeatRow {
    pub student_id: Uuid,
    pub name: String,
    pub full_name: String,
    pub status: Option<String>,
    pub marked_by: Option<Uuid>,
    pub attendance_source: Option<String>,
    pub joined_at: Option<DateTime<Utc>>,
    pub meet_first_joined_at: Option<DateTime<Utc>>,
    pub google_sub: Option<String>,
    pub opened_link_at: Option<DateTime<Utc>>,
}

/// Where a participant was placed (the first row of 5.9.2 that fits, or a
/// person's decision).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Class {
    /// Rows 1 and 3 (her own account, or one she marked as hers).
    Teacher { by: &'static str },
    /// Rows 2 and 3, or assigned by a person.
    Student { id: Uuid, by: &'static str },
    /// Row 4: the series' مشرفة or a platform admin.
    Staff {
        user: Uuid,
        name: String,
        kind: String,
    },
    /// Row 5: another Afifa user.
    OtherUser { user: Uuid, name: String },
    /// Row 6: a Google account nobody in Afifa has.
    Unregistered,
    /// Row 7: not signed in, or by phone.
    Guest,
    /// A person recorded her as «غير مسجّلة».
    NotRegistered,
}

impl Class {
    /// Shown to the أميرة as a card to decide (rows 5 to 7, undecided).
    pub fn unknown(&self) -> bool {
        matches!(
            self,
            Class::OtherUser { .. } | Class::Unregistered | Class::Guest
        )
    }

    fn category(&self) -> &'static str {
        match self {
            Class::OtherUser { .. } => "other_user",
            Class::Unregistered => "unregistered",
            _ => "guest",
        }
    }

    /// `(matched_user_id, matched_as, matched_by)` stored on the row.
    fn stored(&self, teacher: Uuid) -> (Option<Uuid>, Option<&'static str>, Option<&'static str>) {
        match self {
            Class::Teacher { by } => (Some(teacher), Some("teacher"), Some(by)),
            Class::Student { id, by } => (Some(*id), Some("student"), Some(by)),
            Class::Staff { user, .. } => (Some(*user), Some("staff"), Some(BY_GOOGLE_ID)),
            Class::OtherUser { user, .. } => (Some(*user), Some("other_user"), Some(BY_GOOGLE_ID)),
            Class::Unregistered | Class::Guest | Class::NotRegistered => (None, None, None),
        }
    }
}

/// A student's stay, from every participant placed as her.
#[derive(Clone, Debug, Default)]
pub struct Stay {
    pub intervals: Vec<Interval>,
    pub seconds: i64,
    pub first: Option<DateTime<Utc>>,
    pub last: Option<DateTime<Utc>>,
    pub open: bool,
    pub by: Option<&'static str>,
}

/// The reading of one حلقة from the stored lists.
#[derive(Clone, Debug)]
pub struct Eval {
    pub facts: MeetFacts,
    pub seats: Vec<SeatRow>,
    pub parts: Vec<(PartRow, Class)>,
    pub stays: HashMap<Uuid, Stay>,
    pub teacher_recognised: bool,
    pub meetings: usize,
    pub held: i64,
}

#[derive(sqlx::FromRow)]
struct UserBySub {
    id: Uuid,
    google_sub: String,
    role: String,
    full_name: String,
    supervises: bool,
}

/// Rank of a written status: a later reading never lowers it.
fn rank(s: Option<&str>) -> i8 {
    match s {
        Some("present") => 3,
        Some("late") => 2,
        Some("absent") => 1,
        _ => 0,
    }
}

fn by_priority(b: &str) -> u8 {
    match b {
        BY_GOOGLE_ID => 0,
        BY_REMEMBERED => 1,
        _ => 2,
    }
}

/// Places everyone and sums the stays, from what is stored.
pub async fn evaluate(conn: &mut PgConnection, facts: MeetFacts) -> Result<Eval, sqlx::Error> {
    let parts: Vec<PartRow> = sqlx::query_as(
        "SELECT id, conference_record, kind, google_user_id, display_name, first_joined_at, last_left_at, \
         intervals, matched_user_id, matched_as, resolution FROM meet_participants \
         WHERE session_id = $1 ORDER BY first_joined_at NULLS LAST, id",
    )
    .bind(facts.id)
    .fetch_all(&mut *conn)
    .await?;
    let seats: Vec<SeatRow> = sqlx::query_as(&format!(
        "SELECT sa.student_id, u.name, {full} AS full_name, sa.status, sa.marked_by, sa.attendance_source, \
         sa.joined_at, sa.meet_first_joined_at, u.google_sub, \
         (SELECT MIN(h.hit_at) FROM join_link_hits h WHERE h.session_id = sa.session_id AND h.user_id = sa.student_id \
            AND h.outcome IN ('enter', 'wait_start') AND h.mode = 'google_meet') AS opened_link_at \
         FROM session_attendance sa JOIN users u ON u.id = sa.student_id \
         WHERE sa.session_id = $1 ORDER BY {full}",
        full = crate::name_parts::sql_full_name("u.")
    ))
    .bind(facts.id)
    .fetch_all(&mut *conn)
    .await?;

    // Row 1: the account that owns the room(s) and her own sign-in account;
    // row 3: accounts remembered for this series.
    let mut teacher_subs: HashSet<String> = sqlx::query_scalar::<_, String>(
        "SELECT gc.google_sub FROM google_credentials gc WHERE gc.google_sub IS NOT NULL AND (gc.user_id = $2 \
           OR gc.user_id IN (SELECT ms.owner_id FROM meet_spaces ms WHERE ms.session_id = $1 \
              OR (ms.session_id IS NULL AND ms.room_id = $3))) \
         UNION SELECT u.google_sub FROM users u WHERE u.id = $2 AND u.google_sub IS NOT NULL",
    )
    .bind(facts.id)
    .bind(facts.teacher_id)
    .bind(facts.room_id)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();
    let identities: Vec<(String, Uuid, String)> = sqlx::query_as(
        "SELECT google_user_id, user_id, known_as FROM meet_identities WHERE room_id = $1",
    )
    .bind(facts.room_id)
    .fetch_all(&mut *conn)
    .await?;
    let seat_ids: HashSet<Uuid> = seats.iter().map(|s| s.student_id).collect();
    let mut remembered_teacher: HashSet<String> = HashSet::new();
    let mut remembered: HashMap<String, Uuid> = HashMap::new();
    for (gid, user, known_as) in identities {
        if known_as == "teacher" && user == facts.teacher_id {
            remembered_teacher.insert(gid);
        } else if known_as == "student" && seat_ids.contains(&user) {
            remembered.insert(gid, user);
        }
    }
    teacher_subs.retain(|s| !s.is_empty());
    let student_by_sub: HashMap<&str, Uuid> = seats
        .iter()
        .filter_map(|s| s.google_sub.as_deref().map(|g| (g, s.student_id)))
        .collect();
    let gids: Vec<String> = parts
        .iter()
        .filter_map(|p| p.google_user_id.clone())
        .collect();
    let users: Vec<UserBySub> = sqlx::query_as(&format!(
        "SELECT u.id, u.google_sub, u.role::text AS role, {full} AS full_name, \
         EXISTS (SELECT 1 FROM teacher_supervision ts WHERE ts.teacher_id = $2 AND ts.supervisor_id = u.id) AS supervises \
         FROM users u WHERE u.google_sub = ANY($1)",
        full = crate::name_parts::sql_full_name("u.")
    ))
    .bind(&gids)
    .bind(facts.teacher_id)
    .fetch_all(&mut *conn)
    .await?;
    let user_by_sub: HashMap<&str, &UserBySub> =
        users.iter().map(|u| (u.google_sub.as_str(), u)).collect();

    let mut placed = Vec::with_capacity(parts.len());
    for p in parts {
        let class = match (
            p.resolution.as_deref(),
            p.matched_as.as_deref(),
            p.matched_user_id,
        ) {
            (Some("not_registered"), _, _) => Class::NotRegistered,
            (Some("assigned"), Some("teacher"), _) => Class::Teacher { by: BY_TEACHER },
            (Some("assigned"), _, Some(id)) if seat_ids.contains(&id) => {
                Class::Student { id, by: BY_TEACHER }
            }
            _ => place(
                &p,
                &teacher_subs,
                &remembered_teacher,
                &student_by_sub,
                &remembered,
                &user_by_sub,
                facts.teacher_id,
            ),
        };
        placed.push((p, class));
    }

    let mut stays: HashMap<Uuid, Stay> = HashMap::new();
    let mut teacher_iv: Vec<Interval> = Vec::new();
    let mut everyone_iv: Vec<Interval> = Vec::new();
    let mut teacher_recognised = false;
    let mut records: HashSet<&str> = HashSet::new();
    for (p, class) in &placed {
        records.insert(p.conference_record.as_str());
        let iv = p.intervals();
        everyone_iv.extend(iv.iter().copied());
        match class {
            Class::Teacher { .. } => {
                teacher_recognised = true;
                teacher_iv.extend(iv);
            }
            Class::Student { id, by } => {
                let s = stays.entry(*id).or_default();
                s.intervals.extend(iv);
                if s.by.is_none_or(|b| by_priority(by) < by_priority(b)) {
                    s.by = Some(by);
                }
            }
            _ => {}
        }
    }
    for s in stays.values_mut() {
        s.intervals = mr::merge(&s.intervals);
        s.seconds = mr::union_seconds(&s.intervals);
        s.first = mr::first_start(&s.intervals);
        s.last = mr::last_end(&s.intervals);
        s.open = s.intervals.iter().any(|i| i.open);
    }
    let last_leaving = if teacher_recognised {
        mr::last_end(&teacher_iv)
    } else {
        mr::last_end(&everyone_iv)
    };
    let held = mr::held_seconds(
        facts.held_from(),
        last_leaving,
        facts.window(),
        facts.duration_minutes,
    );
    let meetings = records.len();
    Ok(Eval {
        facts,
        seats,
        parts: placed,
        stays,
        teacher_recognised,
        meetings,
        held,
    })
}

/// Rows 1 to 7 of 5.9.2 for an undecided participant.
fn place(
    p: &PartRow,
    teacher_subs: &HashSet<String>,
    remembered_teacher: &HashSet<String>,
    student_by_sub: &HashMap<&str, Uuid>,
    remembered: &HashMap<String, Uuid>,
    user_by_sub: &HashMap<&str, &UserBySub>,
    teacher_id: Uuid,
) -> Class {
    if !p.signed_in() {
        return Class::Guest;
    }
    let gid = p.google_user_id.as_deref().unwrap_or_default();
    if teacher_subs.contains(gid) {
        return Class::Teacher { by: BY_GOOGLE_ID };
    }
    if let Some(id) = student_by_sub.get(gid) {
        return Class::Student {
            id: *id,
            by: BY_GOOGLE_ID,
        };
    }
    if remembered_teacher.contains(gid) {
        return Class::Teacher { by: BY_REMEMBERED };
    }
    if let Some(id) = remembered.get(gid) {
        return Class::Student {
            id: *id,
            by: BY_REMEMBERED,
        };
    }
    let platform = |u: &UserBySub| {
        crate::authz::Role::parse(&u.role).filter(|r| {
            matches!(
                r,
                crate::authz::Role::Admin | crate::authz::Role::PlatformStaff
            )
        })
    };
    match user_by_sub.get(gid) {
        Some(u) if u.id == teacher_id => Class::Teacher { by: BY_GOOGLE_ID },
        Some(u) if u.supervises || platform(u).is_some() => Class::Staff {
            user: u.id,
            name: u.full_name.clone(),
            kind: match platform(u) {
                Some(r) if !u.supervises => r.key().into(),
                _ => "supervisor".into(),
            },
        },
        Some(u) => Class::OtherUser {
            user: u.id,
            name: u.full_name.clone(),
        },
        None => Class::Unregistered,
    }
}

impl Eval {
    pub fn min_seconds(&self) -> i64 {
        mr::min_seconds(self.held, self.facts.min_percent)
    }

    fn meets(&self, stay: &Stay) -> bool {
        mr::meets_minimum(stay.seconds, self.held, self.facts.min_percent)
    }

    /// The status the numbers give a student who stayed the minimum. Her
    /// arrival is her first joining in Meet; on a حلقة switched to Meet midway
    /// it is the earliest of that and her entry into the Afifa room before
    /// the switch (AF-030: one arrival, whichever way it came).
    fn status_of(&self, stay: &Stay, seat: &SeatRow) -> Option<Status> {
        if !self.meets(stay) {
            return None;
        }
        let mut first = stay.first?;
        if self.facts.switched_at().is_some() {
            if let Some(j) = seat.joined_at {
                first = first.min(j);
            }
        }
        Some(mr::arrival_status(
            first,
            self.facts.scheduled_at,
            self.facts.started_at,
            self.facts.late_after,
        ))
    }

    /// Undecided participants of rows 5 to 7.
    pub fn unknown_count(&self) -> usize {
        self.parts.iter().filter(|(_, c)| c.unknown()).count()
    }

    /// Students under the minimum whose row is still undecided.
    fn short_stays(&self) -> usize {
        self.seats
            .iter()
            .filter(|s| {
                s.status.is_none()
                    && self
                        .stays
                        .get(&s.student_id)
                        .is_some_and(|st| st.seconds > 0)
            })
            .count()
    }

    fn undecided(&self) -> usize {
        self.seats.iter().filter(|s| s.status.is_none()).count()
    }
}

// ---------------------------------------------------------------------------
// Writing (5.9.4)
// ---------------------------------------------------------------------------

/// What [`apply`] wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub written: usize,
    pub facts_only: usize,
}

/// Writes the rows the numbers decide and keeps who-is-who on the stored
/// participants. Inside the caller's transaction, the session row locked.
/// Nothing is written on a cancelled حلقة or one closed as «لم تُعقد».
pub async fn apply(
    conn: &mut PgConnection,
    ev: &Eval,
    now: DateTime<Utc>,
) -> Result<Applied, sqlx::Error> {
    let mut out = Applied::default();
    for (p, class) in &ev.parts {
        if p.resolution.is_some() {
            continue;
        }
        let (user, as_, by) = class.stored(ev.facts.teacher_id);
        sqlx::query(
            "UPDATE meet_participants SET matched_user_id = $2, matched_as = $3, matched_by = $4 \
             WHERE id = $1 AND resolution IS NULL",
        )
        .bind(p.id)
        .bind(user)
        .bind(as_)
        .bind(by)
        .execute(&mut *conn)
        .await?;
    }
    if ev.facts.cancelled() || ev.facts.not_held_reason.is_some() || !ev.facts.is_read() {
        return Ok(out);
    }
    for seat in &ev.seats {
        let Some(stay) = ev.stays.get(&seat.student_id) else {
            continue;
        };
        let seconds = i32::try_from(stay.seconds).unwrap_or(i32::MAX);
        let by = stay.by.unwrap_or(BY_GOOGLE_ID);
        let last = if stay.open { None } else { stay.last };
        let by_system = seat.marked_by.is_none();
        let new = if by_system {
            ev.status_of(stay, seat)
        } else {
            None
        };
        match new {
            Some(st) if rank(Some(st.as_str())) > rank(seat.status.as_deref()) => {
                // present / late, final at once. `joined_at` keeps an earlier
                // arrival (AF-030's opening of the link) and is set otherwise;
                // the status changes in the same statement, so migration 077's
                // "first join sends a decided row back" never fires here.
                sqlx::query(
                    "UPDATE session_attendance SET status = $3, joined_at = COALESCE(joined_at, $4), \
                     present_seconds = $5, meet_first_joined_at = $4, meet_last_left_at = $6, matched_by = $7, \
                     attendance_source = $8, marked_by = NULL, marked_at = $9 \
                     WHERE session_id = $1 AND student_id = $2 AND marked_by IS NULL",
                )
                .bind(ev.facts.id)
                .bind(seat.student_id)
                .bind(st.as_str())
                .bind(stay.first)
                .bind(seconds)
                .bind(last)
                .bind(by)
                .bind(SOURCE)
                .bind(now)
                .execute(&mut *conn)
                .await?;
                out.written += 1;
            }
            _ => {
                // Only Google's facts: a row a person set, a written row that
                // would not be raised, or a stay under the minimum.
                sqlx::query(
                    "UPDATE session_attendance SET present_seconds = $3, meet_first_joined_at = $4, \
                     meet_last_left_at = $5, matched_by = $6 WHERE session_id = $1 AND student_id = $2",
                )
                .bind(ev.facts.id)
                .bind(seat.student_id)
                .bind(seconds)
                .bind(stay.first)
                .bind(last)
                .bind(by)
                .execute(&mut *conn)
                .await?;
                out.facts_only += 1;
            }
        }
    }
    Ok(out)
}

/// SQL: the sheet of `$1` is open by AF-024's rule at `$2` (a confirmed
/// series of a published مقرر, ended, with students, not resolved). Free
/// halaqat are never open: their rows are written, the sheet never
/// confirms itself.
async fn open_by_af024(
    conn: &mut PgConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(&format!(
        "SELECT EXISTS (SELECT 1 FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         WHERE s.id = $1 AND {open})",
        open = super::open_where("$2")
    ))
    .bind(id)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
}

/// The four conditions of 5.9.4 (and the fifth when
/// `meet_self_confirm_absent` is off).
pub fn may_confirm_itself(ev: &Eval, absent_allowed: bool) -> bool {
    ev.meetings > 0
        && ev.teacher_recognised
        && ev.unknown_count() == 0
        && ev.short_stays() == 0
        && (absent_allowed || ev.undecided() == 0)
}

/// Writes the undecided rows as absent (marked by nobody), confirms the sheet
/// with `how`, and settles AF-024's chase. Returns (present, absent).
async fn confirm_by_system(
    conn: &mut PgConnection,
    ev: &Eval,
    how: &str,
    now: DateTime<Utc>,
) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query(
        "UPDATE session_attendance SET status = 'absent', attendance_source = $2, marked_by = NULL, marked_at = $3 \
         WHERE session_id = $1 AND status IS NULL",
    )
    .bind(ev.facts.id)
    .bind(SOURCE)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE sessions SET attendance_confirmed_at = COALESCE(attendance_confirmed_at, $2), \
         attendance_confirmed_how = COALESCE(attendance_confirmed_how, $3) WHERE id = $1",
    )
    .bind(ev.facts.id)
    .bind(now)
    .bind(how)
    .execute(&mut *conn)
    .await?;
    super::settle_chase(conn, ev.facts.id, now).await?;
    sqlx::query_as(
        "SELECT COUNT(*) FILTER (WHERE status IN ('present', 'late')), COUNT(*) FILTER (WHERE status = 'absent') \
         FROM session_attendance WHERE session_id = $1",
    )
    .bind(ev.facts.id)
    .fetch_one(&mut *conn)
    .await
}

/// After a reading: the sheet confirms itself when 5.9.4 holds, and the
/// أميرة gets one line in the app. `true` when it did.
async fn maybe_confirm_itself(
    conn: &mut PgConnection,
    ev: &Eval,
    absent_allowed: bool,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    if ev.facts.confirmed_at.is_some() || !may_confirm_itself(ev, absent_allowed) {
        return Ok(false);
    }
    if !open_by_af024(conn, ev.facts.id, now).await? {
        return Ok(false);
    }
    let (present, absent) = confirm_by_system(conn, ev, HOW_AUTO_MATCHED, now).await?;
    in_app::notify(
        conn,
        ev.facts.teacher_id,
        in_app::KIND_MEET_ATTENDANCE_AUTO_CONFIRMED,
        json!({ "session_id": ev.facts.id, "room_id": ev.facts.room_id, "present": present, "absent": absent }),
        Some(&format!("meet_attendance_auto_confirmed:{}", ev.facts.id)),
        now,
    )
    .await?;
    Ok(true)
}

// ---------------------------------------------------------------------------
// The reader (60 s)
// ---------------------------------------------------------------------------

/// What one reading did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOutcome {
    Found { written: usize, confirmed: bool },
    Empty,
    Failed,
    Skipped,
}

/// How a reading is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadMode {
    /// The job, on its schedule: may confirm the sheet by itself.
    Scheduled,
    /// «أعيدي الجلب من Google»: reads now; an empty answer or a refusal
    /// changes nothing.
    Refetch,
}

/// Reads one حلقة from Google and writes what the numbers decide.
pub async fn read_session(
    state: &AppState,
    id: Uuid,
    mode: ReadMode,
    now: DateTime<Utc>,
) -> Result<ReadOutcome, sqlx::Error> {
    let settings = gsettings::load(&state.db).await?;
    if !settings.meet_attendance_enabled {
        return Ok(ReadOutcome::Skipped);
    }
    let mut c = state.db.acquire().await?;
    let Some(f) = load_facts(&mut c, id, false).await? else {
        return Ok(ReadOutcome::Skipped);
    };
    drop(c);
    if f.cancelled() {
        return Ok(ReadOutcome::Skipped);
    }
    let fetched = fetch(state, &f).await?;

    let mut tx = state.db.begin().await?;
    let Some(f) = load_facts(&mut tx, id, true).await? else {
        return Ok(ReadOutcome::Skipped);
    };
    let end = f.end();
    let outcome = match fetched {
        Fetch::Found { records, expire } => {
            store(&mut tx, &f, &records, now).await?;
            // The next reading asks Google again (late arrivals at +35).
            state
                .meet_reading
                .forget(records.iter().map(|r| r.name.as_str()));
            let next = match mode {
                ReadMode::Scheduled => mr::after_found(end, now),
                // A fetch by hand does not move the job's schedule.
                ReadMode::Refetch if f.is_read() => f.next_at.map_or(Next::Done, Next::At),
                ReadMode::Refetch => mr::after_found(end, now),
            };
            sqlx::query(
                "UPDATE sessions SET meet_attendance_state = 'read', meet_attendance_read_at = $2, \
                 meet_records_expire_at = GREATEST(meet_records_expire_at, $3), meet_attendance_next_at = $4, \
                 meet_attendance_failures = 0 WHERE id = $1",
            )
            .bind(id)
            .bind(now)
            .bind(expire)
            .bind(next_at(next))
            .execute(&mut *tx)
            .await?;
            let f = load_facts(&mut tx, id, false).await?.unwrap_or(f);
            let ev = evaluate(&mut tx, f).await?;
            let applied = apply(&mut tx, &ev, now).await?;
            let confirmed = if mode == ReadMode::Scheduled {
                let ev = evaluate(&mut tx, ev.facts.clone()).await?;
                maybe_confirm_itself(&mut tx, &ev, settings.meet_self_confirm_absent, now).await?
            } else {
                false
            };
            ReadOutcome::Found {
                written: applied.written,
                confirmed,
            }
        }
        Fetch::Empty if mode == ReadMode::Refetch => ReadOutcome::Empty,
        Fetch::Empty => {
            let tries = f.tries.saturating_add(1);
            let (state_after, next) = match mr::after_empty(end, tries, now) {
                Next::At(at) => (
                    f.state
                        .clone()
                        .filter(|s| s == STATE_READ)
                        .unwrap_or(STATE_PENDING.into()),
                    Some(at),
                ),
                Next::Done if f.is_read() => (STATE_READ.to_string(), None),
                Next::Done => (STATE_NONE.to_string(), None),
            };
            sqlx::query(
                "UPDATE sessions SET meet_attendance_state = $2, meet_attendance_next_at = $3, \
                 meet_attendance_tries = $4, meet_attendance_failures = 0 WHERE id = $1",
            )
            .bind(id)
            .bind(&state_after)
            .bind(next)
            .bind(tries)
            .execute(&mut *tx)
            .await?;
            ReadOutcome::Empty
        }
        Fetch::Failed {
            error: e,
            progressed,
        } => {
            // Fix pass 1 (review 3): backed off (5, 10, 20 … minutes, at most
            // 2 hours), never the next run; a try that got further than the
            // one before starts the back-off again.
            let failures = if progressed {
                1
            } else {
                f.failures.saturating_add(1)
            };
            tracing::warn!(session = %id, error = %e, failures, progressed, "Meet attendance reading failed; backing off");
            if mode == ReadMode::Scheduled {
                let (state_after, next) = match mr::after_failure(end, failures, now) {
                    Next::At(at) => (
                        f.state
                            .clone()
                            .filter(|s| s == STATE_READ)
                            .unwrap_or(STATE_PENDING.into()),
                        Some(at),
                    ),
                    Next::Done if f.is_read() => (STATE_READ.to_string(), None),
                    Next::Done => (STATE_NONE.to_string(), None),
                };
                sqlx::query(
                    "UPDATE sessions SET meet_attendance_state = $2, meet_attendance_next_at = $3, \
                     meet_attendance_failures = $4 WHERE id = $1",
                )
                .bind(id)
                .bind(&state_after)
                .bind(next)
                .bind(failures)
                .execute(&mut *tx)
                .await?;
            }
            ReadOutcome::Failed
        }
    };
    tx.commit().await?;
    Ok(outcome)
}

fn next_at(n: Next) -> Option<DateTime<Utc>> {
    match n {
        Next::At(at) => Some(at),
        Next::Done => None,
    }
}

/// What one run of the reader did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReaderCounts {
    pub read: usize,
    pub empty: usize,
    pub failed: usize,
    pub confirmed: usize,
}

/// The reader job: every حلقة due a reading at `now`. A حلقة in a Google-made
/// room is found by the clock (scheduled end + 5 minutes, state not set), and
/// B2's early end (`waiting`, `next_at` = the end) brings it forward.
pub async fn run_reader(state: &AppState, now: DateTime<Utc>) -> Result<ReaderCounts, sqlx::Error> {
    let mut counts = ReaderCounts::default();
    if !gsettings::load(&state.db).await?.meet_attendance_enabled {
        return Ok(counts);
    }
    // AF-030's admin switch off: every حلقة runs in the Afifa room, so none
    // is found by the clock (one already being read goes on).
    let delivery = crate::join_link::meet_delivery_enabled_or_default(&state.db).await;
    let first = format!(
        "s.scheduled_at + make_interval(mins => s.duration_minutes + {})",
        mr::FIRST_READING_MINUTES
    );
    let ids: Vec<Uuid> = sqlx::query_scalar(&format!(
        "SELECT s.id FROM sessions s JOIN rooms r ON r.id = s.room_id \
         WHERE s.status::text <> 'cancelled' AND {HAS_SPACE_SQL} AND ( \
           ($2 AND s.meet_attendance_state IS NULL AND {GOOGLE_MADE_SQL} \
              AND COALESCE(s.venue, r.venue, 'livekit') = 'google_meet' \
              AND LEAST(COALESCE(s.meet_attendance_next_at, {first}), {first}) <= $1 \
              AND s.scheduled_at + make_interval(mins => s.duration_minutes) > $1 - make_interval(days => {back})) \
           OR (s.meet_attendance_state IN ('{STATE_PENDING}', '{STATE_WAITING}') \
              AND COALESCE(s.meet_attendance_next_at, {first}) <= $1) \
           OR (s.meet_attendance_state = '{STATE_READ}' AND s.meet_attendance_next_at <= $1)) \
         ORDER BY s.scheduled_at LIMIT {READER_BATCH}",
        back = READER_LOOKBACK_DAYS,
    ))
    .bind(now)
    .bind(delivery)
    .fetch_all(&state.db)
    .await?;
    for id in ids {
        // One حلقة's database error does not stop the others.
        match read_session(state, id, ReadMode::Scheduled, now).await {
            Ok(ReadOutcome::Found { confirmed, .. }) => {
                counts.read += 1;
                counts.confirmed += usize::from(confirmed);
            }
            Ok(ReadOutcome::Empty) => counts.empty += 1,
            Ok(ReadOutcome::Failed) => counts.failed += 1,
            Ok(ReadOutcome::Skipped) => {}
            Err(e) => {
                tracing::warn!(session = %id, error = %e, "Meet attendance reading failed (database)");
                counts.failed += 1;
            }
        }
    }
    Ok(counts)
}

// ---------------------------------------------------------------------------
// Closing by itself (5.9.6), the reminder's line, the clean-up
// ---------------------------------------------------------------------------

/// Closes the open sheets read from Google whose closing time has come
/// (`meet_attendance_auto_close_hours` after the scheduled end; 0 = never),
/// only where Google's list had the أميرة. Returns how many.
pub async fn run_auto_close(state: &AppState, now: DateTime<Utc>) -> Result<usize, sqlx::Error> {
    let settings = gsettings::load(&state.db).await?;
    let hours = settings.meet_attendance_auto_close_hours;
    if !settings.meet_attendance_enabled || hours <= 0 {
        return Ok(0);
    }
    let ids: Vec<Uuid> = sqlx::query_scalar(&format!(
        "SELECT s.id FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         WHERE s.meet_attendance_state = '{STATE_READ}' AND {open} \
         AND s.scheduled_at + make_interval(mins => s.duration_minutes) + make_interval(hours => $2::int) <= $1 \
         AND EXISTS (SELECT 1 FROM meet_participants mp WHERE mp.session_id = s.id AND mp.matched_as = 'teacher') \
         ORDER BY s.scheduled_at LIMIT 200",
        open = super::open_where("$1")
    ))
    .bind(now)
    .bind(i32::try_from(hours).unwrap_or(i32::MAX))
    .fetch_all(&state.db)
    .await?;
    let mut closed = 0;
    for id in ids {
        let mut tx = state.db.begin().await?;
        let Some(f) = load_facts(&mut tx, id, true).await? else {
            continue;
        };
        if f.confirmed_at.is_some() || f.cancelled() {
            continue;
        }
        let ev = evaluate(&mut tx, f).await?;
        apply(&mut tx, &ev, now).await?;
        // Never where Google returned nothing, and only with her account in it.
        if ev.meetings == 0 || !ev.teacher_recognised {
            tx.commit().await?;
            continue;
        }
        let unknown: Vec<Uuid> = ev
            .parts
            .iter()
            .filter(|(_, c)| c.unknown())
            .map(|(p, _)| p.id)
            .collect();
        sqlx::query(
            "UPDATE meet_participants SET resolution = 'not_registered', resolved_at = $2 \
             WHERE id = ANY($1) AND resolution IS NULL",
        )
        .bind(&unknown)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        let ev = evaluate(&mut tx, ev.facts.clone()).await?;
        confirm_by_system(&mut tx, &ev, HOW_AUTO_CLOSED, now).await?;
        if !unknown.is_empty() {
            notify_unregistered(&mut tx, &ev.facts, now).await?;
        }
        tx.commit().await?;
        closed += 1;
    }
    Ok(closed)
}

/// The notice of 5.8 point 5 to the أميرة: someone not registered was in her
/// حلقة (once per حلقة).
pub async fn notify_unregistered(
    conn: &mut PgConnection,
    f: &MeetFacts,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    in_app::notify(
        conn,
        f.teacher_id,
        in_app::KIND_MEET_ATTENDANCE_UNREGISTERED,
        json!({ "session_id": f.id, "room_id": f.room_id }),
        Some(&format!("meet_attendance_unregistered:{}", f.id)),
        now,
    )
    .await
}

/// SQL (on `sessions s`): how many students of a sheet read from Google
/// still need her decision (undecided rows), 0 otherwise.
pub const LEFT_SQL: &str = "(CASE WHEN s.meet_attendance_state = 'read' THEN \
     (SELECT COUNT(*) FROM session_attendance sl WHERE sl.session_id = s.id AND sl.status IS NULL) ELSE 0 END)";

/// AF-024's reminder to the أميرة keeps its moment (the مقرر's
/// `attendance_reminder_after_minutes` after the end); for a sheet read from
/// Google with students left, its in-app line says how many
/// (`att.meet.reminderLeft`): kind `meet_attendance_left`, once per حلقة.
pub async fn run_left_lines(pool: &PgPool, now: DateTime<Utc>) -> Result<usize, sqlx::Error> {
    let rows: Vec<(Uuid, Uuid, Uuid, i64)> = sqlx::query_as(&format!(
        "SELECT s.id, s.room_id, r.teacher_id, {LEFT_SQL} AS left_n FROM sessions s \
         JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         WHERE {open} AND s.meet_attendance_state = 'read' \
         AND s.scheduled_at + make_interval(mins => GREATEST(s.duration_minutes, 0) \
             + GREATEST(c.attendance_reminder_after_minutes, 0)) <= $1 \
         AND s.scheduled_at + make_interval(mins => GREATEST(s.duration_minutes, 0)) > $1 - interval '2 days' \
         AND NOT EXISTS (SELECT 1 FROM in_app_notifications n WHERE n.user_id = r.teacher_id \
             AND n.dedupe_key = 'meet_attendance_left:' || s.id::text) \
         ORDER BY s.scheduled_at LIMIT 500",
        open = super::open_where("$1")
    ))
    .bind(now)
    .fetch_all(pool)
    .await?;
    let mut conn = pool.acquire().await?;
    let mut n = 0;
    for (session, room, teacher, left) in rows {
        if left <= 0 {
            continue;
        }
        let key = format!("meet_attendance_left:{session}");
        let payload = json!({ "session_id": session, "room_id": room, "left": left });
        if in_app::notify(
            &mut conn,
            teacher,
            in_app::KIND_MEET_ATTENDANCE_LEFT,
            payload,
            Some(&key),
            now,
        )
        .await?
        {
            n += 1;
        }
    }
    Ok(n)
}

/// What the clean-up removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CleanupCounts {
    pub participants: u64,
    pub identities: u64,
}

/// Daily: participant rows of people who are not Afifa users, 30 days after
/// the حلقة (the count of those recorded «غير مسجّلة» stays on the حلقة);
/// remembered accounts of students who no longer hold a seat in the series,
/// and of series that ended (archived, its مقرر archived or finished).
pub async fn run_cleanup(pool: &PgPool, now: DateTime<Utc>) -> Result<CleanupCounts, sqlx::Error> {
    let cutoff = now - Duration::days(PARTICIPANT_DAYS);
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE sessions s SET meet_unregistered_count = s.meet_unregistered_count + x.n \
         FROM (SELECT mp.session_id, COUNT(*)::int AS n FROM meet_participants mp JOIN sessions s2 ON s2.id = mp.session_id \
               WHERE mp.matched_user_id IS NULL AND mp.resolution = 'not_registered' \
               AND s2.scheduled_at + make_interval(mins => s2.duration_minutes) < $1 GROUP BY mp.session_id) x \
         WHERE s.id = x.session_id",
    )
    .bind(cutoff)
    .execute(&mut *tx)
    .await?;
    let participants = sqlx::query(
        "DELETE FROM meet_participants mp USING sessions s WHERE s.id = mp.session_id \
         AND mp.matched_user_id IS NULL AND s.scheduled_at + make_interval(mins => s.duration_minutes) < $1",
    )
    .bind(cutoff)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let identities = sqlx::query(
        "DELETE FROM meet_identities mi USING rooms r LEFT JOIN courses c ON c.id = r.course_id \
         WHERE r.id = mi.room_id AND ( \
           NOT r.is_active OR c.archived_at IS NOT NULL \
           OR (c.id IS NOT NULL AND (c.teaching_ends_on + 1)::timestamp AT TIME ZONE c.timezone <= $1) \
           OR (mi.known_as = 'student' AND NOT EXISTS (SELECT 1 FROM enrollments e \
                 WHERE e.room_id = mi.room_id AND e.student_id = mi.user_id AND e.status = 'approved')))",
    )
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(CleanupCounts {
        participants,
        identities,
    })
}

/// Starts the jobs: the reader every 60 s, the closing every 10 minutes, the
/// clean-up once a day. Only when the Meet API is configured (with no Google
/// config nothing here runs, so nothing calls Google).
pub fn spawn(state: AppState) {
    if !state.config.google.meet_api_ready() {
        return;
    }
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        let mut tick: u64 = 0;
        let mut cleaned_on: Option<chrono::NaiveDate> = None;
        loop {
            interval.tick().await;
            let now = Utc::now();
            if let Err(e) = run_reader(&state, now).await {
                tracing::warn!(error = %e, "Meet attendance reader failed");
            }
            if let Err(e) = run_left_lines(&state.db, now).await {
                tracing::warn!(error = %e, "Meet attendance reminder lines failed");
            }
            if tick.is_multiple_of(10) {
                if let Err(e) = run_auto_close(&state, now).await {
                    tracing::warn!(error = %e, "Meet attendance auto-close failed");
                }
            }
            if cleaned_on != Some(now.date_naive()) {
                match run_cleanup(&state.db, now).await {
                    Ok(_) => cleaned_on = Some(now.date_naive()),
                    Err(e) => tracing::warn!(error = %e, "Meet attendance clean-up failed"),
                }
            }
            tick = tick.wrapping_add(1);
        }
    });
}

// ---------------------------------------------------------------------------
// The sheet's `meet` block (build notes 1.4)
// ---------------------------------------------------------------------------

/// Group key of an unknown participant: one account, or one typed name.
fn group_key(p: &PartRow, class: &Class) -> String {
    match (class, p.google_user_id.as_deref()) {
        (Class::OtherUser { .. } | Class::Unregistered, Some(gid)) => format!("g:{gid}"),
        _ => format!(
            "n:{}",
            mr::normalise_name(p.display_name.as_deref().unwrap_or_default())
        ),
    }
}

/// One card of the leftovers screen: `(ids, first row, class, union of times)`.
pub type UnknownGroup = (Vec<Uuid>, PartRow, Class, Vec<Interval>);

/// The unknown participants, grouped (same account, or guests with the same
/// typed name), oldest first.
pub fn unknown_groups(ev: &Eval) -> Vec<UnknownGroup> {
    let mut groups: BTreeMap<String, (usize, UnknownGroup)> = BTreeMap::new();
    for (i, (p, class)) in ev.parts.iter().enumerate() {
        if !class.unknown() {
            continue;
        }
        let (_, g) = groups
            .entry(group_key(p, class))
            .or_insert_with(|| (i, (Vec::new(), p.clone(), class.clone(), Vec::new())));
        g.0.push(p.id);
        g.3.extend(p.intervals());
    }
    let mut v: Vec<_> = groups.into_values().collect();
    v.sort_by_key(|g| g.0);
    v.into_iter()
        .map(|(_, (ids, p, c, iv))| (ids, p, c, mr::merge(&iv)))
        .collect()
}

/// The ids of the group `participant` belongs to (itself when it is not an
/// undecided unknown).
pub fn group_of(ev: &Eval, participant: Uuid) -> Option<(Vec<Uuid>, PartRow, Class)> {
    let (p, class) = ev.parts.iter().find(|(p, _)| p.id == participant)?;
    if !class.unknown() {
        return Some((vec![p.id], p.clone(), class.clone()));
    }
    let key = group_key(p, class);
    let ids = ev
        .parts
        .iter()
        .filter(|(q, c)| c.unknown() && group_key(q, c) == key)
        .map(|(q, _)| q.id)
        .collect();
    Some((ids, p.clone(), class.clone()))
}

/// The sheet's `meet` block for a حلقة held in a Google-made room (Meet in
/// effect: `meet_in_effect`, the sheet's kind), or one read before; `None`
/// otherwise (and when `meet_attendance_enabled` is off: the sheet is
/// AF-030's).
pub async fn sheet_block(
    db: &PgPool,
    session_id: Uuid,
    can_edit: bool,
    meet_in_effect: bool,
    now: DateTime<Utc>,
) -> Result<Option<Value>, sqlx::Error> {
    if !gsettings::load(db).await?.meet_attendance_enabled {
        return Ok(None);
    }
    let mut conn = db.acquire().await?;
    let Some(f) = load_facts(&mut conn, session_id, false).await? else {
        return Ok(None);
    };
    let held_in_google = f.google_made && meet_in_effect;
    if !(held_in_google || f.state.is_some()) || f.cancelled() {
        return Ok(None);
    }
    let ev = evaluate(&mut conn, f).await?;
    let f = &ev.facts;
    let read = f.is_read();
    let remaining: Vec<&SeatRow> = if read {
        ev.seats.iter().filter(|s| s.status.is_none()).collect()
    } else {
        Vec::new()
    };
    let participants: Vec<Value> = if read {
        unknown_groups(&ev)
            .into_iter()
            .map(|(ids, p, class, iv)| {
                let display = p.display_name.clone();
                let suggestion = display.as_deref().and_then(|d| {
                    let fits: Vec<&&SeatRow> = remaining
                        .iter()
                        .filter(|s| mr::name_fits(d, &s.full_name) || mr::name_fits(d, &s.name))
                        .collect();
                    (fits.len() == 1).then(
                        || json!({ "student_id": fits[0].student_id, "name": fits[0].full_name }),
                    )
                });
                let other_name = match &class {
                    Class::OtherUser { name, .. } => Some(name.clone()),
                    _ => None,
                };
                let still_in = iv.iter().any(|i| i.open);
                json!({
                    "id": ids[0],
                    "ids": ids,
                    "kind": p.kind,
                    "category": class.category(),
                    "display_name": display,
                    "other_user_name": other_name,
                    "first_joined_at": mr::first_start(&iv),
                    "last_left_at": if still_in { None } else { mr::last_end(&iv) },
                    "present_seconds": mr::union_seconds(&iv),
                    "suggestion": suggestion,
                    "can_remember": p.signed_in() && class == Class::Unregistered,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let students: Vec<Value> = remaining
        .iter()
        .map(|s| {
            let stay = ev
                .stays
                .get(&s.student_id)
                .map(|st| st.seconds)
                .filter(|x| *x > 0);
            json!({
                "student_id": s.student_id,
                "name": s.full_name,
                "reason": if stay.is_some() { "short_stay" } else { "not_seen" },
                "present_seconds": stay,
                "opened_link_at": s.opened_link_at,
                "proposed": "absent",
            })
        })
        .collect();
    let mut staff: Vec<Value> = Vec::new();
    let mut seen: HashSet<Uuid> = HashSet::new();
    for (_, class) in &ev.parts {
        if let Class::Staff { user, name, kind } = class {
            if seen.insert(*user) {
                staff.push(json!({ "name": name, "kind": kind }));
            }
        }
    }
    let not_registered = ev
        .parts
        .iter()
        .filter(|(_, c)| *c == Class::NotRegistered)
        .count();
    let recognised = ev
        .seats
        .iter()
        .filter(|s| matches!(s.status.as_deref(), Some("present") | Some("late")))
        .count();
    let next_try = match f.state.as_deref() {
        None => Some(
            f.next_at
                .unwrap_or(f.end() + Duration::minutes(mr::FIRST_READING_MINUTES)),
        ),
        Some(STATE_NONE) => None,
        _ => f.next_at,
    };
    let can_refetch = can_edit && now >= f.scheduled_at && !f.records_expired(now);
    Ok(Some(json!({
        "state": f.sheet_state(),
        "next_try_at": next_try,
        "read_at": f.read_at,
        "records_expire_at": f.expire_at,
        "confirmed_how": f.confirmed_how,
        "held_seconds": if read { Some(ev.held) } else { None },
        "min_seconds": if read { Some(ev.min_seconds()) } else { None },
        "summary": if read { json!({ "recognised": recognised, "total": ev.seats.len() }) } else { Value::Null },
        "participants": participants,
        "students": students,
        "staff_visitors": staff,
        "unregistered_count": i64::from(f.unregistered_count) + i64::try_from(not_registered).unwrap_or(0),
        "teacher_recognised": ev.teacher_recognised,
        "can_refetch": can_refetch,
    })))
}

/// The sheet's state is "read": AF-030's proposal from the link openings no
/// longer applies (an undecided student was not in the room: «غائبة»).
pub async fn read_for_sheet(db: &PgPool, session_id: Uuid) -> Result<bool, sqlx::Error> {
    if !gsettings::load(db).await?.meet_attendance_enabled {
        return Ok(false);
    }
    let state: Option<Option<String>> =
        sqlx::query_scalar("SELECT meet_attendance_state FROM sessions WHERE id = $1")
            .bind(session_id)
            .fetch_optional(db)
            .await?;
    Ok(state.flatten().as_deref() == Some(STATE_READ))
}

// ---------------------------------------------------------------------------
// The actions of the leftovers screen (5.9.5, 5.9.7)
// ---------------------------------------------------------------------------

/// A refusal of an action: `(status, code)`.
pub type Refusal = (u16, &'static str);

/// Loads the حلقة locked and evaluated for an action; refuses a sheet that
/// is not read from Google.
async fn action_eval(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Result<Eval, Refusal>, sqlx::Error> {
    let Some(f) = load_facts(conn, id, true).await? else {
        return Ok(Err((404, "not_found")));
    };
    if f.cancelled() {
        return Ok(Err((409, "session_cancelled")));
    }
    if !f.is_read() {
        return Ok(Err((409, "meet_not_read")));
    }
    Ok(Ok(evaluate(conn, f).await?))
}

/// «اختاري طالبة» / «نعم، هي»: the participant (and the rest of her group)
/// is that student for this حلقة; with `remember`, a signed-in account that
/// belongs to nobody in Afifa is remembered for the series (row 3).
pub async fn assign(
    db: &PgPool,
    actor: Uuid,
    session_id: Uuid,
    participant: Uuid,
    student: Uuid,
    remember: bool,
    now: DateTime<Utc>,
) -> Result<Result<(), Refusal>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let ev = match action_eval(&mut tx, session_id).await? {
        Ok(ev) => ev,
        Err(r) => return Ok(Err(r)),
    };
    let Some((ids, p, class)) = group_of(&ev, participant) else {
        return Ok(Err((404, "not_found")));
    };
    if !class.unknown() {
        return Ok(Err((409, "participant_not_unknown")));
    }
    if !ev.seats.iter().any(|s| s.student_id == student) {
        return Ok(Err((400, "attendance_unknown_student")));
    }
    sqlx::query(
        "UPDATE meet_participants SET resolution = 'assigned', matched_user_id = $2, matched_as = 'student', \
         matched_by = 'teacher', resolved_by = $3, resolved_at = $4 WHERE id = ANY($1)",
    )
    .bind(&ids)
    .bind(student)
    .bind(actor)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if remember && p.signed_in() && class == Class::Unregistered {
        sqlx::query(
            "INSERT INTO meet_identities (room_id, google_user_id, user_id, known_as, confirmed_by, confirmed_at) \
             VALUES ($1, $2, $3, 'student', $4, $5) ON CONFLICT (room_id, google_user_id) DO UPDATE SET \
             user_id = EXCLUDED.user_id, known_as = 'student', confirmed_by = EXCLUDED.confirmed_by, \
             confirmed_at = EXCLUDED.confirmed_at",
        )
        .bind(ev.facts.room_id)
        .bind(p.google_user_id.as_deref())
        .bind(student)
        .bind(actor)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    let ev = evaluate(&mut tx, ev.facts).await?;
    apply(&mut tx, &ev, now).await?;
    tx.commit().await?;
    Ok(Ok(()))
}

/// «ليست من طالباتي»: the participant (and her group) is recorded
/// «غير مسجّلة», and the أميرة gets the notice of 5.8 point 5.
pub async fn not_mine(
    db: &PgPool,
    actor: Uuid,
    session_id: Uuid,
    participant: Uuid,
    now: DateTime<Utc>,
) -> Result<Result<(), Refusal>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let ev = match action_eval(&mut tx, session_id).await? {
        Ok(ev) => ev,
        Err(r) => return Ok(Err(r)),
    };
    let Some((ids, _, class)) = group_of(&ev, participant) else {
        return Ok(Err((404, "not_found")));
    };
    if !class.unknown() {
        return Ok(Err((409, "participant_not_unknown")));
    }
    sqlx::query(
        "UPDATE meet_participants SET resolution = 'not_registered', matched_user_id = NULL, matched_as = NULL, \
         matched_by = NULL, resolved_by = $2, resolved_at = $3 WHERE id = ANY($1)",
    )
    .bind(&ids)
    .bind(actor)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    notify_unregistered(&mut tx, &ev.facts, now).await?;
    tx.commit().await?;
    Ok(Ok(()))
}

/// «هذه أنا» (the أميرة only; the handler checks): a signed-in account that
/// belongs to nobody in Afifa is hers for the series; the held time is then
/// measured by her stay and every student's minimum follows.
pub async fn this_is_me(
    db: &PgPool,
    actor: Uuid,
    session_id: Uuid,
    participant: Uuid,
    now: DateTime<Utc>,
) -> Result<Result<(), Refusal>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let ev = match action_eval(&mut tx, session_id).await? {
        Ok(ev) => ev,
        Err(r) => return Ok(Err(r)),
    };
    if actor != ev.facts.teacher_id {
        return Ok(Err((403, "forbidden")));
    }
    let Some((ids, p, class)) = group_of(&ev, participant) else {
        return Ok(Err((404, "not_found")));
    };
    if class != Class::Unregistered || !p.signed_in() {
        return Ok(Err((409, "participant_not_unknown")));
    }
    sqlx::query(
        "INSERT INTO meet_identities (room_id, google_user_id, user_id, known_as, confirmed_by, confirmed_at) \
         VALUES ($1, $2, $3, 'teacher', $3, $4) ON CONFLICT (room_id, google_user_id) DO UPDATE SET \
         user_id = EXCLUDED.user_id, known_as = 'teacher', confirmed_by = EXCLUDED.confirmed_by, \
         confirmed_at = EXCLUDED.confirmed_at",
    )
    .bind(ev.facts.room_id)
    .bind(p.google_user_id.as_deref())
    .bind(actor)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE meet_participants SET matched_user_id = $2, matched_as = 'teacher', matched_by = 'remembered' \
         WHERE id = ANY($1) AND resolution IS NULL",
    )
    .bind(&ids)
    .bind(actor)
    .execute(&mut *tx)
    .await?;
    let ev = evaluate(&mut tx, ev.facts).await?;
    apply(&mut tx, &ev, now).await?;
    tx.commit().await?;
    Ok(Ok(()))
}

/// «ليست هي» / «تراجع»: undoes every assignment of the student in this
/// حلقة (participants back among the unknown), forgets the accounts
/// remembered for her that were seen in it, and reopens her row when the
/// reading wrote it (on a confirmed sheet it becomes absent, by the actor:
/// a confirmed sheet has no undecided row). An own account of hers is not
/// undone: the next writing places her again by it.
pub async fn not_her(
    db: &PgPool,
    who: crate::audit::Who<'_>,
    actor: Uuid,
    session_id: Uuid,
    student: Uuid,
    now: DateTime<Utc>,
) -> Result<Result<bool, Refusal>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let ev = match action_eval(&mut tx, session_id).await? {
        Ok(ev) => ev,
        Err(r) => return Ok(Err(r)),
    };
    let Some(seat) = ev.seats.iter().find(|s| s.student_id == student).cloned() else {
        return Ok(Err((400, "attendance_unknown_student")));
    };
    let assigned: Vec<Uuid> = ev
        .parts
        .iter()
        .filter(|(p, c)| {
            p.resolution.as_deref() == Some("assigned")
                && matches!(c, Class::Student { id, .. } if *id == student)
        })
        .map(|(p, _)| p.id)
        .collect();
    let remembered: Vec<String> = ev
        .parts
        .iter()
        .filter(|(_, c)| matches!(c, Class::Student { id, by } if *id == student && *by == BY_REMEMBERED))
        .filter_map(|(p, _)| p.google_user_id.clone())
        .chain(
            ev.parts
                .iter()
                .filter(|(p, _)| assigned.contains(&p.id))
                .filter_map(|(p, _)| p.google_user_id.clone()),
        )
        .collect();
    if assigned.is_empty() && remembered.is_empty() {
        return Ok(Err((409, "nothing_to_undo")));
    }
    sqlx::query(
        "UPDATE meet_participants SET resolution = NULL, matched_user_id = NULL, matched_as = NULL, matched_by = NULL, \
         resolved_by = NULL, resolved_at = NULL WHERE id = ANY($1)",
    )
    .bind(&assigned)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "DELETE FROM meet_identities WHERE room_id = $1 AND user_id = $2 AND known_as = 'student' \
         AND google_user_id = ANY($3)",
    )
    .bind(ev.facts.room_id)
    .bind(student)
    .bind(&remembered)
    .execute(&mut *tx)
    .await?;
    let mut reopened = false;
    let by_reading = seat.marked_by.is_none() && seat.attendance_source.as_deref() == Some(SOURCE);
    if by_reading {
        if ev.facts.confirmed_at.is_some() {
            // A correction of a resolved sheet by a person: AF-024's audit row.
            if seat.status.as_deref() != Some("absent") {
                let (room_name, title, seq): (String, Option<String>, Option<i32>) = sqlx::query_as(
                    "SELECT r.name, s.title, s.sequence_no FROM sessions s JOIN rooms r ON r.id = s.room_id \
                     WHERE s.id = $1",
                )
                .bind(session_id)
                .fetch_one(&mut *tx)
                .await?;
                let label = format!(
                    "{room_name} — {}",
                    super::session_label("ar", title.as_deref(), seq)
                );
                crate::audit::record(
                    &mut tx,
                    who,
                    crate::audit::Action::AttendanceChanged,
                    crate::audit::Target::session(session_id, &label),
                    json!({ "session_id": session_id, "student_id": student, "from": seat.status, "to": "absent" }),
                    None,
                )
                .await?;
            }
            sqlx::query(
                "UPDATE session_attendance SET status = 'absent', marked_by = $3, marked_at = $4, \
                 present_seconds = NULL, matched_by = NULL, meet_first_joined_at = NULL, meet_last_left_at = NULL, \
                 joined_at = CASE WHEN joined_at = meet_first_joined_at THEN NULL ELSE joined_at END \
                 WHERE session_id = $1 AND student_id = $2",
            )
            .bind(session_id)
            .bind(student)
            .bind(actor)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query(
                "UPDATE session_attendance SET status = NULL, attended = false, marked_by = NULL, marked_at = NULL, \
                 attendance_source = NULL, present_seconds = NULL, matched_by = NULL, meet_first_joined_at = NULL, \
                 meet_last_left_at = NULL, \
                 joined_at = CASE WHEN joined_at = meet_first_joined_at THEN NULL ELSE joined_at END \
                 WHERE session_id = $1 AND student_id = $2",
            )
            .bind(session_id)
            .bind(student)
            .execute(&mut *tx)
            .await?;
        }
        reopened = true;
    } else {
        sqlx::query(
            "UPDATE session_attendance SET present_seconds = NULL, matched_by = NULL, meet_first_joined_at = NULL, \
             meet_last_left_at = NULL WHERE session_id = $1 AND student_id = $2",
        )
        .bind(session_id)
        .bind(student)
        .execute(&mut *tx)
        .await?;
    }
    let ev = evaluate(&mut tx, ev.facts).await?;
    apply(&mut tx, &ev, now).await?;
    tx.commit().await?;
    Ok(Ok(reopened && ev.facts.confirmed_at.is_some()))
}

/// The sheet's save («اعتماد») inside `attendance::write`'s transaction:
/// participants still undecided are recorded «غير مسجّلة», and the sheet is
/// marked confirmed by a person (the first way stays).
pub async fn on_confirmed_by_person(
    conn: &mut PgConnection,
    session_id: Uuid,
    actor: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE sessions SET attendance_confirmed_how = COALESCE(attendance_confirmed_how, $2) WHERE id = $1",
    )
    .bind(session_id)
    .bind(HOW_TEACHER)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE meet_participants SET resolution = 'not_registered', resolved_by = $2, resolved_at = $3 \
         WHERE session_id = $1 AND resolution IS NULL AND (matched_as IS NULL OR matched_as = 'other_user')",
    )
    .bind(session_id)
    .bind(actor)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// One remembered account of a series.
#[derive(sqlx::FromRow)]
struct IdentityRow {
    google_user_id: String,
    user_id: Uuid,
    name: String,
    known_as: String,
    confirmed_at: DateTime<Utc>,
    display_name: Option<String>,
}

/// `GET /api/rooms/{id}/meet-identities`: the accounts remembered for the
/// series' students (and hers, `known_as: "teacher"`), newest first:
/// `{google_user_id, student_id, name, known_as, confirmed_at, display_name}`,
/// `display_name` being the name Google last showed for the account in the
/// series (null after the 30-day clean-up of a non-user's rows).
pub async fn identities(db: &PgPool, room_id: Uuid) -> Result<Vec<Value>, sqlx::Error> {
    let rows: Vec<IdentityRow> = sqlx::query_as(&format!(
        "SELECT mi.google_user_id, mi.user_id, {full} AS name, mi.known_as, mi.confirmed_at,          (SELECT mp.display_name FROM meet_participants mp JOIN sessions s ON s.id = mp.session_id             WHERE s.room_id = mi.room_id AND mp.google_user_id = mi.google_user_id AND mp.display_name IS NOT NULL             ORDER BY mp.first_joined_at DESC NULLS LAST LIMIT 1) AS display_name          FROM meet_identities mi JOIN users u ON u.id = mi.user_id WHERE mi.room_id = $1          ORDER BY mi.confirmed_at DESC, mi.google_user_id",
        full = crate::name_parts::sql_full_name("u.")
    ))
    .bind(room_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "google_user_id": r.google_user_id,
                "student_id": r.user_id,
                "name": r.name,
                "known_as": r.known_as,
                "confirmed_at": r.confirmed_at,
                "display_name": r.display_name,
            })
        })
        .collect())
}

/// `DELETE /api/rooms/{id}/meet-identities/{google_user_id}`; `false` when
/// there was none.
pub async fn forget_identity(
    db: &PgPool,
    room_id: Uuid,
    google_user_id: &str,
) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query("DELETE FROM meet_identities WHERE room_id = $1 AND google_user_id = $2")
            .bind(room_id)
            .bind(google_user_id)
            .execute(db)
            .await?
            .rows_affected()
            > 0,
    )
}
