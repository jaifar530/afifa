// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: المقررات, series (سلاسل الحلقات), places and titles.
// Admin: `/api/admin/courses*`. Staff: `/api/courses/{id}/series*`,
// `/api/series/{id}*`, `/api/places*`, `/api/sessions/{id}/title|place`.
// Every signed-in user: `/api/courses/current`.

import axios from "axios";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { courseKeys, roomKeys, sessionKeys, supervisionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";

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
}

export interface Course {
  id: string;
  name_ar: string;
  name_en: string | null;
  academic_year: string;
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
}

export interface CurrentCourse {
  course: Course | null;
  teacher_add_closed: boolean;
}

export interface CourseInput {
  name_ar: string;
  name_en?: string | null;
  academic_year: string;
  registration_opens_at: string;
  registration_closes_at: string;
  teaching_starts_on?: string;
  teaching_ends_on?: string;
  default_capacity?: number;
  default_duration_minutes?: number;
  /** AF-035 (0..100, default 50). */
  meet_min_presence_percent?: number;
  breaks?: CourseBreak[];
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
]);

/** `courses.errors.<code>` for a known API refusal, else null. */
export function courseErrorKey(err: unknown): string | null {
  if (!axios.isAxiosError(err)) return null;
  const data = err.response?.data as { code?: unknown; error?: unknown } | undefined;
  const code = typeof data?.code === "string" ? data.code : typeof data?.error === "string" ? data.error : null;
  if (code && ERROR_CODES.has(code)) return `courses.errors.${code}`;
  return null;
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

export function useCourseSeries(courseId: string | undefined, teacherId?: string | null) {
  return useQuery({
    queryKey: courseKeys.series(courseId ?? "", teacherId),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Series[]>(`courses/${courseId}/series`, {
        signal,
        params: teacherId ? { teacher_id: teacherId } : undefined,
      });
      return Array.isArray(data) ? data : [];
    },
    enabled: !!courseId,
  });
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
