// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase C: «اختاري حلقتك» and a student's own seat (study phase 2;
//! R11, R15-R17, R20, D12-D16, D22, D23; notes B3, B4, B10).
//!
//! - `GET /api/courses/current/series-choice?days=&band=&from=&to=&mode=&institution=&q=&hide_full=`
//!   (every signed-in user; the website shows it to students): the confirmed
//!   series of the current مقرر with seats left, filtered on the server, and
//!   the caller's own state in the same answer (her series, what she may do).
//!   Before the window opens the list is read-only; after it closes only her
//!   series is returned. Filters:
//!   - `days`: weekdays, comma separated, 0 = Monday … 6 = Sunday;
//!   - `band`: `morning` (start before 12:00), `afternoon` (12:00 to before
//!     17:00), `evening` (17:00 and later), in the course zone;
//!   - `from`, `to`: `HH:MM` in the course zone, both included; `from` after
//!     `to` wraps over midnight (22:00-01:00);
//!   - `mode`: `online` | `in_person`; `institution`: an institution code;
//!   - `q`: the أميرة's name (Arabic letter forms folded: أ إ آ → ا, ى → ي,
//!     ة → ه, no diacritics or tatweel);
//!   - `hide_full`: `true` hides full series.
//!
//!   `400 invalid_filter` for a bad value.
//!
//!   AF-046 (build notes 1.3): `?course_id=` picks an open مقرر; without it
//!   the مقرر of her seat among the open ones, else the current one. The
//!   answer adds `other_seat` (her seat in another مقرر of the same year) and
//!   `can_move_here` (both windows open and she may switch).
//!
//!   AF-049 (plan 4.2): under one مقرر a year (`courses.parallel` off) with
//!   two or more open, a student with no seat among them gets the one whose
//!   registration is open now, else the next to open, else the first.
//! - `GET /api/courses/{id}/series-choice` (AF-046): the same answer for one
//!   open مقرر (`404` for a مقرر that is not open).
//! - `POST /api/series/{id}/subscribe` → `201` (students): D12, D15.
//! - `POST /api/series/{id}/switch` → `200` (students): D16.
//! - `POST /api/series/{id}/leave` → `204` (students): D16.
//!
//! Refusals (`{error, code, message, …}`): `students_only` 403,
//! `university_email_required` 403, `not_a_series` 400, `not_found` 404,
//! `registration_not_open` 409 (+`opens_at`), `registration_closed` 409,
//! `series_full` 409, `already_in_series` 409 (+`series_id`,
//! `enrollment_id`), `already_enrolled` 409, `not_in_series` 409.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::api::handlers::enrollments::EnrollError;
use crate::authz::Permission;
use crate::courses::emails::{enqueue_seat_mail, SeatMail};
use crate::courses::registration::{self, OtherSeat, Seat, SeatError, SeatRefusal, Window};
use crate::courses::{self, Course};

/// A refusal of these routes: `{error, code, message}`, or a seat refusal
/// with its fields.
#[derive(Debug)]
pub enum Refusal {
    Coded(StatusCode, &'static str, &'static str),
    Seat(SeatRefusal),
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Refusal::Coded(status, code, message) => {
                (status, Json(serde_json::json!({ "error": code, "code": code, "message": message })))
                    .into_response()
            }
            Refusal::Seat(r) => r.into_response(),
        }
    }
}

impl From<EnrollError> for Refusal {
    fn from(e: EnrollError) -> Self {
        match e {
            EnrollError::Msg(status, code, message) => Refusal::Coded(status, code, message),
            EnrollError::Seat(r) => Refusal::Seat(r),
        }
    }
}

fn coded(status: StatusCode, code: &'static str, message: &'static str) -> Refusal {
    Refusal::Coded(status, code, message)
}

fn server_error() -> Refusal {
    coded(StatusCode::INTERNAL_SERVER_ERROR, "server_error", "خطأ في الخادم")
}

fn db_error(e: sqlx::Error) -> Refusal {
    tracing::error!(error = %e, "registration: database error");
    server_error()
}

fn seat_error(e: SeatError) -> Refusal {
    match e {
        SeatError::Refused(r) => Refusal::Seat(r),
        SeatError::Db(e) => db_error(e),
    }
}

fn students_only(auth: &AuthenticatedUser) -> Result<(), Refusal> {
    if auth.can(Permission::RoomJoin) {
        Ok(())
    } else {
        Err(coded(StatusCode::FORBIDDEN, "students_only", "هذا الإجراء للطالبات فقط"))
    }
}

// ─── Filters (pure) ──────────────────────────────────────────────────────

/// Morning ends at 12:00 and afternoon at 17:00 (course zone).
pub const AFTERNOON_FROM: i16 = 12 * 60;
pub const EVENING_FROM: i16 = 17 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Band {
    Morning,
    Afternoon,
    Evening,
}

impl Band {
    pub fn parse(s: &str) -> Option<Band> {
        match s.trim() {
            "morning" => Some(Band::Morning),
            "afternoon" => Some(Band::Afternoon),
            "evening" => Some(Band::Evening),
            _ => None,
        }
    }

    /// The band of a start minute (course zone).
    pub fn of(start_minute: i16) -> Band {
        if start_minute < AFTERNOON_FROM {
            Band::Morning
        } else if start_minute < EVENING_FROM {
            Band::Afternoon
        } else {
            Band::Evening
        }
    }
}

/// The time part of a filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeFilter {
    Band(Band),
    /// Both ends included; `from > to` wraps over midnight.
    FromTo(i16, i16),
}

impl TimeFilter {
    pub fn matches(self, start_minute: i16) -> bool {
        match self {
            TimeFilter::Band(b) => Band::of(start_minute) == b,
            TimeFilter::FromTo(from, to) if from <= to => (from..=to).contains(&start_minute),
            TimeFilter::FromTo(from, to) => start_minute >= from || start_minute <= to,
        }
    }
}

/// The filters of the «اختاري حلقتك» page, checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChoiceFilter {
    pub days: Vec<i16>,
    pub time: Option<TimeFilter>,
    pub mode: Option<String>,
    pub institution: Option<String>,
    /// Folded with [`fold_name`].
    pub q: Option<String>,
    pub hide_full: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ChoiceQuery {
    pub days: Option<String>,
    pub band: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub mode: Option<String>,
    pub institution: Option<String>,
    pub q: Option<String>,
    pub hide_full: Option<bool>,
    /// AF-046: the مقرر of `/api/courses/current/series-choice`.
    pub course_id: Option<Uuid>,
}

/// `HH:MM` (or `H:MM`) → minute of the day.
pub fn parse_clock(s: &str) -> Option<i16> {
    let (h, m) = s.trim().split_once(':')?;
    let h: i16 = h.parse().ok()?;
    let m: i16 = m.parse().ok()?;
    ((0..24).contains(&h) && (0..60).contains(&m) && m.to_string().len() <= 2).then_some(h * 60 + m)
}

/// Lower case, Arabic letter forms folded (أ إ آ ٱ → ا, ى → ي, ة → ه),
/// diacritics and tatweel removed, spaces collapsed.
pub fn fold_name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => out.push('ا'),
            'ى' => out.push('ي'),
            'ة' => out.push('ه'),
            'ـ' | '\u{064B}'..='\u{065F}' | '\u{0670}' => {}
            c if c.is_whitespace() => {
                if !out.ends_with(' ') && !out.is_empty() {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    out.trim_end().to_string()
}

fn non_empty(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// Checks the query; `Err("invalid_filter")` on a bad value.
pub fn parse_filter(q: &ChoiceQuery) -> Result<ChoiceFilter, &'static str> {
    const BAD: &str = "invalid_filter";
    let mut days = Vec::new();
    if let Some(list) = non_empty(&q.days) {
        for part in list.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let d: i16 = part.parse().map_err(|_| BAD)?;
            if !(0..=6).contains(&d) {
                return Err(BAD);
            }
            if !days.contains(&d) {
                days.push(d);
            }
        }
    }
    let band = match non_empty(&q.band) {
        Some(b) => Some(Band::parse(b).ok_or(BAD)?),
        None => None,
    };
    let from = match non_empty(&q.from) {
        Some(s) => Some(parse_clock(s).ok_or(BAD)?),
        None => None,
    };
    let to = match non_empty(&q.to) {
        Some(s) => Some(parse_clock(s).ok_or(BAD)?),
        None => None,
    };
    let time = match (band, from, to) {
        (Some(_), Some(_), _) | (Some(_), _, Some(_)) => return Err(BAD),
        (Some(b), None, None) => Some(TimeFilter::Band(b)),
        (None, Some(f), Some(t)) => Some(TimeFilter::FromTo(f, t)),
        (None, Some(f), None) => Some(TimeFilter::FromTo(f, 24 * 60 - 1)),
        (None, None, Some(t)) => Some(TimeFilter::FromTo(0, t)),
        (None, None, None) => None,
    };
    let mode = match non_empty(&q.mode) {
        Some(m @ (courses::DELIVERY_ONLINE | courses::DELIVERY_IN_PERSON)) => Some(m.to_string()),
        Some(_) => return Err(BAD),
        None => None,
    };
    let institution = non_empty(&q.institution).map(str::to_string);
    if institution.as_ref().is_some_and(|i| i.chars().count() > 64) {
        return Err(BAD);
    }
    let q_text = non_empty(&q.q).map(fold_name).filter(|s| !s.is_empty());
    if q_text.as_ref().is_some_and(|s| s.chars().count() > 80) {
        return Err(BAD);
    }
    Ok(ChoiceFilter { days, time, mode, institution, q: q_text, hide_full: q.hide_full.unwrap_or(false) })
}

// ─── The list ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct ChoiceRow {
    pub id: Uuid,
    pub name: String,
    pub teacher_id: Uuid,
    /// The أميرة's full display name.
    pub teacher_name: String,
    /// 0 = Monday … 6 = Sunday.
    pub weekday: i16,
    /// Minute of the day in the course zone.
    pub start_minute: i16,
    pub duration_minutes: i32,
    pub timezone: String,
    pub delivery_mode: String,
    pub institution_code: Option<String>,
    pub institution_name: Option<String>,
    pub place_name: Option<String>,
    pub max_students: i32,
    pub enrolled_count: i64,
    /// The next حلقة still to come (for her own time when her zone differs).
    pub next_session_at: Option<DateTime<Utc>>,
    pub first_session_at: Option<DateTime<Utc>>,
    /// AF-030: the stored join code, never sent as it is
    /// ([`ChoiceItem::join_code`] carries it for her own approved seat only).
    #[serde(skip)]
    #[sqlx(default)]
    pub join_code_raw: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChoiceItem {
    #[serde(flatten)]
    pub row: ChoiceRow,
    pub seats_left: i64,
    /// Shown greyed «مكتملة» (D14).
    pub full: bool,
    /// AF-030 (contract 2.2): the join code `xxxx-xxxx` of her own series once
    /// her seat is approved (`mine`); null in the list of series to choose.
    pub join_code: Option<String>,
}

impl From<ChoiceRow> for ChoiceItem {
    fn from(row: ChoiceRow) -> Self {
        let seats_left = (i64::from(row.max_students) - row.enrolled_count).max(0);
        ChoiceItem { full: seats_left == 0, seats_left, row, join_code: None }
    }
}

impl ChoiceFilter {
    pub fn matches(&self, item: &ChoiceItem) -> bool {
        let r = &item.row;
        (self.days.is_empty() || self.days.contains(&r.weekday))
            && self.time.is_none_or(|t| t.matches(r.start_minute))
            && self.mode.as_deref().is_none_or(|m| m == r.delivery_mode)
            && self.institution.as_deref().is_none_or(|i| r.institution_code.as_deref() == Some(i))
            && self.q.as_deref().is_none_or(|q| fold_name(&r.teacher_name).contains(q))
            && !(self.hide_full && item.full)
    }
}

/// The columns of a row of the list. Every signed-in user sees the confirmed
/// series of the current مقرر (D23); no student data.
fn choice_select() -> &'static str {
    "SELECT r.id, r.name, r.teacher_id, u.name AS teacher_name, \
     r.series_weekday AS weekday, r.series_start_minute AS start_minute, \
     r.series_duration_minutes AS duration_minutes, r.timezone, r.delivery_mode, r.institution_code, \
     i.name_ar AS institution_name, p.name_ar AS place_name, r.max_students, \
     (SELECT COUNT(*) FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved') AS enrolled_count, \
     (SELECT MIN(s.scheduled_at) FROM sessions s WHERE s.room_id = r.id \
        AND s.status = 'scheduled'::session_status AND s.scheduled_at >= $2) AS next_session_at, \
     (SELECT MIN(s.scheduled_at) FROM sessions s WHERE s.room_id = r.id AND s.status <> 'cancelled') \
        AS first_session_at, \
     r.join_code AS join_code_raw \
     FROM rooms r JOIN users u ON u.id = r.teacher_id \
     LEFT JOIN institutions i ON i.code = r.institution_code \
     LEFT JOIN places p ON p.id = r.place_id"
}

#[derive(Debug, Serialize)]
pub struct ChoiceCourse {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: Option<String>,
    pub academic_year: String,
    /// AF-046: the year record.
    pub academic_year_id: Uuid,
    pub timezone: String,
    pub registration_opens_at: DateTime<Utc>,
    pub registration_closes_at: DateTime<Utc>,
    pub teaching_starts_on: NaiveDate,
    pub teaching_ends_on: NaiveDate,
    pub state: &'static str,
    /// AF-049: its سورة (1..114, or null) and the آيات of it.
    pub surah: Option<i16>,
    pub ayahs_total: Option<i32>,
}

impl ChoiceCourse {
    fn of(c: &Course, now: DateTime<Utc>) -> Self {
        ChoiceCourse {
            id: c.id,
            name_ar: c.name_ar.clone(),
            name_en: c.name_en.clone(),
            academic_year: c.academic_year.clone(),
            academic_year_id: c.academic_year_id,
            timezone: c.timezone.clone(),
            registration_opens_at: c.registration_opens_at,
            registration_closes_at: c.registration_closes_at,
            teaching_starts_on: c.teaching_starts_on,
            teaching_ends_on: c.teaching_ends_on,
            state: courses::course_state(c, now).key(),
            surah: c.surah,
            ayahs_total: courses::surah::ayahs_total(c.surah),
        }
    }
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct InstitutionOption {
    pub code: String,
    pub name_ar: String,
    pub name_en: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ChoiceResponse {
    /// `null` when no مقرر is current.
    pub course: Option<ChoiceCourse>,
    pub window: Option<Window>,
    pub is_student: bool,
    /// Phase A: a student whose university e-mail check is pending cannot
    /// subscribe.
    pub university_email_required: bool,
    /// Walk fix (review 3): a student with no institution while the check is
    /// on cannot subscribe or switch until she chooses one in her profile.
    pub institution_required: bool,
    /// Her series in the current مقرر (pinned at the top; filters do not
    /// apply to it).
    pub mine: Option<ChoiceItem>,
    pub my_status: Option<String>,
    pub can_subscribe: bool,
    pub can_switch: bool,
    pub can_leave: bool,
    /// The other series, filtered; empty once the window has closed.
    pub series: Vec<ChoiceItem>,
    /// How many there are before the filters.
    pub total: usize,
    /// The institutions of the listed series (the filter's options).
    pub institutions: Vec<InstitutionOption>,
    pub now: DateTime<Utc>,
    /// AF-046: her seat in another مقرر of the same academic year (the year
    /// allows one), or null.
    pub other_seat: Option<OtherSeat>,
    /// AF-046: she may move here from `other_seat` in one step (`POST
    /// /api/series/{id}/switch`): both registration windows are open.
    pub can_move_here: bool,
}

/// AF-046: which مقرر a series-choice answer is for.
#[derive(Clone, Copy, Debug)]
pub enum ChoiceCourseSel {
    /// `/api/courses/current/series-choice` (optional `course_id`).
    Current(Option<Uuid>),
    /// `/api/courses/{id}/series-choice`.
    Course(Uuid),
}

/// The مقرر of the answer: `None` when no مقرر is current; `Err(())` when an
/// asked one is not open (`404`).
async fn choice_course(
    db: &sqlx::PgPool,
    user_id: Uuid,
    is_student: bool,
    sel: ChoiceCourseSel,
    now: DateTime<Utc>,
) -> Result<Result<Option<Course>, ()>, sqlx::Error> {
    let open = courses::open_courses(db, now).await?;
    let asked = match sel {
        ChoiceCourseSel::Course(id) | ChoiceCourseSel::Current(Some(id)) => Some(id),
        ChoiceCourseSel::Current(None) => None,
    };
    if let Some(id) = asked {
        return Ok(open.into_iter().find(|c| c.id == id).map(Some).ok_or(()));
    }
    if is_student && open.len() > 1 {
        let ids: Vec<Uuid> = open.iter().map(|c| c.id).collect();
        let mine: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT course_id FROM enrollments WHERE student_id = $1 AND course_id = ANY($2) \
             AND status IN ('pending', 'approved')",
        )
        .bind(user_id)
        .bind(&ids)
        .fetch_all(db)
        .await?;
        if let Some(c) = open.iter().find(|c| mine.contains(&c.id)) {
            return Ok(Ok(Some(c.clone())));
        }
        if !courses::settings::parallel(db).await? {
            if let Some(c) = preferred_without_seat(&open, now) {
                return Ok(Ok(Some(c.clone())));
            }
        }
    }
    Ok(Ok(open.into_iter().next()))
}

/// AF-049 (plan 4.2, contract 4): under one مقرر a year, for a student with
/// no seat among the open مقررات: the one whose registration is open now,
/// else the next to open (the earliest opening still to come). `None`: the
/// caller takes the first in the open order, as before.
pub fn preferred_without_seat(open: &[Course], now: DateTime<Utc>) -> Option<&Course> {
    open.iter()
        .find(|c| registration::window(c, now) == Window::Open)
        .or_else(|| {
            open.iter()
                .filter(|c| courses::course_state(c, now) == courses::CourseState::Preparing)
                .min_by_key(|c| c.registration_opens_at)
        })
}

/// The answer of the page for `user` at `now` for `course` (pure assembly
/// over the rows); `None` when no مقرر is current.
pub async fn choice(
    db: &sqlx::PgPool,
    user_id: Uuid,
    is_student: bool,
    filter: &ChoiceFilter,
    course: Option<Course>,
    now: DateTime<Utc>,
) -> Result<ChoiceResponse, sqlx::Error> {
    let Some(course) = course else {
        return Ok(ChoiceResponse {
            course: None,
            window: None,
            is_student,
            university_email_required: false,
            institution_required: false,
            mine: None,
            my_status: None,
            can_subscribe: false,
            can_switch: false,
            can_leave: false,
            series: Vec::new(),
            total: 0,
            institutions: Vec::new(),
            now,
            other_seat: None,
            can_move_here: false,
        });
    };
    let window = registration::window(&course, now);
    let university_email_required = is_student
        && matches!(
            crate::university_email::ensure_cleared(db, user_id).await,
            Err(crate::university_email::Error::Refused(crate::university_email::Refusal::Required))
        );
    let institution_required = is_student
        && crate::university_email::facts(db, user_id).await?.is_some_and(|f| f.institution_missing());
    let my: Option<(Uuid, String)> = if is_student {
        sqlx::query_as(
            "SELECT room_id, status FROM enrollments WHERE student_id = $1 AND course_id = $2 \
             AND status IN ('pending', 'approved') ORDER BY enrolled_at LIMIT 1",
        )
        .bind(user_id)
        .bind(course.id)
        .fetch_optional(db)
        .await?
    } else {
        None
    };
    let mine: Option<ChoiceItem> = match &my {
        Some((room_id, status)) => sqlx::query_as::<_, ChoiceRow>(&format!("{} WHERE r.id = $1", choice_select()))
            .bind(room_id)
            .bind(now)
            .fetch_optional(db)
            .await?
            .map(ChoiceItem::from)
            .map(|mut item| {
                // AF-030: the join link once her seat is approved.
                if status == "approved" {
                    item.join_code = item.row.join_code_raw.as_deref().map(crate::join_link::display);
                }
                item
            }),
        None => None,
    };
    let listable: Vec<ChoiceItem> = if window == Window::Closed {
        Vec::new()
    } else {
        sqlx::query_as::<_, ChoiceRow>(&format!(
            "{} WHERE r.course_id = $1 AND {offered} \
             ORDER BY (r.series_weekday + 1) % 7, r.series_start_minute, u.name, r.id",
            choice_select(),
            offered = courses::approval::OFFERED_SQL
        ))
        .bind(course.id)
        .bind(now)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(ChoiceItem::from)
        .filter(|i| Some(i.row.id) != my.as_ref().map(|m| m.0))
        .collect()
    };
    let total = listable.len();
    let mut codes: Vec<String> = listable.iter().filter_map(|i| i.row.institution_code.clone()).collect();
    codes.sort();
    codes.dedup();
    let institutions: Vec<InstitutionOption> = if codes.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as("SELECT code, name_ar, name_en FROM institutions WHERE code = ANY($1) ORDER BY name_ar")
            .bind(&codes)
            .fetch_all(db)
            .await?
    };
    let series: Vec<ChoiceItem> = listable.into_iter().filter(|i| filter.matches(i)).collect();
    let open = window == Window::Open && is_student;
    // AF-046: her seat in another مقرر of this year, and whether she may move
    // here from it in one step.
    let other_seat = if is_student && my.is_none() {
        let mut conn = db.acquire().await?;
        registration::seat_elsewhere_in_year(&mut conn, user_id, &course, None).await?
    } else {
        None
    };
    let other_open = match &other_seat {
        Some(o) => courses::load(db, o.course_id)
            .await?
            .is_some_and(|c| registration::window(&c, now) == Window::Open),
        None => false,
    };
    let cleared = !university_email_required && !institution_required;
    Ok(ChoiceResponse {
        course: Some(ChoiceCourse::of(&course, now)),
        window: Some(window),
        is_student,
        university_email_required,
        institution_required,
        can_move_here: open && my.is_none() && other_open && cleared,
        can_subscribe: open && my.is_none() && other_seat.is_none() && cleared,
        other_seat,
        can_switch: open && my.is_some() && !university_email_required && !institution_required,
        can_leave: open && my.is_some(),
        my_status: my.map(|m| m.1),
        mine,
        series,
        total,
        institutions,
        now,
    })
}

async fn answer_choice(
    state: &AppState,
    auth: &AuthenticatedUser,
    q: &ChoiceQuery,
    sel: ChoiceCourseSel,
) -> Result<Json<ChoiceResponse>, Refusal> {
    let filter = parse_filter(q).map_err(|code| coded(StatusCode::BAD_REQUEST, code, "قيمة تصفية غير صالحة"))?;
    let now = Utc::now();
    let is_student = auth.can(Permission::RoomJoin);
    let course = choice_course(&state.db, auth.id, is_student, sel, now)
        .await
        .map_err(db_error)?
        .map_err(|()| coded(StatusCode::NOT_FOUND, "not_found", "غير موجود"))?;
    let answer = choice(&state.db, auth.id, is_student, &filter, course, now).await.map_err(db_error)?;
    Ok(Json(answer))
}

/// `GET /api/courses/current/series-choice` (AF-046: optional `course_id`).
pub async fn series_choice(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<ChoiceQuery>,
) -> Result<Json<ChoiceResponse>, Refusal> {
    answer_choice(&state, &auth, &q, ChoiceCourseSel::Current(q.course_id)).await
}

/// AF-046: `GET /api/courses/{id}/series-choice`: one open مقرر.
pub async fn course_series_choice(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(course_id): Path<Uuid>,
    Query(q): Query<ChoiceQuery>,
) -> Result<Json<ChoiceResponse>, Refusal> {
    answer_choice(&state, &auth, &q, ChoiceCourseSel::Course(course_id)).await
}

// ─── Her seat ────────────────────────────────────────────────────────────

/// The phase A gate and "is it a course series" before any lock.
async fn before_seat(state: &AppState, auth: &AuthenticatedUser, room_id: Uuid) -> Result<(), Refusal> {
    students_only(auth)?;
    crate::api::handlers::university_email::refuse_if_pending(state, auth, room_id)
        .await
        .map_err(|g| coded(g.status, g.code, g.message))?;
    let course: Option<Option<Uuid>> = sqlx::query_scalar("SELECT course_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?;
    match course {
        None => Err(coded(StatusCode::NOT_FOUND, "not_found", "غير موجود")),
        Some(None) => Err(coded(StatusCode::BAD_REQUEST, registration::CODE_NOT_A_SERIES, "ليست سلسلة حلقات في مقرر")),
        Some(Some(_)) => Ok(()),
    }
}

async fn track(state: &AppState, auth: &AuthenticatedUser, room_id: Uuid, via: &str) {
    crate::services::product_events::track(
        &state.db,
        "student_enrolled",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({ "room_id": room_id, "via": via }),
    )
    .await;
}

/// `POST /api/series/{id}/subscribe`.
pub async fn subscribe(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<(StatusCode, Json<Seat>), Refusal> {
    before_seat(&state, &auth, room_id).await?;
    let now = Utc::now();
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let seat = registration::subscribe(&mut tx, auth.id, room_id, "self_join", now).await.map_err(seat_error)?;
    enqueue_seat_mail(&mut tx, &state.config, SeatMail::Subscribed, room_id, auth.id, None, now)
        .await
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    track(&state, &auth, room_id, "self_join").await;
    Ok((StatusCode::CREATED, Json(seat)))
}

/// `POST /api/series/{id}/switch`: to this series from hers.
pub async fn switch(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<Json<Seat>, Refusal> {
    before_seat(&state, &auth, room_id).await?;
    let now = Utc::now();
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let seat = registration::switch(&mut tx, auth.id, room_id, now).await.map_err(seat_error)?;
    enqueue_seat_mail(&mut tx, &state.config, SeatMail::Switched, room_id, auth.id, seat.left_room_id, now)
        .await
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    track(&state, &auth, room_id, registration::VIA_SWITCH).await;
    Ok(Json(seat))
}

/// `POST /api/series/{id}/leave`: inside the window.
pub async fn leave(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
) -> Result<StatusCode, Refusal> {
    students_only(&auth)?;
    crate::api::handlers::enrollments::leave_series(&state, auth.id, room_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(weekday: i16, start: i16, mode: &str, inst: Option<&str>, teacher: &str, max: i32, n: i64) -> ChoiceItem {
        ChoiceItem::from(ChoiceRow {
            id: Uuid::new_v4(),
            name: "s".into(),
            teacher_id: Uuid::nil(),
            teacher_name: teacher.into(),
            weekday,
            start_minute: start,
            duration_minutes: 60,
            timezone: "Asia/Muscat".into(),
            delivery_mode: mode.into(),
            institution_code: inst.map(str::to_string),
            institution_name: None,
            place_name: None,
            max_students: max,
            enrolled_count: n,
            next_session_at: None,
            first_session_at: None,
            join_code_raw: None,
        })
    }

    fn q(f: impl FnOnce(&mut ChoiceQuery)) -> ChoiceFilter {
        let mut query = ChoiceQuery::default();
        f(&mut query);
        parse_filter(&query).unwrap()
    }

    #[test]
    fn bands_at_their_edges_and_around_midnight() {
        assert_eq!(Band::of(0), Band::Morning);
        assert_eq!(Band::of(15), Band::Morning, "00:15 is morning");
        assert_eq!(Band::of(11 * 60 + 59), Band::Morning);
        assert_eq!(Band::of(12 * 60), Band::Afternoon);
        assert_eq!(Band::of(16 * 60 + 59), Band::Afternoon);
        assert_eq!(Band::of(17 * 60), Band::Evening);
        assert_eq!(Band::of(23 * 60 + 30), Band::Evening, "23:30 is evening");
    }

    #[test]
    fn from_to_includes_both_ends_and_wraps() {
        let t = TimeFilter::FromTo(16 * 60, 18 * 60);
        assert!(t.matches(16 * 60) && t.matches(18 * 60) && t.matches(17 * 60));
        assert!(!t.matches(18 * 60 + 1) && !t.matches(15 * 60 + 59));
        let wrap = TimeFilter::FromTo(22 * 60, 60);
        assert!(wrap.matches(23 * 60 + 30) && wrap.matches(15) && wrap.matches(60) && wrap.matches(22 * 60));
        assert!(!wrap.matches(61) && !wrap.matches(21 * 60 + 59) && !wrap.matches(12 * 60));
    }

    #[test]
    fn parse_and_refuse() {
        assert_eq!(parse_clock("07:05"), Some(425));
        assert_eq!(parse_clock("7:05"), Some(425));
        assert_eq!(parse_clock("24:00"), None);
        assert_eq!(parse_clock("12:60"), None);
        assert_eq!(parse_clock("x"), None);
        let f = q(|q| {
            q.days = Some("6, 0,6".into());
            q.band = Some("evening".into());
            q.mode = Some("in_person".into());
            q.hide_full = Some(true);
        });
        assert_eq!(f.days, vec![6, 0]);
        assert_eq!(f.time, Some(TimeFilter::Band(Band::Evening)));
        assert_eq!(f.mode.as_deref(), Some("in_person"));
        assert!(f.hide_full);
        let only_from = q(|q| q.from = Some("20:00".into()));
        assert_eq!(only_from.time, Some(TimeFilter::FromTo(1200, 1439)));
        for bad in [
            ChoiceQuery { days: Some("7".into()), ..Default::default() },
            ChoiceQuery { days: Some("x".into()), ..Default::default() },
            ChoiceQuery { band: Some("night".into()), ..Default::default() },
            ChoiceQuery { band: Some("morning".into()), from: Some("08:00".into()), ..Default::default() },
            ChoiceQuery { from: Some("8".into()), ..Default::default() },
            ChoiceQuery { mode: Some("hybrid".into()), ..Default::default() },
        ] {
            assert_eq!(parse_filter(&bad), Err("invalid_filter"), "{bad:?}");
        }
        assert_eq!(parse_filter(&ChoiceQuery::default()), Ok(ChoiceFilter::default()));
    }

    #[test]
    fn arabic_name_search_folds_letter_forms() {
        assert_eq!(fold_name("  أميرة   إبراهيم "), "اميره ابراهيم");
        assert_eq!(fold_name("مُنى"), "مني");
        assert_eq!(fold_name("آمنـــة"), "امنه");
        let f = q(|q| q.q = Some("امنة".into()));
        assert!(f.matches(&item(0, 600, "online", None, "آمنة السالمية", 15, 0)));
        assert!(!f.matches(&item(0, 600, "online", None, "مريم", 15, 0)));
    }

    #[test]
    fn each_filter_and_combined() {
        let a = item(6, 20 * 60, "online", Some("x"), "مريم", 15, 3);
        let b = item(0, 9 * 60, "in_person", Some("y"), "سارة", 15, 15);
        let c = item(2, 13 * 60, "online", Some("y"), "سارة", 15, 14);
        let all = [&a, &b, &c];
        let pick = |f: &ChoiceFilter| all.iter().filter(|i| f.matches(i)).count();
        assert_eq!(pick(&ChoiceFilter::default()), 3);
        assert_eq!(pick(&q(|q| q.days = Some("6".into()))), 1);
        assert_eq!(pick(&q(|q| q.days = Some("0,2".into()))), 2);
        assert_eq!(pick(&q(|q| q.band = Some("morning".into()))), 1);
        assert_eq!(pick(&q(|q| q.band = Some("afternoon".into()))), 1);
        assert_eq!(pick(&q(|q| q.band = Some("evening".into()))), 1);
        assert_eq!(pick(&q(|q| q.mode = Some("online".into()))), 2);
        assert_eq!(pick(&q(|q| q.institution = Some("y".into()))), 2);
        assert_eq!(pick(&q(|q| q.q = Some("سارة".into()))), 2);
        assert_eq!(pick(&q(|q| q.hide_full = Some(true))), 2);
        assert!(b.full && !c.full && c.seats_left == 1);
        let combined = q(|q| {
            q.institution = Some("y".into());
            q.q = Some("ساره".into());
            q.hide_full = Some(true);
        });
        assert_eq!(pick(&combined), 1);
        assert!(combined.matches(&c));
    }
}
