// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::entitlements::Entitlements;

#[derive(Serialize)]
pub struct UserResponse {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub role: String,
    pub profile_completion_pending: bool,
    pub gender: Option<String>,
    pub date_of_birth: Option<NaiveDate>,
    pub country: Option<String>,
    pub birth_year: Option<i16>,
    pub country_code: Option<String>,
    pub phone: Option<String>,
    pub spoken_languages: Vec<String>,
    pub qiraat_taught: Vec<String>,
    /// AF-065: `PUT /api/profile` refuses an empty `qiraat_taught` from her
    /// (`qiraat_required`); false where the field is optional or not shown.
    pub qiraat_required: bool,
    pub email_verified: bool,
    pub preferred_language: String,
    pub has_password: bool,
    /// User's preferred IANA timezone; null until set.
    pub timezone: Option<String>,
    /// AF-017: the four name parts (null until given). `name` is the short
    /// name (first + tribe) once they are saved.
    pub first_name: Option<String>,
    pub second_name: Option<String>,
    pub third_name: Option<String>,
    pub tribe_name: Option<String>,
    /// The four parts joined, or `name` while a part is missing.
    pub full_name: String,
    /// True for a non-admin with a missing part: the website asks for the
    /// four parts before anything else. Separate from `profile_completion_pending`.
    pub name_parts_pending: bool,
    /// AF-020: institution code (AF-023 `institutions` table); null until saved.
    pub university_code: Option<String>,
    /// AF-019: the permissions this user has now (`authz::Permission` names,
    /// snake_case). The website shows and hides actions from this list only;
    /// the server checks every request anyway.
    pub permissions: Vec<&'static str>,
    /// AF-019 phase 4, a teacher only: her supervisor (`{id, name}`), or
    /// `null`. The key is absent for the other roles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supervisor: Option<Option<crate::api::handlers::supervision::SupervisorRef>>,
    /// AF-024: true while this student must prove her university e-mail
    /// (the website keeps the app closed until then). Always false for staff.
    pub university_email_required: bool,
    /// AF-024: the verified university address, or the one a code was last
    /// sent to; null when none.
    pub university_email: Option<String>,
    pub university_email_verified_at: Option<DateTime<Utc>>,
}

/// Response for `GET /api/auth/me`. Flattens the user projection and the
/// resolved entitlements into a single flat object so the existing flat
/// client contract is preserved while adding `capabilities` + `quotas`.
#[derive(Serialize)]
pub struct MeResponse {
    #[serde(flatten)]
    pub user: UserResponse,
    #[serde(flatten)]
    pub entitlements: Entitlements,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct UserPublic {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub role: String,
    pub created_at: DateTime<Utc>,
    pub gender: Option<String>,
    pub country_code: Option<String>,
    /// AF-017 name parts and the full name (SQL `full_name`, `name` while a part is missing).
    pub first_name: Option<String>,
    pub second_name: Option<String>,
    pub third_name: Option<String>,
    pub tribe_name: Option<String>,
    pub full_name: String,
    /// AF-019 phase 2: the account has never signed in (`last_seen_at` is
    /// empty): staff invited by the admin until their first Google sign-in.
    pub never_signed_in: bool,
    /// AF-065 phase 2, the badges of the users page: she teaches an active
    /// halaqah; أميرات are assigned to her. Facts, whatever her role.
    pub teaches: bool,
    pub supervises: bool,
}

#[derive(Serialize)]
pub struct UserAdminDetail {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub role: String,
    pub created_at: DateTime<Utc>,
    pub profile_completion_pending: bool,
    pub gender: Option<String>,
    pub date_of_birth: Option<NaiveDate>,
    pub country: Option<String>,
    pub birth_year: Option<i16>,
    pub country_code: Option<String>,
    pub phone: Option<String>,
    pub spoken_languages: Vec<String>,
    pub qiraat_taught: Vec<String>,
    /// AF-017 name parts and the full name.
    pub first_name: Option<String>,
    pub second_name: Option<String>,
    pub third_name: Option<String>,
    pub tribe_name: Option<String>,
    pub full_name: String,
    /// AF-020: university code; null until saved.
    pub university_code: Option<String>,
    /// AF-019 phase 4, a teacher only: her supervisor, or `null`; absent
    /// for the other roles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supervisor: Option<Option<crate::api::handlers::supervision::SupervisorRef>>,
    /// AF-065 phase 2: as [`UserPublic::teaches`] and `supervises`.
    pub teaches: bool,
    pub supervises: bool,
    /// AF-024: the university e-mail check, for the admin's user page.
    pub university_email_status: UniversityEmailAdminView,
}

/// AF-024: a user's university address and its state, as the admin sees it.
#[derive(Serialize)]
pub struct UniversityEmailAdminView {
    /// The role is asked at all (students).
    pub applies: bool,
    /// She must still pass the step.
    pub required: bool,
    /// The verified address, or the one a code was last sent to.
    pub email: Option<String>,
    pub verified_at: Option<DateTime<Utc>>,
    /// The admin who confirmed it by hand (`None`: confirmed with a code).
    pub verified_by: Option<Uuid>,
    pub verified_by_name: Option<String>,
    /// Her institution's domains.
    pub domains: Vec<String>,
}

#[derive(Serialize)]
pub struct UserStatsResponse {
    pub total: i64,
    pub students: i64,
    pub teachers: i64,
    /// AF-019 phase 4: its own number (study 6.4).
    pub supervisors: i64,
    pub admins: i64,
    /// AF-031: مشرفات المنصة, their own number next to `admins`.
    pub platform_staff: i64,
}

/// Generic paginated response wrapper.
#[derive(Serialize)]
#[serde(bound = "T: Serialize")]
pub struct Paginated<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Serialize)]
pub struct SessionStatsResponse {
    pub total: i64,
    pub completed: i64,
    pub scheduled: i64,
    pub cancelled: i64,
    pub avg_attendance_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RoomFirstSession {
    pub id: Uuid,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i32,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct RoomPublic {
    pub id: Uuid,
    pub name: String,
    pub teacher_id: Uuid,
    pub teacher_name: String,
    pub max_students: i32,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub riwaya: String,
    pub halaqah_type: String,
    pub enrolled_count: i64,
    /// Total sessions rows for this room (all statuses).
    pub sessions_count: i64,
    pub is_public: bool,
    pub enrollment_open: bool,
    pub requires_approval: bool,
    pub pending_count: i64,
    pub my_status: Option<String>,
    /// Optional free-text description shown on the room overview.
    pub description: Option<String>,
    /// Optional enrollment deadline. NULL means continuous (no deadline).
    pub enrollment_deadline_at: Option<DateTime<Utc>>,
    /// When the teacher finished first-session setup; NULL = still in setup.
    pub setup_completed_at: Option<DateTime<Utc>>,
    /// Sessions with status = completed.
    pub completed_sessions_count: i64,
    /// IANA timezone for the halaqah (wall-clock for schedules / display).
    pub timezone: String,
    /// AF-009: where sessions happen, `livekit` (default) or `google_meet`.
    #[sqlx(default)]
    pub venue: Option<String>,
    /// Shown in the public halaqat feed (`/api/public/halaqat`) when also public.
    pub website_listed: bool,
    /// AF-024: the مقرر of a series (null for a free halaqah), `online` |
    /// `in_person`, `draft` | `confirmed`, and the place of a حضوري series.
    #[sqlx(default)]
    pub course_id: Option<Uuid>,
    /// AF-046: the Arabic name of that مقرر.
    #[sqlx(default)]
    pub course_name: Option<String>,
    /// AF-049: the سورة of that مقرر (1..114), null for a free room or a
    /// مقرر without one.
    #[sqlx(default)]
    pub course_surah: Option<i16>,
    #[sqlx(default)]
    pub delivery_mode: Option<String>,
    #[sqlx(default)]
    pub series_state: Option<String>,
    #[sqlx(default)]
    pub place_name: Option<String>,
    /// AF-030 (contract 2.2): the series' join code `xxxx-xxxx`, on the detail
    /// and list answers, only for the room's staff and its approved students
    /// (`authz::RoomAccess::sees_join_code`); null otherwise.
    #[sqlx(default)]
    pub join_code: Option<String>,
    /// Next (or latest) scheduled session — populated on GET detail.
    #[sqlx(skip)]
    pub first_session: Option<RoomFirstSession>,
    /// Primary active halaqah share token — populated on GET detail.
    #[sqlx(skip)]
    pub share_token: Option<String>,
    /// AF-019 phase 5: what the caller may do on this halaqah
    /// (`authz::RoomAccess::capabilities`), on the detail and list answers.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<&'static str>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MyEnrollmentStatus {
    pub status: Option<String>,
    pub enrollment_id: Option<Uuid>,
    pub enrolled_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct JoinResult {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct EnrollmentWithStatus {
    pub id: Uuid,
    pub student_id: Uuid,
    pub student_name: String,
    pub enrolled_at: DateTime<Utc>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct EnrollmentPublic {
    pub id: Uuid,
    pub student_id: Uuid,
    pub student_name: String,
    pub enrolled_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct EnrollmentCountResponse {
    pub count: i64,
    pub max: i32,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct StudentOption {
    pub id: Uuid,
    pub name: String,
}

#[derive(Serialize)]
pub struct RoomStatsResponse {
    pub total: i64,
    pub active: i64,
    pub inactive: i64,
    /// Total pending enrollment requests across rooms visible to the caller.
    pub pending_count_total: i64,
    /// Total archived (`is_active = false`) rooms visible to the caller.
    pub archived_count: i64,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct TeacherOption {
    pub id: Uuid,
    pub name: String,
    /// AF-019 phase 4: `teacher`, or `supervisor` for a supervisor who
    /// teaches (the admin's picker marks her).
    pub role: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct SessionPublic {
    pub id: Uuid,
    pub room_id: Uuid,
    pub room_name: String,
    pub teacher_id: Uuid,
    pub title: Option<String>,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i32,
    pub status: String,
    pub notes: Option<String>,
    pub recurrence_group_id: Option<Uuid>,
    pub recurrence_rule: Option<String>,
    pub schedule_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    /// AF-069: the moment it really began (AF-035), null before that. On the
    /// detail and list answers (the live banner, the room's clock).
    #[sqlx(default)]
    pub started_at: Option<DateTime<Utc>>,
    /// IANA timezone of the halaqah (for dual local-time display).
    pub room_timezone: String,
    /// AF-009: `livekit` | `google_meet` (session override, else the room's venue).
    #[sqlx(default)]
    pub venue: Option<String>,
    /// AF-009's Google Meet link. AF-030 (plan 6.4, contract 2.5): always
    /// null (kept in the answer for older pages); `has_meet_link` says
    /// whether a pasted link exists, and the join link hands it out.
    #[sqlx(default)]
    pub meet_url: Option<String>,
    /// AF-024: the week number of a course حلقة («الحلقة N» while untitled).
    #[sqlx(default)]
    pub sequence_no: Option<i32>,
    /// AF-024: the series' mode (`online` | `in_person`) and, for a حضوري
    /// حلقة, where it is held (its own place, else the series').
    #[sqlx(default)]
    pub delivery_mode: Option<String>,
    #[sqlx(default)]
    pub course_id: Option<Uuid>,
    /// AF-046: the Arabic name of that مقرر.
    #[sqlx(default)]
    pub course_name: Option<String>,
    /// AF-049: the سورة of that مقرر (1..114), null for a free room or a
    /// مقرر without one.
    #[sqlx(default)]
    pub course_surah: Option<i16>,
    #[sqlx(default)]
    pub place_name: Option<String>,
    /// AF-030: the حلقة or its series has a pasted Meet link (the link itself
    /// is never in this payload; "Meet in effect" needs the fact).
    #[sqlx(default)]
    pub has_meet_link: bool,
    /// AF-030 (contract 2.2): the series' join code `xxxx-xxxx`, only for the
    /// room's staff and its approved students
    /// ([`crate::join_link::fill_session_codes`]); null otherwise.
    #[sqlx(skip)]
    pub join_code: Option<String>,
}

/// In-progress sessions in active public rooms, with host / enrollment hints for the Live hub.
#[derive(Debug, Serialize)]
pub struct SessionLivePublicItem {
    #[serde(flatten)]
    pub session: SessionPublic,
    pub is_room_teacher: bool,
    /// Student's enrollment in this room: `approved` | `pending` | `rejected`, or `None` if not enrolled.
    pub my_enrollment_status: Option<String>,
    pub requires_approval: bool,
    pub enrollment_open: bool,
}

#[derive(Serialize)]
pub struct CreateSessionsResponse {
    pub sessions: Vec<SessionPublic>,
    pub count: usize,
}

#[derive(Serialize)]
pub struct DeleteGroupResult {
    pub deleted: i32,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct SessionAttendanceRow {
    pub student_id: Uuid,
    pub student_name: String,
    /// AF-017: the four name parts joined (the short name while a part is
    /// missing). Students get the short name here.
    #[sqlx(default)]
    pub student_full_name: String,
    pub attended: bool,
    pub attendance_note: Option<String>,
    pub joined_at: Option<DateTime<Utc>>,
    pub left_at: Option<DateTime<Utc>>,
    /// AF-009: clicks on "join" for Google Meet sessions.
    #[sqlx(default)]
    pub join_clicks: i32,
    /// AF-009: `livekit` | `meet_click` | `teacher`.
    #[sqlx(default)]
    pub attendance_source: Option<String>,
    /// AF-024 phase D: `present` | `late` | `excused` | `absent`; null =
    /// not decided yet (a student sees her own).
    #[sqlx(default)]
    pub status: Option<String>,
}

#[derive(Serialize)]
pub struct SessionDetailResponse {
    #[serde(flatten)]
    pub session: SessionPublic,
    pub attendance: Vec<SessionAttendanceRow>,
    /// AF-019 phase 5: what the caller may do on the session's halaqah
    /// (`authz::RoomAccess::capabilities`).
    pub capabilities: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct RecitationPublic {
    pub id: Uuid,
    pub student_id: Option<Uuid>,
    pub student_name: Option<String>,
    pub room_id: Option<Uuid>,
    pub room_name: Option<String>,
    pub session_id: Option<Uuid>,
    pub surah: i32,
    pub ayah_start: i32,
    pub ayah_end: i32,
    pub grade: Option<String>,
    pub teacher_notes: Option<String>,
    pub teacher_id: Option<Uuid>,
    pub teacher_name: Option<String>,
    pub recording_path: Option<String>,
    pub created_at: DateTime<Utc>,
    pub riwaya: String,
    pub turn_type: String,
    pub pages_count: Option<f64>,
    pub star_rating: Option<i16>,
    pub order_index: i32,
    pub plan_status: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct GradeCounts {
    pub excellent: i64,
    pub good: i64,
    pub needs_work: i64,
    pub weak: i64,
}

#[derive(Serialize)]
pub struct SurahCount {
    pub surah: i32,
    pub count: i64,
}

#[derive(Serialize)]
pub struct RecitationStatsResponse {
    pub total: i64,
    pub by_grade: GradeCounts,
    pub by_surah: Vec<SurahCount>,
    pub recent_count: i64,
}

#[derive(Serialize)]
pub struct SurahBestGrade {
    pub surah: i32,
    pub best_grade: Option<String>,
}

#[derive(Serialize)]
pub struct StudentProgressResponse {
    pub student_name: String,
    pub total_recitations: i64,
    pub surahs_covered: Vec<i32>,
    pub surah_best_grades: Vec<SurahBestGrade>,
    pub grade_distribution: GradeCounts,
    pub recent_recitations: i64,
    pub last_recitation_date: Option<DateTime<Utc>>,
    pub streak_days: i32,
    /// AF-049 (contract 5): her progress in the سورة of her مقرر of this
    /// year, or null (no approved seat). The keys above keep their meaning
    /// (the whole Quran, all time).
    pub course_focus: Option<CourseFocus>,
}

/// AF-049 (contract 5, plan 4.3): `course_focus` of the progress answer,
/// built by `courses::focus`. `surah` and every figure are null when the
/// مقرر has no سورة; `furthest_ayah`, `last_grade` and `last_recited_at` are
/// null while nothing is counted.
#[derive(Debug, Serialize)]
pub struct CourseFocus {
    pub course_id: Uuid,
    pub course_name: String,
    /// The year's display name.
    pub academic_year: String,
    /// The state words of the open list (`draft`, `preparing`,
    /// `registration`, `running`, `finished`, `archived`).
    pub state: &'static str,
    /// Her series (the seat's room).
    pub room_id: Option<Uuid>,
    pub room_name: Option<String>,
    pub surah: Option<i16>,
    pub ayahs_total: Option<i32>,
    pub ayahs_covered: Option<i32>,
    pub furthest_ayah: Option<i32>,
    /// Counted rows: of the مقرر's سورة, in its series, graded or completed.
    pub recitations: Option<i64>,
    pub grades: Option<GradeCounts>,
    pub last_grade: Option<String>,
    pub last_recited_at: Option<DateTime<Utc>>,
    /// Her rows of other سور in the مقرر's series (any status but planned).
    pub other_recitations: Option<i64>,
}

/// Persisted freehand stroke for a live session (`session_strokes`).
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SessionStrokePublic {
    pub id: Uuid,
    pub session_id: Uuid,
    /// `None` = board surface; `Some(n)` = mushaf page.
    pub page: Option<i32>,
    pub points: serde_json::Value,
    pub color: String,
    pub width: f32,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ErrorAnnotationPublic {
    pub id: Uuid,
    pub recitation_id: Uuid,
    pub surah: i32,
    pub ayah: i32,
    pub word_position: Option<i32>,
    pub error_severity: String,
    pub error_category: String,
    pub teacher_comment: Option<String>,
    pub annotation_kind: String,
    pub status: String,
    pub resolved_at: Option<DateTime<Utc>>,
    pub resolved_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct ErrorSummary {
    pub total_errors: i64,
    pub jali_count: i64,
    pub khafi_count: i64,
    pub by_category: Vec<CategoryCount>,
}

#[derive(Serialize, FromRow)]
pub struct CategoryCount {
    pub category: String,
    pub count: i64,
}
