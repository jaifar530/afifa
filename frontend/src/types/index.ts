// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

/**
 * The five roles (server `authz::Role`). AF-019 phase 4 adds the supervisor
 * (مشرفة الأميرات); AF-031 platform staff (مشرفة المنصة), who run the daily
 * operations under the super admin (`admin`, مدير النظام).
 */
export type Role = "student" | "teacher" | "supervisor" | "platform_staff" | "admin";

/** AF-019 phase 4: a supervisor as other answers name her. */
export interface SupervisorRef {
  id: string;
  name: string;
}

export interface User {
  id: string;
  name: string;
  email: string;
  role: Role;
  profile_completion_pending: boolean;
  gender: "male" | "female" | null;
  date_of_birth: string | null;
  country: string | null;
  birth_year: number | null;
  country_code: string | null;
  phone: string | null;
  spoken_languages: string[];
  qiraat_taught: string[];
  email_verified: boolean;
  preferred_language: string;
  /** False for Google-only accounts until they set a password. */
  has_password: boolean;
  /** IANA timezone; null until detected or set in settings. */
  timezone: string | null;
  /** AF-017: the four name parts (null until given). `name` is then first + tribe. */
  first_name: string | null;
  second_name: string | null;
  third_name: string | null;
  tribe_name: string | null;
  /** The four parts joined, or `name` while a part is missing. */
  full_name: string;
  /** Non-admin with a missing part: the name step comes before anything else. */
  name_parts_pending: boolean;
  /** AF-020: university code (`profilePolicy.ts`); null until saved. Older servers omit it. */
  university_code?: string | null;
  /**
   * AF-019: what this user may do now (server `authz` names, see
   * `lib/permissions.ts`). Only on the signed-in user (`/auth/me`, sign-in
   * answers); absent from admin user lists.
   */
  permissions?: string[];
  /**
   * AF-019 phase 4: a teacher's supervisor (`null`: none). Only on teachers
   * (`/auth/me`, the user detail); absent for other roles and older servers.
   */
  supervisor?: SupervisorRef | null;
  /**
   * AF-024: true while this student must prove her university e-mail; the
   * website keeps the app closed until then. Absent on older servers (never
   * gate on its absence).
   */
  university_email_required?: boolean;
  /** AF-024: the verified university address, or the one a code was last sent to. */
  university_email?: string | null;
  university_email_verified_at?: string | null;
}

/** AF-024: a user's university e-mail state on the admin's user page. */
export interface UniversityEmailAdminView {
  applies: boolean;
  required: boolean;
  email: string | null;
  verified_at: string | null;
  /** The admin who confirmed it by hand; null when confirmed with a code. */
  verified_by: string | null;
  verified_by_name: string | null;
  domains: string[];
}

/** Resolved entitlements from /api/auth/me. Community: empty + unlimited. */
export interface Entitlements {
  /** Pro/operational capabilities that are ON. Empty in community. */
  capabilities: string[];
  /** Numeric plan limits by key. `null` (or absent key) = unlimited. */
  quotas: Record<string, number | null>;
}

/** Full user row from admin APIs */
export interface UserPublic extends User {
  created_at: string;
  /** AF-019 phase 2: never signed in (staff invited by the admin until their first sign-in). */
  never_signed_in?: boolean;
  /** AF-024: on the user detail only (`GET /api/users/{id}`). */
  university_email_status?: UniversityEmailAdminView;
}

export interface UserStats {
  total: number;
  students: number;
  teachers: number;
  /** AF-019 phase 4. Older servers omit it. */
  supervisors?: number;
  /** AF-031: مشرفات المنصة. Older servers omit it. */
  platform_staff?: number;
  admins: number;
}

/** AF-024: `dropped` = held by the daily e-mail budget until its moment passed. */
export type NotificationStatus = "queued" | "sending" | "sent" | "failed" | "dropped";

export interface UserNotificationItem {
  id: string;
  template_key: string;
  locale: string;
  subject: string;
  status: NotificationStatus;
  retry_count: number;
  last_error: string | null;
  created_at: string;
  sent_at: string | null;
}

/** Paginated list API (users, rooms, sessions, recitations). */
export interface Paginated<T> {
  items: T[];
  total: number;
  limit: number;
  offset: number;
}

export interface SessionStats {
  total: number;
  completed: number;
  scheduled: number;
  cancelled: number;
  avg_attendance_pct: number;
}

/** Quran reading (rawī); structural mushaf data in-app uses quran-meta for hafs/warsh/qalun only — others use Hafs layout as fallback. */
export type QuranRiwaya =
  | "hafs"
  | "warsh"
  | "qalun"
  | "shubah"
  | "qunbul"
  | "bazzi"
  | "doori"
  | "susi"
  | "hisham"
  | "ibn_dhakwan"
  | "khalaf"
  | "khallad"
  | "doori_kisai"
  | "abu_harith";

export type HalaqahType = "hifz" | "tilawa" | "muraja" | "tajweed";

/** Room row from API (includes teacher display name). */
export interface Room {
  id: string;
  name: string;
  teacher_id: string;
  teacher_name: string;
  max_students: number;
  is_active: boolean;
  created_at: string;
  riwaya: QuranRiwaya;
  halaqah_type: HalaqahType;
  enrolled_count: number;
  /** Alias for enrolled_count (approved). */
  approved_enrolled_count?: number;
  /** Total session rows for this room (from API). */
  sessions_count?: number;
  completed_sessions_count?: number;
  is_public: boolean;
  enrollment_open: boolean;
  requires_approval: boolean;
  pending_count: number;
  /** Set for students in room list/detail: current user's enrollment state */
  my_status: "pending" | "approved" | "rejected" | null;
  /** Optional free-text description. */
  description: string | null;
  /** Optional ISO timestamp; null = continuous enrollment. */
  enrollment_deadline_at: string | null;
  /** Null while teacher is still in first-session setup. */
  setup_completed_at: string | null;
  first_session?: RoomFirstSession | null;
  share_token?: string | null;
  /** IANA timezone for wall-clock schedules and display. */
  timezone: string;
  /** AF-009: where sessions happen. */
  venue?: SessionVenue | null;
  /**
   * AF-019 phase 5: what the signed-in user may do on this halaqah (server
   * `authz::Permission` names); read with `roomCan()`.
   */
  capabilities?: string[];
  /** AF-024: the مقرر of a series (null for a free halaqah). */
  course_id?: string | null;
  /** AF-024: `in_person` = held at a place; no online join. */
  delivery_mode?: "online" | "in_person";
  series_state?: "draft" | "confirmed" | null;
  /** AF-024: the place of a حضوري series. */
  place_name?: string | null;
}

export interface RoomFirstSession {
  id: string;
  scheduled_at: string;
  duration_minutes: number;
  status: string;
}

/** Schedule row as returned by `GET /api/rooms/{room_id}/schedules` (preview / list). */
export interface RoomSchedule {
  id: string;
  room_id: string;
  room_name?: string;
  title: string | null;
  day_of_week: number; // 0=Mon..6=Sun
  start_time_minutes: number;
  duration_minutes: number;
  is_active: boolean;
  created_at: string;
}

export interface MyEnrollmentStatus {
  status: "pending" | "approved" | "rejected" | null;
  enrollment_id: string | null;
  enrolled_at: string | null;
}

export interface JoinResult {
  status: string;
  message: string;
}

export interface Enrollment {
  id: string;
  student_id: string;
  student_name: string;
  enrolled_at: string;
}

export interface EnrollmentWithStatus extends Enrollment {
  status: "pending" | "approved" | "rejected";
}

export interface EnrollmentCount {
  count: number;
  max: number;
}

export interface StudentOption {
  id: string;
  name: string;
}

export interface RoomStats {
  total: number;
  active: number;
  inactive: number;
  pending_count_total: number;
  archived_count: number;
}

export interface TeacherOption {
  id: string;
  name: string;
}

export interface SignalMessage {
  type: "join" | "offer" | "answer" | "ice-candidate" | "mute" | "active-reciter";
  [key: string]: unknown;
}

export interface Participant {
  user_id: string;
  name: string;
  is_muted: boolean;
  is_active_reciter: boolean;
}

export interface AuthResponse {
  token: string;
  user: User;
  is_new?: boolean;
}

export type SessionStatus = "scheduled" | "in_progress" | "completed" | "cancelled";

export interface SessionPublic {
  id: string;
  room_id: string;
  room_name: string;
  teacher_id: string;
  title: string | null;
  scheduled_at: string;
  duration_minutes: number;
  status: SessionStatus;
  notes: string | null;
  recurrence_group_id: string | null;
  recurrence_rule: string | null;
  schedule_id: string | null;
  created_at: string;
  /** IANA timezone of the halaqah. */
  room_timezone: string;
  /** AF-009: session override, else the room's venue. */
  venue?: SessionVenue | null;
  /** AF-009: Google Meet link (only for the teacher, enrolled students and admins). */
  meet_url?: string | null;
  /** AF-024: the week number of a course series' حلقة («الحلقة N» when untitled). */
  sequence_no?: number | null;
  /** AF-024: `in_person` = held at a place; no online join. */
  delivery_mode?: "online" | "in_person";
  /** AF-024: the مقرر of the series, if any. */
  course_id?: string | null;
  /** AF-024: where an in-person حلقة is held (its own place, else the series'). */
  place_name?: string | null;
}

/** AF-009: `livekit` = Afifa audio room, `google_meet` = Google Meet. */
export type SessionVenue = "livekit" | "google_meet";

/** GET /api/sessions/live-public — in-progress sessions in active public rooms. */
export interface SessionLivePublicItem extends SessionPublic {
  is_room_teacher: boolean;
  /** Student enrollment in this room; null if not enrolled. */
  my_enrollment_status: "approved" | "pending" | "rejected" | null;
  requires_approval: boolean;
  enrollment_open: boolean;
}

export interface CreateSessionsResponse {
  sessions: SessionPublic[];
  count: number;
}

/** Weekly slot template for recurring session generation */
export interface Schedule {
  id: string;
  room_id: string;
  room_name: string;
  title: string | null;
  day_of_week: number;
  start_time_minutes: number;
  duration_minutes: number;
  is_active: boolean;
  created_at: string;
}

export interface GenerateResult {
  created: number;
  skipped: number;
  sessions: { id: string; scheduled_at: string }[];
}

export interface SessionAttendance {
  student_id: string;
  student_name: string;
  /** AF-017: the four name parts joined (staff only; the short name otherwise). Absent on older servers. */
  student_full_name?: string;
  attended: boolean;
  attendance_note: string | null;
  joined_at: string | null;
  left_at: string | null;
  /** AF-009: clicks on "join" for Google Meet sessions. */
  join_clicks?: number;
  /** AF-009: `livekit` | `meet_click` | `teacher`. */
  attendance_source?: string | null;
  /** AF-024 phase D: present | late | excused | absent; null while undecided. */
  status?: string | null;
}

/** GET /api/sessions/:id — flattened session fields + attendance */
export interface SessionDetail extends SessionPublic {
  attendance: SessionAttendance[];
  /** AF-019 phase 5: what the signed-in user may do on the session's halaqah. */
  capabilities?: string[];
}

export type RecitationGrade = "excellent" | "good" | "needs_work" | "weak";

export type TurnType = "dars" | "tathbit" | "muraja";

export interface RecitationPublic {
  id: string;
  student_id: string | null;
  student_name: string | null;
  room_id: string | null;
  room_name: string | null;
  session_id: string | null;
  surah: number;
  ayah_start: number;
  ayah_end: number;
  grade: RecitationGrade | null;
  teacher_notes: string | null;
  teacher_id: string | null;
  teacher_name: string | null;
  recording_path: string | null;
  created_at: string;
  riwaya: QuranRiwaya;
  turn_type: TurnType;
  pages_count: number | null;
  star_rating: number | null;
  /** Display order for session plan rows (session-linked recitations). */
  order_index: number;
  /** Session plan lifecycle; null when not part of a session plan. */
  plan_status: "planned" | "in_progress" | "paused" | "completed" | "skipped" | null;
}

export type ErrorSeverity = "jali" | "khafi";

export type ErrorCategory =
  | "harf"
  | "haraka"
  | "kalima"
  | "waqf_qabih"
  | "makharij"
  | "sifat"
  | "tafkhim"
  | "madd"
  | "ghunnah"
  | "noon_sakin"
  | "meem_sakin"
  | "waqf_ibtida"
  | "shadda"
  | "other";

export type AnnotationKind = "error" | "repeat" | "good" | "note";
export type AnnotationStatus = "open" | "resolved" | "auto_resolved";

export interface ErrorAnnotation {
  id: string;
  recitation_id: string;
  surah: number;
  ayah: number;
  word_position: number | null;
  error_severity: ErrorSeverity;
  error_category: ErrorCategory;
  teacher_comment: string | null;
  annotation_kind: AnnotationKind;
  status: AnnotationStatus;
  resolved_at: string | null;
  resolved_by: string | null;
  created_at: string;
}

export interface ErrorSummary {
  total_errors: number;
  jali_count: number;
  khafi_count: number;
  by_category: { category: string; count: number }[];
}

export interface RecitationStats {
  total: number;
  by_grade: {
    excellent: number;
    good: number;
    needs_work: number;
    weak: number;
  };
  by_surah: { surah: number; count: number }[];
  recent_count: number;
}

export interface SurahBestGrade {
  surah: number;
  best_grade: string | null;
}

export interface StudentProgress {
  student_name: string;
  total_recitations: number;
  surahs_covered: number[];
  surah_best_grades: SurahBestGrade[];
  grade_distribution: {
    excellent: number;
    good: number;
    needs_work: number;
    weak: number;
  };
  recent_recitations: number;
  last_recitation_date: string | null;
  streak_days: number;
}
