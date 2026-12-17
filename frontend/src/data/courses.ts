// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: المقررات, series (سلاسل الحلقات), places and titles.
// Admin: `/api/admin/courses*`. Staff: `/api/courses/{id}/series*`,
// `/api/series/{id}*`, `/api/places*`, `/api/sessions/{id}/title|place`.
// Every signed-in user: `/api/courses/current`.
// AF-046: several مقررات in one academic year. Every signed-in user:
// `/api/courses/open`. Staff: `/api/admin/academic-years*` (list, create,
// rename, merge, copy, archive) and `/api/admin/course-settings`.
// AF-049: the سورة of a مقرر (`surah`, `ayahs_total`), the one-مقرر mode
// (D18), the derived names and the titles «مقرر سورة الملك» (D4, D5).

import axios from "axios";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { courseKeys, roomKeys, sessionKeys, supervisionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import surahsJson from "./quran/surahs.json";

export type CourseState = "draft" | "preparing" | "registration" | "running" | "finished" | "archived";

export interface CourseBreak {
  id?: string;
  starts_on: string;
  ends_on: string;
  label: string | null;
}

export interface CourseTotals {
  teachers_total: number;
  teachers_confirmed: number;
  series_confirmed: number;
  series_draft: number;
  seats_total: number;
  enrolled_total: number;
  /** AF-024 phase E, per-year figures: حلقات whose attendance was taken. */
  sessions_confirmed?: number;
  attendance_attended?: number;
  attendance_counted?: number;
  /** Whole percent over confirmed حلقات (late counts, excused does not); null with none. */
  attendance_percent?: number | null;
  attendance_open?: number;
  requests_pending?: number;
  requests_total?: number;
  /** AF-046 (B2): series of this مقرر waiting for the مشرفة's approval. */
  series_pending_approval?: number;
  /** AF-049 A4 (B3): students with an approved seat in the مقرر (distinct, any
   * of its series). Null when the مقرر has no سورة; absent from an older server. */
  surah_students?: number | null;
  /** AF-049 A4: of those, the ones whose covered آيات equal the سورة's. */
  surah_done?: number | null;
  /** AF-049 A4: mean of each student's covered / total, whole percent; null with no student. */
  surah_average_percent?: number | null;
}

/** AF-049 A4: the مقرر's figures in its سورة, read safely. */
export interface SurahFigures {
  students: number;
  done: number;
  /** Whole percent, or null when the server gives none. */
  average: number | null;
}

/**
 * A4: «أتممن السورة» and «متوسط التقدّم في السورة» from a مقرر's totals, or
 * null when there is nothing to show: no سورة (the keys are null), an older
 * server (absent), or no student seated yet (no «٠ من ٠»).
 */
export function surahFiguresOf(totals: CourseTotals | null | undefined): SurahFigures | null {
  const students = totals?.surah_students;
  const done = totals?.surah_done;
  if (typeof students !== "number" || !Number.isInteger(students) || students <= 0) return null;
  if (typeof done !== "number" || !Number.isInteger(done) || done < 0) return null;
  const avg = totals?.surah_average_percent;
  return {
    students,
    done: Math.min(done, students),
    average: typeof avg === "number" && Number.isFinite(avg) ? Math.min(100, Math.max(0, Math.round(avg))) : null,
  };
}

export interface Course {
  id: string;
  name_ar: string;
  name_en: string | null;
  academic_year: string;
  /** AF-046: the academic year record (older servers omit it). */
  academic_year_id?: string | null;
  /** AF-046 (B2): one line for the student's card, ≤ 300 characters each. */
  description_ar?: string | null;
  description_en?: string | null;
  /** AF-046 (B2): order of the open مقررات (smaller first). */
  sort_order?: number;
  timezone: string;
  registration_opens_at: string;
  registration_closes_at: string;
  teaching_starts_on: string;
  teaching_ends_on: string;
  default_capacity: number;
  default_duration_minutes: number;
  late_after_minutes: number;
  attendance_reminder_after_minutes: number;
  attendance_notice_hour: number;
  teacher_attendance_edit_days: number;
  attendance_certificate_percent: number;
  /** AF-035: the share of the held time a student must stay in Google Meet (0..100; older servers omit it, 50). */
  meet_min_presence_percent?: number;
  published_at: string | null;
  archived_at: string | null;
  /** AF-024 phase E: the مقرر this one was cloned from. */
  cloned_from_id?: string | null;
  state: CourseState;
  last_day_to_add: string;
  breaks: CourseBreak[];
  totals?: CourseTotals;
  /** AF-049 (D1, D15): the مقرر's سورة (1..114) and its آيات (حفص); null when it
   * has none, absent from an older server. */
  surah?: number | null;
  ayahs_total?: number | null;
}

export interface CurrentCourse {
  course: Course | null;
  teacher_add_closed: boolean;
}

export interface CourseInput {
  /** AF-049: optional with a `surah` (the server derives the names, D4);
   * on an update a blank one with a سورة asks for the derived names. */
  name_ar?: string;
  name_en?: string | null;
  /** AF-049: 1..114; on an update `null` clears it, absent keeps it. */
  surah?: number | null;
  timezone?: string;
  /** The year's name; AF-046 sends `academic_year_id` as well (the server
   * still matches a name by its key for older clients). */
  academic_year?: string;
  academic_year_id?: string;
  description_ar?: string | null;
  description_en?: string | null;
  sort_order?: number;
  registration_opens_at: string;
  registration_closes_at: string;
  teaching_starts_on?: string;
  teaching_ends_on?: string;
  default_capacity?: number;
  default_duration_minutes?: number;
  /** AF-035 (0..100, default 50). */
  meet_min_presence_percent?: number;
  /** AF-049 (SM4, M25): the five attendance values (server ranges). */
  late_after_minutes?: number;
  attendance_reminder_after_minutes?: number;
  attendance_notice_hour?: number;
  teacher_attendance_edit_days?: number;
  attendance_certificate_percent?: number;
  breaks?: CourseBreak[];
  /** Clone only (AF-046): copy the source's confirmed series as drafts (default true). */
  copy_series?: boolean;
}

/** A source series the clone skipped (`teacher_not_teaching`), copied with
 * a place to fix (`place_unavailable`), or (fix pass 2, finding 8) copied
 * with the أميرة's institution of now, not last year's (`institution_changed`). */
export interface CloneNote {
  room_id: string;
  room_name: string;
  teacher_id: string;
  teacher_name: string;
  reason: "teacher_not_teaching" | "place_unavailable" | "institution_changed";
}

/** `POST /api/admin/courses/{id}/clone`: the new مقرر and what was copied. */
export interface CloneResult extends Course {
  drafts: number;
  skipped: CloneNote[];
  needs_place: CloneNote[];
  /** Fix pass 2 (finding 8); absent from an older server. */
  institution_changed?: CloneNote[];
}

/** A course may be archived when finished, never published, or already archived. */
export function mayArchive(state: CourseState): boolean {
  return state === "finished" || state === "draft" || state === "archived";
}

export interface TeacherProgress {
  teacher_id: string;
  name: string;
  email: string;
  role: string;
  institution_code: string | null;
  institution_name: string | null;
  supervisor_id: string | null;
  supervisor_name: string | null;
  invited_first_at: string | null;
  invited_last_at: string | null;
  invite_count: number;
  confirmed_series: number;
  draft_series: number;
}

export interface InviteResult {
  sent: number;
  skipped_recent: number;
  skipped_has_series: number;
}

export interface SyncCounts {
  added: number;
  cancelled: number;
  changed: number;
}

export interface ScheduleChangeResult extends SyncCounts {
  series: (SyncCounts & { room_id: string; name: string; teacher_name: string })[];
  applied: boolean;
}

export type DeliveryMode = "online" | "in_person";

/** AF-046 (B2, build notes 1.6): a series under the مشرفة's approval. `null` or
 * absent = never under approval (counts as approved; no badge). */
export type SeriesApproval = "pending" | "approved" | "returned";

export interface Series {
  id: string;
  name: string;
  teacher_id: string;
  teacher_name: string;
  course_id: string;
  delivery_mode: DeliveryMode;
  institution_code: string | null;
  institution_name: string | null;
  place_id: string | null;
  place_name: string | null;
  series_state: "draft" | "confirmed";
  /** 0 = Monday … 6 = Sunday. */
  weekday: number;
  start_minute: number;
  duration_minutes: number;
  max_students: number;
  timezone: string;
  enrolled_count: number;
  pending_count: number;
  sessions_count: number;
  untitled_count: number;
  first_session_at: string | null;
  last_session_at: string | null;
  can_edit: boolean;
  can_delete: boolean;
  can_confirm: boolean;
  can_edit_capacity: boolean;
  can_change_place: boolean;
  can_edit_titles: boolean;
  /** AF-030: the series' join link code (`k7m2-p9xd`), for its staff only. */
  join_code?: string | null;
  /** AF-046 (B2): the مقرر's name and the approval state (older servers omit them). */
  course_name?: string | null;
  approval?: SeriesApproval | null;
  /** The note of a return («أُعيدت للتعديل»). */
  approval_note?: string | null;
  submitted_at?: string | null;
  /** Staff only: the caller may approve or return it now. */
  can_approve?: boolean;
}

export interface SeriesInput {
  teacher_id?: string;
  weekday: number;
  start_minute: number;
  duration_minutes?: number;
  delivery_mode: DeliveryMode;
  place_id?: string | null;
  name?: string | null;
  draft?: boolean;
}

export interface WeekPreview {
  sequence_no: number;
  local_date: string;
  starts_at: string;
}

export interface SeriesPreview {
  weeks: WeekPreview[];
  count: number;
  timezone: string;
  duration_minutes: number;
}

export interface SeriesSession {
  id: string;
  sequence_no: number | null;
  scheduled_at: string;
  duration_minutes: number;
  title: string | null;
  status: string;
  place_id: string | null;
  place_name: string | null;
}

export interface SeriesSessions {
  room_id: string;
  name: string;
  timezone: string;
  delivery_mode: DeliveryMode;
  institution_code: string | null;
  /** The series' place (a حلقة without its own is held there). */
  place_id: string | null;
  can_edit_titles: boolean;
  can_change_place: boolean;
  sessions: SeriesSession[];
}

export interface Place {
  id: string;
  institution_code: string;
  institution_name: string | null;
  name_ar: string;
  enabled: boolean;
  used_by: number;
  updated_at: string;
}

export interface PlacesResponse {
  places: Place[];
  institutions: { code: string; name_ar: string }[];
  can_manage: boolean;
}

/** The weekday names' keys, 0 = Monday (the API's convention). */
export const WEEKDAY_KEYS = [
  "courses.weekdays.mon",
  "courses.weekdays.tue",
  "courses.weekdays.wed",
  "courses.weekdays.thu",
  "courses.weekdays.fri",
  "courses.weekdays.sat",
  "courses.weekdays.sun",
] as const;

/** Display order of weekdays in Oman (Sunday first): API values. */
export const WEEKDAY_ORDER = [6, 0, 1, 2, 3, 4, 5] as const;

/** A date-only value («YYYY-MM-DD») at local noon, so no zone moves its day. */
export function courseDay(date: string): Date {
  return new Date(`${date}T12:00:00`);
}

/** «HH:MM» of a start minute. */
export function minuteToClock(minute: number): string {
  const h = Math.floor(minute / 60);
  const m = minute % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
}

/** Minutes after midnight of «HH:MM», or null. */
export function clockToMinute(clock: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(clock.trim());
  if (!m) return null;
  const h = Number(m[1]);
  const mi = Number(m[2]);
  if (h > 23 || mi > 59) return null;
  return h * 60 + mi;
}

/** A title, or «الحلقة N» (D7). */
export function sessionDisplayTitle(
  t: (key: string, opts?: Record<string, unknown>) => string,
  session: { title: string | null; sequence_no?: number | null },
): string {
  const title = session.title?.trim();
  if (title) return title;
  if (session.sequence_no) return t("courses.sessionN", { n: session.sequence_no });
  return t("courses.untitledSession");
}

const ERROR_CODES = new Set([
  "course_overlap",
  "course_read_only",
  "registration_order",
  "teaching_order",
  "registration_after_teaching",
  "break_order",
  "invalid_name",
  "invalid_value",
  "missing_dates",
  "course_not_published",
  "course_published",
  "course_not_empty",
  "course_has_series",
  "series_add_closed",
  "use_change_request",
  "capacity_locked",
  "capacity_below_count",
  "place_required",
  "place_not_allowed",
  "teacher_without_institution",
  "not_in_person",
  "series_has_students",
  "series_has_history",
  "series_already_confirmed",
  "use_place_change",
  "invalid_slot",
  "invalid_teacher",
  "duplicate_place",
  "place_in_use",
  "institution_out_of_scope",
  "unknown_institution",
  "session_past",
  "permission_disabled",
  "in_person_session",
  "course_series_generated",
  "course_room_locked",
  "invalid_title",
  "session_not_in_series",
  "use_schedule_change",
  "invalid_timezone",
  "invalid_delivery_mode",
  "not_a_series",
  "too_many_titles",
  // AF-024 phase E.
  "course_not_finished",
  // Fix pass 1 (finding 5): control or bidi characters in a name, title or reason.
  "invalid_text",
  // AF-046: years, settings, the seat per year, approval.
  "already_in_other_course",
  "year_exists",
  "year_required",
  "two_seats_in_year",
  "series_not_approved",
  "app_settings_required",
  "invalid_setting",
  // AF-046 (B2): the أميرة's hour, the limit of مقررات, the approval.
  "teacher_time_clash",
  "teacher_course_limit",
  "series_not_pending",
  // Phase R: the other refusals of the years, descriptions and approval.
  "invalid_note",
  "invalid_description",
  "same_year",
  "year_not_found",
  // AF-049: the سورة of a مقرر and one مقرر a year.
  "year_has_course",
  "surah_required",
  "invalid_surah",
  // AF-049 W2: the setting turned to one while a year holds two (D19).
  "several_courses_in_year",
]);

/** The code of an API refusal (`{"error": code, "code": code, …}`), else null. */
export function apiCode(err: unknown): string | null {
  if (!axios.isAxiosError(err)) return null;
  const data = err.response?.data as { code?: unknown; error?: unknown } | undefined;
  return typeof data?.code === "string" ? data.code : typeof data?.error === "string" ? data.error : null;
}

/** The extra keys of a refusal (`count`, `id`, `course_name`, …), else `{}`. */
export function apiErrorData(err: unknown): Record<string, unknown> {
  if (!axios.isAxiosError(err)) return {};
  const data = err.response?.data;
  return data && typeof data === "object" ? (data as Record<string, unknown>) : {};
}

/** `courses.errors.<code>` for a known API refusal, else null. */
export function courseErrorKey(err: unknown): string | null {
  const code = apiCode(err);
  if (code && ERROR_CODES.has(code)) return `courses.errors.${code}`;
  return null;
}

/** A course refusal in words. AF-046: `two_seats_in_year` adds the number of
 * students it would affect (`count`). Texts of `courses.errors.*` carry no
 * placeholders, since some screens show them through `t(key)` alone. */
export function courseErrorText(
  t: (key: string, opts?: Record<string, unknown>) => string,
  err: unknown,
  fallback: string,
): string {
  const key = courseErrorKey(err);
  if (!key) return fallback;
  const data = apiErrorData(err);
  const count = data.count;
  if (key.endsWith(".two_seats_in_year") && typeof count === "number")
    return `${t(key)} ${t("courses.years.twoSeatsCount", { n: count })}`;
  // AF-049 W2 (D19): the years that hold two and their مقررات, from `years`.
  if (key.endsWith(".several_courses_in_year")) {
    const years = severalYearsList(t, data.years);
    if (years) return t("courses.settings.severalRefused", { years });
  }
  return t(key);
}

/** «في العام ١٤٤٨هـ أكثر من مقرر (سورة مريم، سورة الحج)» per year of a
 * `several_courses_in_year` refusal (`years: [{id, name, courses: [name_ar]}]`),
 * joined by «؛ »; null when the answer carries no usable list. */
function severalYearsList(t: (key: string, opts?: Record<string, unknown>) => string, years: unknown): string | null {
  if (!Array.isArray(years)) return null;
  const parts = years.flatMap((y) => {
    if (!y || typeof y !== "object") return [];
    const { name, courses } = y as { name?: unknown; courses?: unknown };
    if (typeof name !== "string" || !name) return [];
    const names = Array.isArray(courses) ? courses.filter((c): c is string => typeof c === "string" && c.length > 0) : [];
    return [t("courses.settings.severalYear", { year: name, courses: names.length > 0 ? names.join("، ") : "—" })];
  });
  return parts.length > 0 ? parts.join("؛ ") : null;
}

/**
 * A series refusal in words (create, slot change, confirm). AF-046 (B2):
 * `teacher_time_clash` names the series and the مقرر holding that hour;
 * `teacher_course_limit` names the limit and her مقررات. `own`: the أميرة
 * acting for herself («سلسلتكِ», «بلغتِ»); otherwise staff acting for her.
 */
export function seriesErrorText(
  t: (key: string, opts?: Record<string, unknown>) => string,
  err: unknown,
  fallback: string,
  own: boolean,
): string {
  const code = apiCode(err);
  const data = apiErrorData(err);
  const who = own ? "Own" : "Her";
  if (code === "teacher_time_clash" && typeof data.series_name === "string" && data.series_name) {
    const course = typeof data.course_name === "string" ? data.course_name : "";
    return course
      ? t(`courses.refusal.timeClash${who}`, { series: data.series_name, course })
      : t(`courses.refusal.timeClash${who}NoCourse`, { series: data.series_name });
  }
  if (code === "teacher_course_limit") {
    const names = Array.isArray(data.courses)
      ? (data.courses as unknown[])
          .map((c) => (c && typeof c === "object" ? (c as { name_ar?: unknown }).name_ar : null))
          .filter((n): n is string => typeof n === "string" && n.length > 0)
      : [];
    const limit = typeof data.limit === "number" ? data.limit : null;
    if (limit !== null)
      return t(`courses.refusal.courseLimit${who}`, { limit, courses: names.length > 0 ? names.join("، ") : "—" });
  }
  return courseErrorText(t, err, fallback);
}

type OnError = (message: string, err: unknown) => void;

export function useCurrentCourse(enabled = true) {
  return useQuery({
    queryKey: courseKeys.current(),
    queryFn: async ({ signal }) => (await api.get<CurrentCourse>("courses/current", { signal })).data,
    enabled,
    staleTime: 30_000,
  });
}

export function useAdminCourses(enabled = true) {
  return useQuery({
    queryKey: courseKeys.adminList(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Course[]>("admin/courses", { signal });
      return Array.isArray(data) ? data : [];
    },
    enabled,
  });
}

export function useAdminCourse(id: string | undefined) {
  return useQuery({
    queryKey: courseKeys.adminDetail(id ?? ""),
    queryFn: async ({ signal }) => (await api.get<Course>(`admin/courses/${id}`, { signal })).data,
    enabled: !!id,
  });
}

export function useCourseTeachers(id: string | undefined) {
  return useQuery({
    queryKey: courseKeys.teachers(id ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<TeacherProgress[]>(`admin/courses/${id}/teachers`, { signal });
      return Array.isArray(data) ? data : [];
    },
    enabled: !!id,
  });
}

export function useCreateCourse(onSuccess?: (c: Course) => void, onError?: OnError) {
  return useApiMutation<Course, CourseInput>({
    mutationFn: async (input) => (await api.post<Course>("admin/courses", input)).data,
    invalidates: [courseKeys.all],
    onSuccess: (c) => onSuccess?.(c),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useUpdateCourse(id: string, onSuccess?: (c: Course) => void, onError?: OnError) {
  return useApiMutation<Course, Partial<CourseInput>>({
    mutationFn: async (input) => (await api.put<Course>(`admin/courses/${id}`, input)).data,
    invalidates: [courseKeys.all],
    onSuccess: (c) => onSuccess?.(c),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useCourseAction(id: string, onSuccess?: (c: Course) => void, onError?: OnError) {
  return useApiMutation<Course, "publish" | "archive" | "unarchive">({
    mutationFn: async (action) => (await api.post<Course>(`admin/courses/${id}/${action}`, {})).data,
    invalidates: [courseKeys.all],
    onSuccess: (c) => onSuccess?.(c),
    onError: (m, e) => onError?.(m, e),
  });
}

/** «نسخ من مقرر سابق» (phase E, D1): next year's مقرر with drafts. */
export function useCloneCourse(sourceId: string, onSuccess?: (r: CloneResult) => void, onError?: OnError) {
  return useApiMutation<CloneResult, CourseInput & { timezone?: string }>({
    mutationFn: async (input) => (await api.post<CloneResult>(`admin/courses/${sourceId}/clone`, input)).data,
    invalidates: [courseKeys.all],
    onSuccess: (r) => onSuccess?.(r),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useDeleteCourse(id: string, onSuccess?: () => void, onError?: OnError) {
  return useApiMutation<void, void>({
    mutationFn: async () => {
      await api.delete(`admin/courses/${id}`);
    },
    invalidates: [courseKeys.all],
    onSuccess: () => onSuccess?.(),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useSendInvitations(id: string, onSuccess?: (r: InviteResult) => void, onError?: OnError) {
  return useApiMutation<InviteResult, { teacher_ids?: string[]; only_without_series?: boolean }>({
    mutationFn: async (body) => (await api.post<InviteResult>(`admin/courses/${id}/invitations`, body)).data,
    invalidates: [courseKeys.teachers(id)],
    onSuccess: (r) => onSuccess?.(r),
    onError: (m, e) => onError?.(m, e),
  });
}

export interface ScheduleChangeInput {
  teaching_starts_on: string;
  teaching_ends_on: string;
  breaks: CourseBreak[];
}

export function useScheduleChange(
  id: string,
  apply: boolean,
  onSuccess?: (r: ScheduleChangeResult) => void,
  onError?: OnError,
) {
  return useApiMutation<ScheduleChangeResult, ScheduleChangeInput>({
    mutationFn: async (body) =>
      (
        await api.post<ScheduleChangeResult>(
          `admin/courses/${id}/schedule-change/${apply ? "apply" : "preview"}`,
          body,
        )
      ).data,
    invalidates: apply ? [courseKeys.all, sessionKeys.all] : [],
    onSuccess: (r) => onSuccess?.(r),
    onError: (m, e) => onError?.(m, e),
  });
}

/** The options of a مقرر's series list (AF-046: shared by `useQueries`). */
export function courseSeriesQuery(courseId: string | undefined, teacherId?: string | null) {
  return {
    queryKey: courseKeys.series(courseId ?? "", teacherId),
    queryFn: async ({ signal }: { signal: AbortSignal }) => {
      const { data } = await api.get<Series[]>(`courses/${courseId}/series`, {
        signal,
        params: teacherId ? { teacher_id: teacherId } : undefined,
      });
      return Array.isArray(data) ? data : [];
    },
    enabled: !!courseId,
  };
}

export function useCourseSeries(courseId: string | undefined, teacherId?: string | null) {
  return useQuery(courseSeriesQuery(courseId, teacherId));
}

export function usePreviewSeries(courseId: string, onSuccess?: (p: SeriesPreview) => void, onError?: OnError) {
  return useApiMutation<SeriesPreview, { weekday: number; start_minute: number; duration_minutes?: number }>({
    mutationFn: async (body) => (await api.post<SeriesPreview>(`courses/${courseId}/series/preview`, body)).data,
    onSuccess: (p) => onSuccess?.(p),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useCreateSeries(courseId: string, onSuccess?: (s: Series) => void, onError?: OnError) {
  return useApiMutation<Series, SeriesInput>({
    mutationFn: async (body) => (await api.post<Series>(`courses/${courseId}/series`, body)).data,
    invalidates: [courseKeys.all, sessionKeys.all, roomKeys.all, supervisionKeys.all],
    onSuccess: (s) => onSuccess?.(s),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useSeriesAction(onSuccess?: () => void, onError?: OnError) {
  return useApiMutation<void, { id: string; action: "confirm" | "delete" }>({
    mutationFn: async ({ id, action }) => {
      if (action === "delete") await api.delete(`series/${id}`);
      else await api.post(`series/${id}/confirm`, {});
    },
    invalidates: [courseKeys.all, sessionKeys.all, roomKeys.all, supervisionKeys.all],
    onSuccess: () => onSuccess?.(),
    onError: (m, e) => onError?.(m, e),
  });
}

/** Phase E: a series' weekday, time and length (`PUT /api/series/{id}`):
 * the أميرة before registration opens, her مشرفة and the admin after. */
export function useUpdateSeriesSlot(onSuccess?: () => void, onError?: OnError) {
  return useApiMutation<Series, { id: string; weekday: number; start_minute: number; duration_minutes: number }>({
    mutationFn: async ({ id, ...body }) => (await api.put<Series>(`series/${id}`, body)).data,
    invalidates: [courseKeys.all, sessionKeys.all, roomKeys.all, supervisionKeys.all],
    onSuccess: () => onSuccess?.(),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useUpdateSeriesCapacity(onSuccess?: () => void, onError?: OnError) {
  return useApiMutation<Series, { id: string; max_students: number }>({
    mutationFn: async ({ id, max_students }) => (await api.put<Series>(`series/${id}/capacity`, { max_students })).data,
    invalidates: [courseKeys.all, roomKeys.all, supervisionKeys.all],
    onSuccess: () => onSuccess?.(),
    onError: (m, e) => onError?.(m, e),
  });
}

/** AF-046 (B2, 1.6): approve or return a series under approval (the admin,
 * مشرفة المنصة, her مشرفة). A return needs a note (1..500 characters). */
export function useSeriesApproval(onSuccess?: (s: Series, decision: "approve" | "return") => void, onError?: OnError) {
  return useApiMutation<Series, { id: string; decision: "approve" | "return"; note?: string }>({
    mutationFn: async ({ id, ...body }) => (await api.post<Series>(`series/${id}/approval`, body)).data,
    invalidates: [courseKeys.all, roomKeys.all, supervisionKeys.all],
    onSuccess: (s, v) => onSuccess?.(s, v.decision),
    onError: (m, e) => onError?.(m, e),
  });
}

export const APPROVAL_NOTE_MAX = 500;

export function useSeriesSessions(roomId: string | undefined) {
  return useQuery({
    queryKey: courseKeys.seriesSessions(roomId ?? ""),
    queryFn: async ({ signal }) => (await api.get<SeriesSessions>(`series/${roomId}/sessions`, { signal })).data,
    enabled: !!roomId,
  });
}

export function useSaveTitles(roomId: string, onSuccess?: (s: SeriesSessions) => void, onError?: OnError) {
  return useApiMutation<SeriesSessions, { session_id: string; title: string | null }[]>({
    mutationFn: async (titles) => (await api.put<SeriesSessions>(`series/${roomId}/titles`, { titles })).data,
    invalidates: [courseKeys.seriesSessions(roomId), sessionKeys.all],
    onSuccess: (s) => onSuccess?.(s),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useChangePlace(roomId: string, onSuccess?: (notified: number) => void, onError?: OnError) {
  return useApiMutation<{ notified: number }, { sessionId?: string; place_id: string | null }>({
    mutationFn: async ({ sessionId, place_id }) =>
      (
        await api.put<{ notified: number }>(sessionId ? `sessions/${sessionId}/place` : `series/${roomId}/place`, {
          place_id,
        })
      ).data,
    invalidates: [courseKeys.all, sessionKeys.all],
    onSuccess: (r) => onSuccess?.(r.notified),
    onError: (m, e) => onError?.(m, e),
  });
}

export function usePlaces(institution?: string | null, enabled = true) {
  return useQuery({
    queryKey: courseKeys.places(institution),
    queryFn: async ({ signal }) =>
      (
        await api.get<PlacesResponse>("places", {
          signal,
          params: institution ? { institution_code: institution } : undefined,
        })
      ).data,
    enabled,
  });
}

export function useSavePlace(onSuccess?: () => void, onError?: OnError) {
  return useApiMutation<
    Place,
    { id?: string; institution_code?: string; name_ar?: string; enabled?: boolean; remove?: boolean }
  >({
    mutationFn: async ({ id, institution_code, name_ar, enabled, remove }) => {
      if (id && remove) {
        await api.delete(`places/${id}`);
        return undefined as unknown as Place;
      }
      if (id) return (await api.put<Place>(`places/${id}`, { name_ar, enabled })).data;
      return (await api.post<Place>("places", { institution_code, name_ar })).data;
    },
    invalidates: [courseKeys.all],
    onSuccess: () => onSuccess?.(),
    onError: (m, e) => onError?.(m, e),
  });
}

// ─── AF-046: several مقررات in one academic year ─────────────────────────

/** Her seat in a مقرر (`my_seat`) on the open list. */
export interface OpenCourseSeat {
  room_id: string;
  room_name: string;
  status: "pending" | "approved";
}

/** Her seat in another مقرر of the same academic year (`year_seat`). */
export interface OpenCourseYearSeat extends OpenCourseSeat {
  course_id: string;
  course_name: string;
}

/** One entry of `GET /api/courses/open` (contract 1.3). Registration times on
 * the cards are shown in the default zone (Muscat). */
export interface OpenCourse {
  id: string;
  name_ar: string;
  name_en: string | null;
  description_ar?: string | null;
  description_en?: string | null;
  academic_year_id: string;
  academic_year: string;
  state: CourseState;
  registration_opens_at: string;
  registration_closes_at: string;
  teaching_starts_on: string;
  teaching_ends_on: string;
  last_day_to_add: string;
  teacher_add_closed: boolean;
  series_count: number;
  seats_free: number;
  /** A student only. */
  my_seat?: OpenCourseSeat | null;
  year_seat?: OpenCourseYearSeat | null;
  /** A teaching account only. */
  my_series_count?: number;
  /** The course zone and a series' default length (B1; absent from an older
   * server). */
  timezone?: string;
  default_duration_minutes?: number;
  /** Phase R, a teaching account: a new confirmed series of hers here would be
   * refused `teacher_course_limit` now (the server's own count). */
  limit_reached?: boolean;
  /** Phase R (plan M8a), a student: the earlier year she studied the مقرر this
   * one was copied from, else null. */
  earlier_year?: string | null;
  /** AF-049: the مقرر's سورة and its آيات (null without one). */
  surah?: number | null;
  ayahs_total?: number | null;
}

export interface OpenCourses {
  courses: OpenCourse[];
  parallel_courses: boolean;
  teacher_course_limit: number;
  series_approval: boolean;
  now: string;
}

/** The answer read defensively: an older server (or a test that does not
 * know the address) gives no list, which every screen reads as "one مقرر". */
function readOpenCourses(data: unknown): OpenCourses {
  const d = (data && typeof data === "object" ? data : {}) as Partial<OpenCourses>;
  return {
    courses: Array.isArray(d.courses) ? d.courses : [],
    parallel_courses: d.parallel_courses === true,
    teacher_course_limit: typeof d.teacher_course_limit === "number" ? d.teacher_course_limit : 1,
    series_approval: d.series_approval === true,
    now: typeof d.now === "string" ? d.now : new Date().toISOString(),
  };
}

export function useOpenCourses(enabled = true) {
  return useQuery({
    queryKey: courseKeys.open(),
    queryFn: async ({ signal }) => readOpenCourses((await api.get<OpenCourses>("courses/open", { signal })).data),
    enabled,
    staleTime: 30_000,
  });
}

/** The open مقررات when there is more than one, else null: the rule of the
 * whole build (build notes 1.8) is that the مقرر level appears only then. An
 * error or a missing list counts as one مقرر (today's screens). */
export function severalOpen(q: { data?: OpenCourses; isError?: boolean }): OpenCourse[] | null {
  if (q.isError || !q.data) return null;
  return q.data.courses.length > 1 ? q.data.courses : null;
}

/** The link to «اختاري حلقتك», with the مقرر when several are open. */
export function chooseSeriesHref(courseId: string | null | undefined, several: boolean): string {
  return several && courseId ? `/choose-series?course=${encodeURIComponent(courseId)}` : "/choose-series";
}

/** The مقرر's name in the interface language (Arabic when no English name). */
export function courseName(c: { name_ar: string; name_en?: string | null }, locale: string): string {
  return locale.startsWith("ar") ? c.name_ar : c.name_en?.trim() || c.name_ar;
}

/** The description in the interface language (falls back to the other one). */
export function courseDescription(
  c: { description_ar?: string | null; description_en?: string | null },
  locale: string,
): string | null {
  const ar = c.description_ar?.trim() || null;
  const en = c.description_en?.trim() || null;
  return locale.startsWith("ar") ? ar ?? en : en ?? ar;
}

export interface AcademicYear {
  id: string;
  name: string;
  courses_count: number;
  series_count: number;
  enrolled_count: number;
  created_at: string;
}

/**
 * The year's key as the server computes it (migration 098,
 * `academic_year_key`): lower case, Arabic-Indic and Persian digits to
 * Western, tatweel removed, a trailing «هـ»/«ه» removed, no whitespace. Used
 * only to pick an existing year instead of asking the server for a new one;
 * the server decides (`year_exists`).
 */
export function yearKey(name: string): string {
  let s = name.toLowerCase().replace(/[٠-٩]/g, (d) => String(d.charCodeAt(0) - 0x0660));
  s = s.replace(/[۰-۹]/g, (d) => String(d.charCodeAt(0) - 0x06f0)).replace(/ـ/g, "");
  s = s.replace(/\s+$/u, "").replace(/ه$/u, "");
  return s.replace(/\s+/gu, "");
}

export function useAcademicYears(enabled = true) {
  return useQuery({
    queryKey: courseKeys.years(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<AcademicYear[]>("admin/academic-years", { signal });
      return Array.isArray(data) ? data : [];
    },
    enabled,
  });
}

export function useCreateYear(onSuccess?: (y: AcademicYear) => void, onError?: OnError) {
  return useApiMutation<AcademicYear, { name: string }>({
    mutationFn: async (body) => (await api.post<AcademicYear>("admin/academic-years", body)).data,
    invalidates: [courseKeys.all],
    onSuccess: (y) => onSuccess?.(y),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useRenameYear(onSuccess?: (y: AcademicYear) => void, onError?: OnError) {
  return useApiMutation<AcademicYear, { id: string; name: string }>({
    mutationFn: async ({ id, name }) => (await api.put<AcademicYear>(`admin/academic-years/${id}`, { name })).data,
    invalidates: [courseKeys.all],
    onSuccess: (y) => onSuccess?.(y),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useMergeYear(onSuccess?: () => void, onError?: OnError) {
  return useApiMutation<unknown, { id: string; into_id: string }>({
    mutationFn: async ({ id, into_id }) => (await api.post(`admin/academic-years/${id}/merge`, { into_id })).data,
    invalidates: [courseKeys.all],
    onSuccess: () => onSuccess?.(),
    onError: (m, e) => onError?.(m, e),
  });
}

export interface YearCopyInput {
  id: string;
  /** A new year by name, or an existing one. */
  name?: string;
  academic_year_id?: string;
  /** Whole weeks the dates move, 1..104 (default 52). */
  weeks: number;
}

export interface YearCopyResult {
  year: { id: string; name: string };
  /** One clone answer per course copied. */
  courses: CloneResult[];
}

export function useCopyYear(onSuccess?: (r: YearCopyResult) => void, onError?: OnError) {
  return useApiMutation<YearCopyResult, YearCopyInput>({
    mutationFn: async ({ id, ...body }) =>
      (await api.post<YearCopyResult>(`admin/academic-years/${id}/copy`, body)).data,
    invalidates: [courseKeys.all],
    onSuccess: (r) => onSuccess?.(r),
    onError: (m, e) => onError?.(m, e),
  });
}

export interface YearArchiveResult {
  archived: number;
  skipped: number;
}

export function useArchiveYear(onSuccess?: (r: YearArchiveResult) => void, onError?: OnError) {
  return useApiMutation<YearArchiveResult, string>({
    mutationFn: async (id) => (await api.post<YearArchiveResult>(`admin/academic-years/${id}/archive`, {})).data,
    invalidates: [courseKeys.all],
    onSuccess: (r) => onSuccess?.(r),
    onError: (m, e) => onError?.(m, e),
  });
}

/** «نسخ داخل العام»: the same year, dates, breaks and values; a new name; no
 * series (`copy_series: false`). */
export function cloneInYearBody(source: Course, nameAr: string, nameEn: string | null) {
  return {
    name_ar: nameAr,
    name_en: nameEn,
    academic_year: source.academic_year,
    ...(source.academic_year_id ? { academic_year_id: source.academic_year_id } : {}),
    timezone: source.timezone,
    registration_opens_at: source.registration_opens_at,
    registration_closes_at: source.registration_closes_at,
    teaching_starts_on: source.teaching_starts_on,
    teaching_ends_on: source.teaching_ends_on,
    breaks: source.breaks.map((b) => ({ starts_on: b.starts_on, ends_on: b.ends_on, label: b.label })),
    default_capacity: source.default_capacity,
    default_duration_minutes: source.default_duration_minutes,
    ...(source.meet_min_presence_percent !== undefined
      ? { meet_min_presence_percent: source.meet_min_presence_percent }
      : {}),
    description_ar: source.description_ar ?? null,
    description_en: source.description_en ?? null,
    sort_order: source.sort_order ?? 0,
    copy_series: false,
  };
}

export function useCloneInYear(sourceId: string, onSuccess?: (r: CloneResult) => void, onError?: OnError) {
  return useApiMutation<CloneResult, ReturnType<typeof cloneInYearBody>>({
    mutationFn: async (body) => (await api.post<CloneResult>(`admin/courses/${sourceId}/clone`, body)).data,
    invalidates: [courseKeys.all],
    onSuccess: (r) => onSuccess?.(r),
    onError: (m, e) => onError?.(m, e),
  });
}

export interface CourseSettings {
  parallel_courses: boolean;
  /** 1..10. */
  teacher_course_limit: number;
  series_approval: boolean;
  /** Only the super admin (`app_settings`). */
  can_change_parallel: boolean;
}

export type CourseSettingsInput = Partial<Pick<CourseSettings, "parallel_courses" | "teacher_course_limit" | "series_approval">>;

export interface CourseSettingsResult extends Partial<CourseSettings> {
  /** Turning approval off approves every waiting series at once. */
  approved_now?: number;
}

export const TEACHER_LIMIT_MIN = 1;
export const TEACHER_LIMIT_MAX = 10;

export function useCourseSettings(enabled = true) {
  return useQuery({
    queryKey: courseKeys.settings(),
    queryFn: async ({ signal }) => (await api.get<CourseSettings>("admin/course-settings", { signal })).data,
    enabled,
  });
}

/** Only the changed keys: a body touching `parallel_courses` without the
 * right to change it is refused whole (`app_settings_required`). */
export function courseSettingsDiff(before: CourseSettings, after: CourseSettingsInput): CourseSettingsInput {
  const body: CourseSettingsInput = {};
  if (after.parallel_courses !== undefined && after.parallel_courses !== before.parallel_courses && before.can_change_parallel)
    body.parallel_courses = after.parallel_courses;
  if (after.teacher_course_limit !== undefined && after.teacher_course_limit !== before.teacher_course_limit)
    body.teacher_course_limit = after.teacher_course_limit;
  if (after.series_approval !== undefined && after.series_approval !== before.series_approval)
    body.series_approval = after.series_approval;
  return body;
}

export function useSaveCourseSettings(onSuccess?: (r: CourseSettingsResult) => void, onError?: OnError) {
  return useApiMutation<CourseSettingsResult, CourseSettingsInput>({
    mutationFn: async (body) => (await api.put<CourseSettingsResult>("admin/course-settings", body)).data,
    invalidates: [courseKeys.all],
    onSuccess: (r) => onSuccess?.(r),
    onError: (m, e) => onError?.(m, e),
  });
}

// ─── AF-049: the مقرر is one سورة ─────────────────────────────────────────

/** The server's create defaults (`handlers/courses.rs`, the `COALESCE`s of
 * the insert), in the wizard's order. */
export const COURSE_DEFAULTS = {
  default_capacity: 15,
  default_duration_minutes: 60,
  late_after_minutes: 10,
  attendance_reminder_after_minutes: 60,
  attendance_notice_hour: 8,
  teacher_attendance_edit_days: 7,
  attendance_certificate_percent: 75,
  meet_min_presence_percent: 50,
} as const;

export type CourseValueKey = keyof typeof COURSE_DEFAULTS;

/** The server's bounds for each value (`check_numbers`), and the display order. */
export const COURSE_VALUE_RANGES: Record<CourseValueKey | "sort_order", readonly [number, number]> = {
  default_capacity: [1, 500],
  default_duration_minutes: [10, 300],
  late_after_minutes: [0, 120],
  attendance_reminder_after_minutes: [0, 1440],
  attendance_notice_hour: [0, 23],
  teacher_attendance_edit_days: [0, 365],
  attendance_certificate_percent: [0, 100],
  meet_min_presence_percent: [0, 100],
  sort_order: [-9999, 9999],
};

/** A whole number inside `[lo, hi]` typed in a box (Arabic-Indic digits too), else null. */
export function parseWhole(raw: string, [lo, hi]: readonly [number, number]): number | null {
  const v = raw.trim().replace(/[٠-٩]/g, (d) => String(d.charCodeAt(0) - 0x0660));
  if (!/^-?\d{1,5}$/.test(v)) return null;
  const n = Number(v);
  return n >= lo && n <= hi ? n : null;
}

/**
 * D18: the one-مقرر layout is used when the setting is one (`parallel` is
 * exactly `false`) **and** no academic year among `courses` holds two
 * non-archived مقررات. An unknown setting (still loading, an error, an older
 * server) gives the AF-046 layout, which hides nothing.
 */
export function isOneCourseMode(
  parallel: boolean | null | undefined,
  courses: readonly {
    academic_year: string;
    academic_year_id?: string | null;
    state?: CourseState;
    archived_at?: string | null;
  }[],
): boolean {
  if (parallel !== false) return false;
  const seen = new Set<string>();
  for (const c of courses) {
    if (c.state === "archived" || c.archived_at) continue;
    const year = c.academic_year_id || `name:${yearKey(c.academic_year)}`;
    if (seen.has(year)) return false;
    seen.add(year);
  }
  return true;
}

const SURAHS = surahsJson as { number: number; nameAr: string; nameEn: string; totalAyahs: number }[];

/** Tashkeel (U+064B..U+065F), the superscript alef (U+0670) and tatweel, as
 * the server strips them for the derived names (D6). */
const TASHKEEL = /[\u064B-\u065F\u0670\u0640]/g;

/** A valid سورة number 1..114, else null. */
export function surahNumberOf(value: unknown): number | null {
  return typeof value === "number" && Number.isInteger(value) && value >= 1 && value <= 114 ? value : null;
}

/**
 * The سورة's name as the derived مقرر names write it: Arabic without تشكيل
 * («الملك»; 42 is «الشورى», as the server writes it), English as the
 * website's table ("Al-Mulk"). Empty for an invalid number.
 */
export function surahPlainName(surah: number, locale: string): string {
  const s = surahNumberOf(surah) ? SURAHS[surah - 1] : undefined;
  if (!s) return "";
  if (!locale.startsWith("ar")) return s.nameEn;
  if (surah === 42) return "الشورى";
  return s.nameAr.replace(TASHKEEL, "");
}

/** آيات of a سورة (حفص, the website's table), else null. */
export function surahAyahs(surah: number | null | undefined): number | null {
  const n = surahNumberOf(surah);
  return n ? (SURAHS[n - 1]?.totalAyahs ?? null) : null;
}

/** D4: the stored Arabic name the server derives from a سورة («سورة الملك»). */
export function derivedCourseNameAr(surah: number): string {
  return `سورة ${surahPlainName(surah, "ar")}`;
}

/** D4: the stored English name the server derives ("Surah Al-Mulk"). */
export function derivedCourseNameEn(surah: number): string {
  return `Surah ${surahPlainName(surah, "en")}`;
}

/** Does the مقرر carry the derived name of its سورة (not a custom one)? */
export function hasDerivedName(c: { name_ar: string; surah?: number | null }): boolean {
  const s = surahNumberOf(c.surah);
  return s !== null && c.name_ar === derivedCourseNameAr(s);
}

type T = (key: string, opts?: Record<string, unknown>) => string;

/**
 * D5: a مقرر standing alone: «مقرر سورة الملك» / "Surah Al-Mulk course"
 * (`courses.courseTitle`) when it carries the derived name of its سورة. A
 * custom name, or a مقرر with no سورة, is shown as stored (no «مقرر مقرر …»).
 */
export function courseTitle(
  t: T,
  c: { name_ar: string; name_en?: string | null; surah?: number | null },
  locale = "ar",
): string {
  const name = derivedTitleName(c, locale);
  return name === null ? courseName(c, locale) : t("courses.courseTitle", { course: name });
}

/** `courseTitle` with the year: «مقرر سورة الملك · ١٤٤٨» (`courses.courseTitleWithYear`);
 * a custom or name-only مقرر: «<name> · <year>», as before AF-049. */
export function courseTitleWithYear(
  t: T,
  c: { name_ar: string; name_en?: string | null; surah?: number | null; academic_year: string },
  locale = "ar",
): string {
  const name = derivedTitleName(c, locale);
  return name === null
    ? `${courseName(c, locale)} · ${c.academic_year}`
    : t("courses.courseTitleWithYear", { course: name, year: c.academic_year });
}

/** The name the title wraps, or null when the stored name is shown as is. */
function derivedTitleName(c: { name_ar: string; name_en?: string | null; surah?: number | null }, locale: string): string | null {
  if (!hasDerivedName(c)) return null;
  const s = c.surah as number;
  if (locale.startsWith("ar")) return c.name_ar;
  const en = c.name_en?.trim();
  if (!en || en === derivedCourseNameEn(s)) return derivedCourseNameEn(s);
  return null;
}

/** The title of a would-be مقرر of `surah` (the wizard's «سيظهر باسم»). */
export function surahCourseTitle(t: T, surah: number, locale = "ar"): string {
  return courseTitle(t, { name_ar: derivedCourseNameAr(surah), name_en: derivedCourseNameEn(surah), surah }, locale);
}

/**
 * The next year's name when `name` is a number or a pair of numbers, keeping
 * its digits (ASCII, Arabic-Indic or Persian) and what surrounds them:
 * «١٤٤٨» → «١٤٤٩», «1448هـ» → «1449هـ», «2026/2027» → «2027/2028». Else null.
 */
export function suggestNextYearName(name: string): string | null {
  const v = name.trim();
  const num = "([0-9]+|[٠-٩]+|[۰-۹]+)";
  const tail = "(\\s*(?:هـ|ه)?)";
  const pair = new RegExp(`^${num}(\\s*[/\\-–—]\\s*)${num}${tail}$`, "u").exec(v);
  if (pair) return `${bump(pair[1]!)}${pair[2]}${bump(pair[3]!)}${pair[4]}`;
  const one = new RegExp(`^${num}${tail}$`, "u").exec(v);
  return one ? `${bump(one[1]!)}${one[2]}` : null;
}

/** +1 on a run of digits of one script, in that script. */
function bump(digits: string): string {
  const zero = /[٠-٩]/.test(digits) ? 0x0660 : /[۰-۹]/.test(digits) ? 0x06f0 : 0x30;
  const value = [...digits].reduce((n, d) => n * 10n + BigInt(d.charCodeAt(0) - zero), 0n) + 1n;
  return [...value.toString()].map((d) => String.fromCharCode(zero + Number(d))).join("");
}
