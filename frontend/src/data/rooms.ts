// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { can } from "../lib/permissions";
import { roomKeys, scheduleKeys, sessionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import type {
  Enrollment,
  EnrollmentWithStatus,
  HalaqahType,
  JoinResult,
  MyEnrollmentStatus,
  Paginated,
  QuranRiwaya,
  RecitationPublic,
  Room,
  RoomSchedule,
  RoomStats,
  SessionPublic,
  StudentOption,
  TeacherOption,
  User,
} from "../types";

type ActiveFilter = "all" | "active" | "inactive";
type MyStatusFilter = "" | "approved" | "pending";

interface RoomsListFilters {
  search: string;
  activeFilter: ActiveFilter;
  halaqahFilter: HalaqahType | "";
  riwayaFilter: QuranRiwaya | "";
  myStatusFilter: MyStatusFilter;
  /** Cache key only. */
  role?: string;
  /** AF-019: the user joins halaqat (`room_join`), so the "my status" tabs apply. */
  joinsRooms?: boolean;
}

interface RoomsListQueryParams {
  search?: string;
  active?: boolean;
  is_public?: boolean;
  my_status?: "" | "approved" | "pending" | "none";
  limit?: number;
  /** AF-065: only the halaqat she teaches herself (server `mine=true`). */
  mine?: boolean;
}

export function useRoomsList(
  keyRole: string,
  params?: RoomsListQueryParams,
  options?: { enabled?: boolean; staleTime?: number; select?: (items: Room[]) => Room[] },
) {
  return useQuery({
    queryKey: roomKeys.list({
      search: params?.search ?? "",
      active: params?.active == null ? "all" : params.active ? "active" : "archived",
      myStatus: params?.my_status === "none" ? "" : params?.my_status,
      role: keyRole,
    }),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Paginated<Room>>("rooms", { signal, params });
      return data.items;
    },
    enabled: options?.enabled ?? true,
    staleTime: options?.staleTime,
    select: options?.select,
  });
}

export function useRoomsWithStats(filters: RoomsListFilters) {
  return useQuery({
    queryKey: roomKeys.list({
      search: filters.search,
      active: filters.activeFilter === "inactive" ? "archived" : filters.activeFilter,
      halaqahType: filters.halaqahFilter || undefined,
      riwaya: filters.riwayaFilter || undefined,
      myStatus: filters.myStatusFilter || undefined,
      role: filters.role,
    }),
    queryFn: async ({ signal }) => {
      const [statsRes, roomsRes] = await Promise.all([
        api.get<RoomStats>("rooms/stats", { signal }),
        api.get<Paginated<Room>>("rooms", {
          signal,
          params: {
            ...(filters.search.trim() ? { search: filters.search.trim() } : {}),
            ...(filters.activeFilter === "all" ? {} : { active: filters.activeFilter === "active" }),
            ...(filters.halaqahFilter ? { halaqah_type: filters.halaqahFilter } : {}),
            ...(filters.riwayaFilter ? { riwaya: filters.riwayaFilter } : {}),
            ...(filters.joinsRooms && filters.myStatusFilter ? { my_status: filters.myStatusFilter } : {}),
          },
        }),
      ]);
      return { stats: statsRes.data, rooms: roomsRes.data.items };
    },
  });
}

export function useRoomsStats(enabled = true) {
  return useQuery({
    queryKey: roomKeys.stats(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<RoomStats>("rooms/stats", { signal });
      return data;
    },
    enabled,
    staleTime: 60_000,
    refetchOnWindowFocus: false,
  });
}

export function useArchivedRooms() {
  return useQuery({
    queryKey: roomKeys.archived(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Paginated<Room>>("rooms", {
        signal,
        params: { active: false },
      });
      return data.items;
    },
  });
}

export function useRoom(id: string | undefined) {
  return useQuery({
    queryKey: roomKeys.detail(id ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Room>(`rooms/${id}`, { signal });
      return data;
    },
    enabled: !!id,
    retry: (failureCount, error) => {
      const status = (error as { response?: { status?: number } })?.response?.status;
      if (status === 403) return false;
      return failureCount < 2;
    },
  });
}

export function useCompleteRoomSetup(roomId: string) {
  const qc = useQueryClient();
  return useApiMutation<{ setup_completed_at: string }, void>({
    mutationFn: async () => {
      const { data } = await api.put<{ setup_completed_at: string }>(
        `rooms/${roomId}/setup-complete`,
      );
      return data;
    },
    onSuccess: (data) => {
      // Into the cache at once: the halaqah page, opened right after, reads it
      // and must not send her back to the setup on the stale value.
      qc.setQueryData<Room>(roomKeys.detail(roomId), (old) =>
        old ? { ...old, setup_completed_at: data.setup_completed_at } : old,
      );
      void qc.invalidateQueries({ queryKey: roomKeys.detail(roomId) });
    },
  });
}

export function useMyEnrollment(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: roomKeys.myEnrollment(roomId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<MyEnrollmentStatus>(`rooms/${roomId}/my-enrollment`, { signal });
      return data;
    },
    enabled: !!roomId && enabled,
    staleTime: 30_000,
  });
}

export function useRoomEnrollments(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: roomKeys.enrollments(roomId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Enrollment[]>(`rooms/${roomId}/enrollments`, { signal });
      return data;
    },
    enabled: !!roomId && enabled,
  });
}

export function useRoomPendingRequests(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: roomKeys.pending(roomId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<EnrollmentWithStatus[]>(`rooms/${roomId}/enrollments/pending`, { signal });
      return data;
    },
    enabled: !!roomId && enabled,
  });
}

export function useRoomSchedules(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: scheduleKeys.list(roomId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<RoomSchedule[]>(`rooms/${roomId}/schedules`, { signal });
      return data;
    },
    enabled: !!roomId && enabled,
  });
}

export function useRoomSessionsList(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: roomKeys.sessions(roomId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<SessionPublic[]>(`rooms/${roomId}/sessions`, { signal });
      return data;
    },
    enabled: !!roomId && enabled,
  });
}

export function useRoomRecentRecitations(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: roomKeys.recitations(roomId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Paginated<RecitationPublic>>("recitations", {
        signal,
        params: { room_id: roomId },
      });
      return data.items.slice(0, 15);
    },
    enabled: !!roomId && enabled,
  });
}

export function useRoomTeachers(enabled = true) {
  return useQuery({
    queryKey: roomKeys.teachersList(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<TeacherOption[]>("teachers", { signal });
      return data;
    },
    enabled,
    staleTime: 5 * 60_000,
  });
}

export function useAvailableStudentsForRoom(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: roomKeys.studentsList(roomId),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<StudentOption[]>("students", {
        params: { exclude_room_id: roomId },
        signal,
      });
      return data;
    },
    enabled: !!roomId && enabled,
    staleTime: 60_000,
  });
}

export function useTeacherScopedStudents(user: User | null, enabled = true) {
  return useQuery({
    queryKey: [
      ...roomKeys.studentsList(),
      { scope: can(user, "scope_all") ? "all" : `teacher:${user?.id ?? ""}` },
    ] as const,
    queryFn: async ({ signal }) => {
      if (!user) return [] as StudentOption[];
      if (can(user, "scope_all")) {
        const { data } = await api.get<StudentOption[]>("students", { signal });
        return data;
      }
      const { data: roomsPage } = await api.get<Paginated<Room>>("rooms", { signal });
      const mine = roomsPage.items.filter((r) => r.teacher_id === user.id);
      const map = new Map<string, StudentOption>();
      for (const r of mine) {
        try {
          const { data: ens } = await api.get<
            { student_id: string; student_name: string }[]
          >(`rooms/${r.id}/enrollments`, { signal });
          for (const e of ens) {
            if (!map.has(e.student_id)) {
              map.set(e.student_id, { id: e.student_id, name: e.student_name });
            }
          }
        } catch (err) {
          if ((err as { name?: string })?.name === "CanceledError") throw err;
        }
      }
      return [...map.values()].sort((a, b) => a.name.localeCompare(b.name));
    },
    enabled: can(user, "students_list") && enabled,
    staleTime: 60_000,
  });
}

export function useCreateRoom(onSuccess?: (room: Room) => void, onError?: (message: string) => void) {
  const qc = useQueryClient();
  return useApiMutation<Room, unknown>({
    mutationFn: async (input: unknown) => {
      const { data } = await api.request<Room>({ method: "post", url: "rooms", data: input });
      return data;
    },
    invalidates: [roomKeys.lists(), roomKeys.stats()],
    onSuccess: async (data) => {
      await qc.invalidateQueries({ queryKey: roomKeys.detail(data.id) });
      onSuccess?.(data);
    },
    onError: (message) => onError?.(message),
  });
}

export function useUpdateRoom(onSuccess?: () => void, onError?: (message: string) => void) {
  const queryClient = useQueryClient();
  return useApiMutation({
    mutationFn: ({ id, ...rest }: { id: string } & Record<string, unknown>) =>
      api.request({ method: "put", url: `rooms/${id}`, data: rest }),
    onSuccess: async (_data, vars) => {
      await queryClient.invalidateQueries({ queryKey: roomKeys.detail(vars.id) });
      await queryClient.invalidateQueries({ queryKey: roomKeys.lists() });
      await queryClient.invalidateQueries({ queryKey: roomKeys.stats() });
      onSuccess?.();
    },
    onError: (message) => onError?.(message),
  });
}

export function useArchiveRoom(onSuccess?: () => void, onError?: (message: string) => void) {
  return useApiMutation({
    mutationFn: (id: string) => api.request({ method: "delete", url: `rooms/${id}` }),
    // Sessions (live banner / cockpit) and schedules must refresh after archive cancels open activity.
    invalidates: [
      roomKeys.lists(),
      roomKeys.archived(),
      roomKeys.stats(),
      sessionKeys.all,
      scheduleKeys.all,
    ],
    onSuccess: () => onSuccess?.(),
    onError: (message) => onError?.(message),
  });
}

export function useUnarchiveRoom(onSuccess?: () => void, onError?: (message: string) => void) {
  return useApiMutation({
    mutationFn: (id: string) => api.request({ method: "put", url: `rooms/${id}`, data: { is_active: true } }),
    invalidates: [roomKeys.archived(), roomKeys.lists(), roomKeys.stats(), sessionKeys.all, scheduleKeys.all],
    onSuccess: () => onSuccess?.(),
    onError: (message) => onError?.(message),
  });
}

/** Hard-delete an archived halaqah. Active rooms must be archived first (API returns 409). */
export function usePurgeRoom(onSuccess?: () => void, onError?: (message: string) => void) {
  const queryClient = useQueryClient();
  return useApiMutation({
    mutationFn: (id: string) => api.request({ method: "delete", url: `rooms/${id}/permanent` }),
    invalidates: [
      roomKeys.lists(),
      roomKeys.archived(),
      roomKeys.stats(),
      sessionKeys.all,
      scheduleKeys.all,
    ],
    onSuccess: async (_data, id) => {
      await queryClient.removeQueries({ queryKey: roomKeys.detail(id) });
      onSuccess?.();
    },
    onError: (message) => onError?.(message),
  });
}

export function useJoinRoom(onSuccess?: (result: JoinResult) => void, onError?: (message: string) => void) {
  return useApiMutation<JoinResult, string>({
    mutationFn: async (roomId) => {
      const { data } = await api.request<JoinResult>({ method: "post", url: `rooms/${roomId}/join` });
      return data;
    },
    invalidates: [roomKeys.lists(), roomKeys.stats()],
    onSuccess: (data) => onSuccess?.(data),
    onError: (message) => onError?.(message),
  });
}

export function useWithdrawRoom(roomId: string, onSuccess?: () => void, onError?: (message: string) => void) {
  return useApiMutation({
    mutationFn: () => api.request({ method: "delete", url: `rooms/${roomId}/my-enrollment` }),
    invalidates: [
      roomKeys.detail(roomId),
      roomKeys.enrollments(roomId),
      roomKeys.lists(),
      roomKeys.stats(),
    ],
    onSuccess: () => onSuccess?.(),
    onError: (message) => onError?.(message),
  });
}

export function useEnrollStudent(
  roomId: string,
  onSuccess?: () => void,
  onError?: (message: string, err: unknown) => void,
) {
  return useApiMutation({
    mutationFn: (student: StudentOption) =>
      api.request({ method: "post", url: `rooms/${roomId}/enrollments`, data: { student_id: student.id } }),
    invalidates: [
      roomKeys.enrollments(roomId),
      roomKeys.detail(roomId),
      roomKeys.lists(),
      roomKeys.studentsList(roomId),
      roomKeys.pending(roomId),
    ],
    onSuccess: () => onSuccess?.(),
    onError: (message, err) => onError?.(message, err),
  });
}

/**
 * AF-024 phase C: the series a student already holds when a direct add is
 * refused `already_in_series` (the staff's pointer to «نقل»), else null.
 * AF-046: also `already_in_other_course` (her seat in another مقرر of the
 * year, `room_id` in the refusal).
 */
export function seriesOfRefusal(err: unknown): string | null {
  const data = (
    err as { response?: { data?: { code?: unknown; series_id?: unknown; room_id?: unknown } } } | null
  )?.response?.data;
  if (data?.code === "already_in_series" && typeof data.series_id === "string") return data.series_id;
  if (data?.code === "already_in_other_course" && typeof data.room_id === "string") return data.room_id;
  return null;
}

export function useRemoveEnrolledStudent(
  roomId: string,
  onSuccess?: () => void,
  onError?: (message: string) => void,
) {
  return useApiMutation({
    mutationFn: (enrollmentId: string) =>
      api.request({ method: "delete", url: `rooms/${roomId}/enrollments/${enrollmentId}` }),
    invalidates: [
      roomKeys.enrollments(roomId),
      roomKeys.detail(roomId),
      roomKeys.pending(roomId),
    ],
    onSuccess: () => onSuccess?.(),
    onError: (message) => onError?.(message),
  });
}

/** AF-019 phase 5: answer of `POST /api/rooms/{id}/enrollments/{id}/move`. */
export interface MovedEnrollment {
  id: string;
  room_id: string;
  from_room_id: string;
  student_id: string;
  student_name: string;
  enrolled_at: string;
  /** AF-046: the move crossed into another مقرر of the year. */
  course_changed?: boolean;
}

/**
 * AF-019 phase 5: moves an approved student of `roomId` to another halaqah
 * (the admin; a supervisor between her teachers' halaqat).
 */
export function useMoveEnrollment(
  roomId: string,
  onSuccess?: (moved: MovedEnrollment) => void,
  onError?: (message: string) => void,
) {
  return useApiMutation({
    mutationFn: async ({ enrollmentId, toRoomId }: { enrollmentId: string; toRoomId: string }) => {
      const { data } = await api.post<MovedEnrollment>(`rooms/${roomId}/enrollments/${enrollmentId}/move`, {
        to_room_id: toRoomId,
      });
      return data;
    },
    // Both halaqat change: their students, counts and lists.
    invalidates: [roomKeys.all],
    onSuccess: (moved) => onSuccess?.(moved),
    onError: (message) => onError?.(message),
  });
}

export function useApprovePendingEnrollment(
  roomId: string,
  onSuccess?: () => void,
  onError?: (message: string) => void,
) {
  return useApiMutation({
    mutationFn: (enrollmentId: string) =>
      api.request({ method: "put", url: `rooms/${roomId}/enrollments/${enrollmentId}/approve` }),
    invalidates: [
      roomKeys.pending(roomId),
      roomKeys.enrollments(roomId),
      roomKeys.detail(roomId),
    ],
    onSuccess: () => onSuccess?.(),
    onError: (message) => onError?.(message),
  });
}

export function useRejectPendingEnrollment(
  roomId: string,
  onSuccess?: () => void,
  onError?: (message: string) => void,
) {
  return useApiMutation({
    mutationFn: (enrollmentId: string) =>
      api.request({ method: "put", url: `rooms/${roomId}/enrollments/${enrollmentId}/reject` }),
    invalidates: [
      roomKeys.pending(roomId),
      roomKeys.enrollments(roomId),
      roomKeys.detail(roomId),
    ],
    onSuccess: () => onSuccess?.(),
    onError: (message) => onError?.(message),
  });
}

export function useInvalidateRoomSessions(roomId: string) {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: roomKeys.sessions(roomId) });
}

export function useInvalidateRoomRecitations(roomId: string) {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: roomKeys.recitations(roomId) });
}

export interface StudentMemoryLastStop {
  surah: number;
  ayah_end: number;
  at: string;
}

export interface StudentMemoryNextTarget {
  surah: number;
  ayah_start: number;
  ayah_end: number;
  recitation_id: string;
}

export interface StudentMemoryRow {
  student_id: string;
  student_name: string;
  last_stop: StudentMemoryLastStop | null;
  /** AF-052: her newest graded or completed recitation of the series' مقرر's
   * سورة in this room (the rule of `last_stop`, filtered to that سورة); null
   * in a free حلقة, a مقرر with no سورة, or while she has none. Absent on an
   * older server. */
  surah_last_stop?: StudentMemoryLastStop | null;
  recurring_error: string | null;
  next_target: StudentMemoryNextTarget | null;
  /** AF-049 S2 (B3): the furthest آية she covered in the سورة of this series'
   * مقرر (null while nothing is counted, or outside such a series). */
  surah_furthest_ayah?: number | null;
  /** AF-049 S2: that سورة's آيات; null in a free حلقة or a مقرر with no سورة. */
  surah_ayahs_total?: number | null;
}

/** Teacher/admin: per-enrollee last stop, recurring error, next planned target. */
export function useRoomStudentMemory(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: roomKeys.studentMemory(roomId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<StudentMemoryRow[]>(`rooms/${roomId}/student-memory`, {
        signal,
      });
      return data;
    },
    enabled: enabled && !!roomId,
    staleTime: 60_000,
  });
}
