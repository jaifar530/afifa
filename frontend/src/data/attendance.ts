// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: attendance (study section 12, owner comment C4).
// `/api/sessions/{id}/attendance-sheet` (+ `/not-held`), `/api/attendance/open`,
// `/api/attendance/overview`, `/api/me/teaching-reminders`.

import axios from "axios";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { attendanceKeys, inboxKeys, sessionKeys } from "../lib/queryKeys";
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
