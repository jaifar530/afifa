// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: attendance (study section 12, owner comment C4).
// `/api/sessions/{id}/attendance-sheet` (+ `/not-held`), `/api/attendance/open`,
// `/api/attendance/overview`, `/api/me/teaching-reminders`.

import axios from "axios";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { attendanceKeys, inboxKeys, roomKeys, sessionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";

/** D27: the four statuses; `null` is undecided. */
export const ATTENDANCE_STATUSES = ["present", "late", "excused", "absent"] as const;
export type AttendanceStatus = (typeof ATTENDANCE_STATUSES)[number];

export type SheetKind = "live" | "meet" | "in_person";
export type NoticeTo = "supervisor" | "admins";
export type SheetState = "not_due" | "open" | "confirmed" | "not_held" | "cancelled";

export interface SheetRow {
  student_id: string;
  student_name: string;
  student_full_name: string;
  status: AttendanceStatus | null;
  /** The system's proposal for an undecided row (never stored). */
  proposed: AttendanceStatus | null;
  attendance_note: string | null;
  joined_at: string | null;
  left_at: string | null;
  join_clicks: number;
  attendance_source: string | null;
  /** AF-030: openings of the join link for this حلقة (older servers omit it). */
  link_openings?: number;
  /** AF-030: the first of them. */
  first_link_opening_at?: string | null;
  marked_by_name: string | null;
  marked_at: string | null;
  /** AF-035: minutes in the Google-made room, as seconds (older servers omit it). */
  present_seconds?: number | null;
  /** AF-035: how Google's list was tied to her (`remembered`: an account the أميرة confirmed before). */
  matched_by?: MeetMatchedBy | null;
  /** AF-035: her first joining and last leaving in Google Meet. */
  meet_first_joined_at?: string | null;
  meet_last_left_at?: string | null;
}

/** AF-035 (contract 1.4, "Attendance from Meet"): the reading of Google's list. */
export type MeetSheetState = "waiting" | "read" | "none";
export type ConfirmedHow = "teacher" | "auto_matched" | "auto_closed";
export type MeetParticipantKind = "signed_in" | "anonymous" | "phone";
export type MeetParticipantCategory = "guest" | "unregistered" | "other_user";
/** B3 (`attendance::meet`): her own account, one the أميرة remembered for her, or one she tied on this sheet. */
export type MeetMatchedBy = "google_id" | "remembered" | "teacher";
/** B3: the series' مشرفة, or a platform account (row 4 of plan 5.9.2). */
export type MeetStaffKind = "supervisor" | "admin" | "platform_staff";

/** Someone in the meeting nobody was tied to (guests with one typed name grouped). */
export interface MeetParticipant {
  id: string;
  ids?: string[];
  kind: MeetParticipantKind;
  category: MeetParticipantCategory;
  display_name: string | null;
  other_user_name?: string | null;
  first_joined_at: string | null;
  last_left_at: string | null;
  present_seconds: number | null;
  /** The server's name match: exactly one remaining student fits. */
  suggestion?: { student_id: string; name: string } | null;
  can_remember?: boolean;
}

/** A student with a seat not accounted for yet. */
export interface MeetStudent {
  student_id: string;
  name: string;
  reason: "not_seen" | "short_stay";
  present_seconds: number | null;
  opened_link_at: string | null;
  proposed: AttendanceStatus;
}

export interface MeetSheet {
  state: MeetSheetState;
  next_try_at?: string | null;
  read_at?: string | null;
  records_expire_at?: string | null;
  confirmed_how?: ConfirmedHow | null;
  held_seconds?: number | null;
  min_seconds?: number | null;
  summary?: { recognised: number; total: number } | null;
  participants?: MeetParticipant[];
  students?: MeetStudent[];
  staff_visitors?: { name: string; kind: MeetStaffKind }[];
  unregistered_count?: number;
  teacher_recognised?: boolean;
  can_refetch?: boolean;
}

/** `GET /api/rooms/{id}/meet-identities`: accounts the أميرة tied to a student of the سلسلة. */
export interface MeetIdentity {
  google_user_id: string;
  /** The student; for a «هذه أنا» account (`known_as: "teacher"`) the أميرة herself. */
  student_id: string;
  /** Her full name in Afifa. */
  name: string;
  /** Whose account it is: a student's, or the أميرة's own («هذه أنا»). Never the name in Meet. */
  known_as: "student" | "teacher" | null;
  confirmed_at: string;
  /** B3: the name Google last showed for this account in the series (null after the 30-day clean-up). */
  display_name?: string | null;
}

export interface AttendanceSheet {
  session_id: string;
  room_id: string;
  room_name: string;
  teacher_id: string;
  teacher_name: string;
  title: string | null;
  sequence_no: number | null;
  scheduled_at: string;
  duration_minutes: number;
  session_status: string;
  timezone: string;
  kind: SheetKind;
  course_id: string | null;
  late_after_minutes: number;
  tracked: boolean;
  due: boolean;
  due_at: string;
  notice_at: string | null;
  state: SheetState;
  confirmed_at: string | null;
  confirmed_by_name: string | null;
  not_held_reason: string | null;
  reminder_sent_at: string | null;
  supervisor_told_at: string | null;
  /** D33: who hears of it the next morning (no مشرفة, or her own: the admins). */
  notice_to?: NoticeTo;
  editor: "admin" | "teacher" | "supervisor" | null;
  can_edit: boolean;
  refusal: string | null;
  edit_until: string | null;
  can_confirm_now: boolean;
  rows: SheetRow[];
  /** AF-030: the last switch during the حلقة (Afifa room ↔ Google Meet). */
  venue_switched_at?: string | null;
  /** AF-035: Google's attendance list, for a حلقة held in a Google-made room; null otherwise. */
  meet?: MeetSheet | null;
}

export interface OpenAttendanceItem {
  session_id: string;
  room_id: string;
  room_name: string;
  teacher_id: string;
  teacher_name: string;
  teacher_full_name: string;
  sequence_no: number | null;
  title: string | null;
  scheduled_at: string;
  due_at: string;
  timezone: string;
  students: number;
  age_minutes: number;
  reminder_sent_at: string | null;
  supervisor_told_at: string | null;
  notice_to?: NoticeTo;
  /** AF-046: the series' مقرر (older servers omit them). */
  course_id?: string | null;
  course_name?: string | null;
}

export interface OverviewTeacher {
  teacher_id: string;
  name: string;
  full_name: string;
  on_time: number;
  late: number;
  open: number;
  not_held: number;
}

export interface OverviewSeries {
  room_id: string;
  name: string;
  teacher_id: string;
  teacher_name: string;
  held: number;
  attended: number;
  counted: number;
  percent: number | null;
}

export interface OverviewAbsence {
  student_id: string;
  name: string;
  full_name: string;
  room_id: string;
  room_name: string | null;
  teacher_name: string | null;
  streak: number;
  last_at: string;
}

export interface AttendanceOverview {
  course: { id: string; name_ar: string; timezone: string; attendance_certificate_percent: number } | null;
  teachers: OverviewTeacher[];
  series: OverviewSeries[];
  absences: OverviewAbsence[];
}

export interface UntitledItem {
  session_id: string;
  room_id: string;
  room_name: string;
  sequence_no: number | null;
  scheduled_at: string;
  timezone: string;
  /** AF-046: the series' مقرر (older servers omit them). */
  course_id?: string | null;
  course_name?: string | null;
}

export interface TeachingReminders {
  untitled: UntitledItem[];
  open_attendance: OpenAttendanceItem[];
}

/** Refusal codes of the attendance endpoints, each with `attendance.errors.<code>`. */
export const ATTENDANCE_ERROR_CODES = [
  "attendance_incomplete",
  "attendance_edit_window_closed",
  "attendance_read_only",
  "attendance_too_early",
  "attendance_not_held",
  "attendance_unknown_student",
  "session_cancelled",
  "reason_required",
  "reason_too_long",
  "invalid_status",
  "permission_disabled",
  "forbidden",
  "not_found",
  // AF-035: the 30 days of Google's records are over.
  "records_expired",
  // AF-035 (B3, `api/handlers/meet_attendance.rs`): the leftovers' calls.
  "meet_attendance_off",
  "meet_not_read",
  "participant_not_unknown",
  "nothing_to_undo",
  "not_a_meet_sheet",
  "google_unavailable",
] as const;

const ERROR_CODES = new Set<string>(ATTENDANCE_ERROR_CODES);

/** `attendance.errors.<code>` for a known refusal, else the generic one. */
export function attendanceErrorKey(err: unknown): string {
  if (axios.isAxiosError(err)) {
    const data = err.response?.data as { code?: unknown; error?: unknown } | undefined;
    const code = typeof data?.code === "string" ? data.code : typeof data?.error === "string" ? data.error : null;
    if (code && ERROR_CODES.has(code)) return `attendance.errors.${code}`;
  }
  return "attendance.errors.generic";
}

/** The status the sheet starts from: the stored one, else the proposal. */
export function initialStatus(row: SheetRow): AttendanceStatus | null {
  return row.status ?? row.proposed ?? null;
}

export function useAttendanceSheet(sessionId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: attendanceKeys.sheet(sessionId ?? ""),
    queryFn: async ({ signal }) =>
      (await api.get<AttendanceSheet>(`sessions/${sessionId}/attendance-sheet`, { signal })).data,
    enabled: !!sessionId && enabled,
    retry: false,
  });
}

export interface SaveSheetInput {
  rows: { student_id: string; status: AttendanceStatus | null }[];
  confirm: boolean;
}

const afterWrite = (sessionId: string) => [
  attendanceKeys.sheet(sessionId),
  attendanceKeys.open(),
  attendanceKeys.teachingReminders(),
  sessionKeys.detail(sessionId),
  inboxKeys.all,
];

export function useSaveAttendanceSheet(
  sessionId: string,
  onSuccess?: (sheet: AttendanceSheet) => void,
  onError?: (err: unknown) => void,
) {
  return useApiMutation<AttendanceSheet, SaveSheetInput>({
    mutationFn: async (input) =>
      (await api.put<AttendanceSheet>(`sessions/${sessionId}/attendance-sheet`, input)).data,
    invalidates: afterWrite(sessionId),
    onSuccess: (data) => onSuccess?.(data),
    onError: (_m, err) => onError?.(err),
  });
}

export function useNotHeld(
  sessionId: string,
  onSuccess?: (sheet: AttendanceSheet) => void,
  onError?: (err: unknown) => void,
) {
  return useApiMutation<AttendanceSheet, { reason: string }>({
    mutationFn: async (input) =>
      (await api.post<AttendanceSheet>(`sessions/${sessionId}/attendance-sheet/not-held`, input)).data,
    invalidates: afterWrite(sessionId),
    onSuccess: (data) => onSuccess?.(data),
    onError: (_m, err) => onError?.(err),
  });
}

export function useOpenAttendance(enabled = true) {
  return useQuery({
    queryKey: attendanceKeys.open(),
    queryFn: async ({ signal }) =>
      (await api.get<{ items: OpenAttendanceItem[] }>("attendance/open", { signal })).data.items ?? [],
    enabled,
  });
}

export function useAttendanceOverview(courseId: string | null, enabled = true) {
  return useQuery({
    queryKey: attendanceKeys.overview(courseId),
    queryFn: async ({ signal }) =>
      (
        await api.get<AttendanceOverview>("attendance/overview", {
          signal,
          params: courseId ? { course_id: courseId } : undefined,
        })
      ).data,
    enabled,
  });
}

export function useTeachingReminders(enabled = true) {
  return useQuery({
    queryKey: attendanceKeys.teachingReminders(),
    queryFn: async ({ signal }): Promise<TeachingReminders> => {
      const data = (await api.get<Partial<TeachingReminders>>("me/teaching-reminders", { signal })).data;
      return {
        untitled: Array.isArray(data?.untitled) ? data.untitled : [],
        open_attendance: Array.isArray(data?.open_attendance) ? data.open_attendance : [],
      };
    },
    enabled,
    staleTime: 60_000,
  });
}

/** Groups the open حلقات by أميرة, in the order they come (oldest first). */
export function groupByTeacher(items: OpenAttendanceItem[]): { teacherId: string; name: string; items: OpenAttendanceItem[] }[] {
  const out: { teacherId: string; name: string; items: OpenAttendanceItem[] }[] = [];
  for (const it of items) {
    let g = out.find((x) => x.teacherId === it.teacher_id);
    if (!g) {
      g = { teacherId: it.teacher_id, name: it.teacher_full_name || it.teacher_name, items: [] };
      out.push(g);
    }
    g.items.push(it);
  }
  return out;
}

/** The leftovers of a Meet sheet, with the arrays defaulted (B3's fields are all optional here). */
export function meetLeftovers(meet: MeetSheet): {
  participants: MeetParticipant[];
  students: MeetStudent[];
  total: number;
  recognised: number;
} {
  const participants = Array.isArray(meet.participants) ? meet.participants : [];
  const students = Array.isArray(meet.students) ? meet.students : [];
  const total = meet.summary?.total ?? 0;
  const recognised = meet.summary?.recognised ?? Math.max(0, total - students.length);
  return { participants, students, total, recognised };
}

export type MeetAttendanceAction =
  | { action: "assign"; participant_id: string; student_id: string; remember: boolean }
  | { action: "not-mine"; participant_id: string }
  | { action: "this-is-me"; participant_id: string }
  | { action: "not-her"; student_id: string }
  | { action: "refetch" };

/**
 * AF-035: the leftovers' calls (`POST /api/sessions/{id}/meet-attendance/<action>`).
 * Each answers the whole sheet, which replaces the cached one, so statuses she
 * picked for the other students on the screen are kept.
 */
export function useMeetAttendanceAction(sessionId: string, onError?: (err: unknown) => void) {
  const qc = useQueryClient();
  return useApiMutation<AttendanceSheet, MeetAttendanceAction>({
    mutationFn: async ({ action, ...body }) =>
      (await api.post<AttendanceSheet>(`sessions/${sessionId}/meet-attendance/${action}`, body)).data,
    invalidates: [attendanceKeys.open(), attendanceKeys.teachingReminders(), sessionKeys.detail(sessionId)],
    onSuccess: (data) => {
      if (data && typeof data === "object" && "rows" in data) {
        qc.setQueryData(attendanceKeys.sheet(sessionId), data);
        // assign / this-is-me / not-her change the سلسلة's remembered accounts.
        if (data.room_id) void qc.invalidateQueries({ queryKey: roomKeys.meetIdentities(data.room_id) });
      } else void qc.invalidateQueries({ queryKey: attendanceKeys.sheet(sessionId) });
    },
    onError: (_m, err) => onError?.(err),
  });
}

/** AF-035: the accounts remembered for the سلسلة's students (the sheet's rights; others get 403). */
export function useMeetIdentities(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: roomKeys.meetIdentities(roomId ?? ""),
    queryFn: async ({ signal }) => {
      const data = (await api.get<MeetIdentity[]>(`rooms/${roomId}/meet-identities`, { signal })).data;
      return Array.isArray(data) ? data : [];
    },
    enabled: !!roomId && enabled,
    retry: false,
  });
}

export function useForgetMeetIdentity(roomId: string, onError?: (err: unknown) => void) {
  return useApiMutation<unknown, string>({
    mutationFn: async (googleUserId) =>
      (await api.delete(`rooms/${roomId}/meet-identities/${encodeURIComponent(googleUserId)}`)).data,
    invalidates: [roomKeys.meetIdentities(roomId), attendanceKeys.all],
    onError: (_m, err) => onError?.(err),
  });
}
