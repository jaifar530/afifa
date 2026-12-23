// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: supervision. The admin assigns teachers to supervisors
// (`GET /api/admin/supervision`, `PUT /api/admin/supervision/{teacher_id}`);
// a supervisor (and the admin) reads her teachers' figures, halaqat, sessions
// and students (`GET /api/supervision/teachers...`). View only: every manage
// action on her teachers' halaqat waits for phase 5.

import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { supervisionKeys, userKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import type { SupervisorRef } from "../types";

/** A teacher on the admin's board. */
export interface BoardTeacher {
  id: string;
  name: string;
  email: string;
  rooms_count: number;
  students_count: number;
  never_signed_in: boolean;
}

export interface BoardSupervisor {
  id: string;
  name: string;
  email: string;
  /** AF-065 phase 2: a مشرفة الأميرات or a مشرفة المنصة; absent on older servers (the first). */
  role?: "supervisor" | "platform_staff";
  never_signed_in: boolean;
  teachers: BoardTeacher[];
}

export interface SupervisionBoard {
  supervisors: BoardSupervisor[];
  /** Teachers with no supervisor («بلا مشرفة»). */
  unassigned: BoardTeacher[];
}

/** One teacher with the figures of study 6.2. Rates are percentages (0–100). */
export interface TeacherCard {
  id: string;
  name: string;
  full_name: string;
  email: string;
  phone: string | null;
  country_code: string | null;
  qiraat_taught: string[];
  last_seen_at: string | null;
  calendar_connected: boolean;
  supervisor: SupervisorRef | null;
  rooms_count: number;
  students_count: number;
  pending_count: number;
  sessions_held_30d: number;
  sessions_cancelled_30d: number;
  attendance_rate_30d: number | null;
  last_session_at: string | null;
  next_session_at: string | null;
  /** AF-024: her institution (the places of her حضوري series). */
  institution_code?: string | null;
}

export interface TeachersTotals {
  teachers: number;
  rooms: number;
  students: number;
  pending: number;
  /** Sessions from today through the next 7 days, cancelled ones left out. */
  sessions_week: number;
}

export interface TeachersResponse {
  teachers: TeacherCard[];
  totals: TeachersTotals;
}

export interface TeacherRoom {
  id: string;
  name: string;
  is_active: boolean;
  is_public: boolean;
  halaqah_type: string;
  riwaya: string;
  max_students: number;
  enrolled_count: number;
  pending_count: number;
  created_at: string;
  next_session_at: string | null;
  last_session_at: string | null;
}

export interface TeacherSession {
  id: string;
  room_id: string;
  room_name: string;
  title: string | null;
  scheduled_at: string;
  duration_minutes: number;
  status: string;
  attended_count: number;
  attendance_count: number;
}

/** The card, her halaqat and her sessions of the last and next 30 days. */
export interface TeacherDetail extends TeacherCard {
  rooms: TeacherRoom[];
  sessions: TeacherSession[];
}

export interface TeacherStudent {
  id: string;
  name: string;
  full_name: string;
  email: string;
  phone: string | null;
  country_code: string | null;
  country: string | null;
  rooms: { id: string; name: string; since: string | null }[];
  since: string | null;
  /** Percentage (0–100) over the completed sessions of this teacher's halaqat. */
  attendance_rate: number | null;
  last_recitation_at: string | null;
  /** AF-049 S2 (B3): the furthest آية in the سورة of the مقرر of her seat in one
   * of this أميرة's series (null while nothing is counted, or with no such مقرر). */
  surah_furthest_ayah?: number | null;
  /** AF-049 S2: that سورة's آيات; null when there is no such مقرر with a سورة. */
  surah_ayahs_total?: number | null;
}

/** A teacher needs a look: no session in 14 days, or requests waiting. */
export const QUIET_DAYS = 14;

export function teacherNeedsAttention(card: TeacherCard, now: Date = new Date()): {
  quiet: boolean;
  pending: boolean;
} {
  const last = card.last_session_at ? new Date(card.last_session_at).getTime() : null;
  const quiet = last === null || now.getTime() - last > QUIET_DAYS * 24 * 60 * 60 * 1000;
  return { quiet, pending: card.pending_count > 0 };
}

/** Teachers that need a look first, then by name. */
export function sortForHome(cards: TeacherCard[], now: Date = new Date()): TeacherCard[] {
  const weight = (c: TeacherCard) => {
    const look = teacherNeedsAttention(c, now);
    return look.quiet || look.pending ? 0 : 1;
  };
  return [...cards].sort((a, b) => weight(a) - weight(b) || a.name.localeCompare(b.name));
}

export function useSupervisionBoard(enabled = true) {
  return useQuery({
    queryKey: supervisionKeys.board(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<SupervisionBoard>("admin/supervision", { signal });
      return data;
    },
    enabled,
  });
}

export interface AssignInput {
  teacherId: string;
  /** `null` leaves her without a supervisor. */
  supervisorId: string | null;
}

export interface AssignResult {
  teacher_id: string;
  supervisor: SupervisorRef | null;
}

/**
 * `PUT /api/admin/supervision/{teacher_id}`. Refusals: `not_a_teacher`,
 * `not_a_supervisor` (400), `not_found` (404).
 */
export function useAssignSupervisor(
  onSuccess?: (result: AssignResult) => void,
  onError?: (message: string, error: unknown) => void,
) {
  return useApiMutation<AssignResult, AssignInput>({
    mutationFn: async ({ teacherId, supervisorId }) => {
      const { data } = await api.put<AssignResult>(`admin/supervision/${teacherId}`, {
        supervisor_id: supervisorId,
      });
      return data;
    },
    invalidates: [supervisionKeys.all, userKeys.all],
    onSuccess: (result) => onSuccess?.(result),
    onError: (message, error) => onError?.(message, error),
  });
}

/** Her teachers (the admin: all, or `supervisorId`'s). */
export function useSupervisedTeachers(supervisorId?: string, enabled = true) {
  return useQuery({
    queryKey: supervisionKeys.teachers(supervisorId),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<TeachersResponse>("supervision/teachers", {
        signal,
        params: supervisorId ? { supervisor_id: supervisorId } : undefined,
      });
      return data;
    },
    enabled,
  });
}

export function useSupervisedTeacher(id: string | undefined) {
  return useQuery({
    queryKey: supervisionKeys.teacher(id ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<TeacherDetail>(`supervision/teachers/${id}`, { signal });
      return data;
    },
    enabled: !!id,
  });
}

export function useSupervisedTeacherStudents(id: string | undefined, enabled = true) {
  return useQuery({
    queryKey: supervisionKeys.teacherStudents(id ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<TeacherStudent[]>(`supervision/teachers/${id}/students`, { signal });
      return data;
    },
    enabled: !!id && enabled,
  });
}
