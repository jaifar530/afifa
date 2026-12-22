// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { roomKeys, sessionKeys, supervisionKeys, userKeys } from "../lib/queryKeys";
import { normalizeUserFromApi, normalizeUserPublic } from "../lib/profileDetails";
import { useApiMutation } from "../lib/useApiMutation";
import type { Paginated, RecitationPublic, Role, StudentProgress, User, UserNotificationItem, UserPublic, UserStats } from "../types";

type RoleFilter = "" | Role;

export type UsersListSortKey =
  | "name"
  | "email"
  | "role"
  | "gender"
  | "country_code"
  | "created_at";

export type UsersListSortOrder = "asc" | "desc";

export interface UsersListParams {
  search: string;
  role: RoleFilter;
  limit?: number;
  offset?: number;
  sort?: UsersListSortKey;
  order?: UsersListSortOrder;
  /** AF-018: false to skip the request (e.g. a search box not in use). */
  enabled?: boolean;
}

const USERS_PAGE_SIZE = 20;

export function useUsersList({
  search,
  role,
  limit = USERS_PAGE_SIZE,
  offset = 0,
  sort = "created_at",
  order = "desc",
  enabled = true,
}: UsersListParams) {
  const trimmedSearch = search.trim();
  return useQuery({
    queryKey: userKeys.list({
      search: trimmedSearch,
      role: role || undefined,
      limit,
      offset,
      sort,
      order,
    }),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Paginated<UserPublic>>("users", {
        signal,
        params: {
          limit,
          offset,
          sort,
          order,
          ...(role ? { role } : {}),
          ...(trimmedSearch ? { search: trimmedSearch } : {}),
        },
      });
      return data;
    },
    placeholderData: keepPreviousData,
    enabled,
  });
}

export { USERS_PAGE_SIZE };

export function useUsersStats() {
  return useQuery({
    queryKey: userKeys.stats(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<UserStats>("users/stats", { signal });
      return data;
    },
    staleTime: 60_000,
  });
}

export function useUser(id: string | undefined) {
  return useQuery({
    queryKey: userKeys.detail(id ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<UserPublic>(`users/${id}`, { signal });
      return normalizeUserPublic(data);
    },
    enabled: !!id,
  });
}

export function useStudentProgress(studentId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: userKeys.studentProgress(studentId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<StudentProgress>(`students/${studentId}/progress`, { signal });
      return data;
    },
    enabled: enabled && !!studentId,
    staleTime: 60_000,
  });
}

export function useStudentRecitations(
  studentId: string | undefined,
  options?: { enabled?: boolean; limit?: number; selectTop?: number },
) {
  const enabled = options?.enabled ?? true;
  const limit = options?.limit;
  const selectTop = options?.selectTop;

  return useQuery({
    queryKey: userKeys.studentRecitations(studentId ?? ""),
    queryFn: async ({ signal }) => {
      if (limit != null) {
        const { data } = await api.get<Paginated<RecitationPublic>>("recitations", {
          params: { limit },
          signal,
        });
        return data.items;
      }
      const { data } = await api.get<RecitationPublic[]>(`students/${studentId}/recitations`, { signal });
      return data;
    },
    enabled: enabled && !!studentId,
    staleTime: limit != null ? 30_000 : 0,
    select: (data) => (selectTop != null ? data.slice(0, selectTop) : data),
  });
}

interface CreateUserInput {
  name: string;
  email: string;
  /** AF-019: optional; without one the account is linked by Google sign-in. */
  password?: string;
  role: Role;
  gender?: "male" | "female" | null;
  birth_year?: number | null;
  country_code?: string | null;
}

export function useCreateUser(onSuccess?: () => void, onError?: (message: string) => void) {
  return useApiMutation<unknown, CreateUserInput>({
    mutationFn: (input) => api.request({ method: "post", url: "users", data: input }),
    invalidates: [userKeys.lists(), userKeys.stats()],
    onSuccess: () => onSuccess?.(),
    onError: (message) => onError?.(message),
  });
}

interface UpdateUserInput {
  id: string;
  name: string;
  email: string;
  gender?: "male" | "female" | null;
  birth_year?: number | null;
  country_code?: string | null;
  /** AF-017: all four parts, or absent. */
  name_parts?: {
    first_name: string;
    second_name: string;
    third_name: string;
    tribe_name: string;
  };
}

export function useUpdateUser(
  onSuccess?: () => void,
  onError?: (message: string, error: unknown) => void,
) {
  const queryClient = useQueryClient();
  return useApiMutation<unknown, UpdateUserInput>({
    mutationFn: (input) =>
      api.request({
        method: "put",
        url: `users/${input.id}`,
        // AF-019 phase 2: the role changes only through `useChangeUserRole`.
        data: {
          name: input.name,
          email: input.email,
          gender: input.gender,
          birth_year: input.birth_year,
          country_code: input.country_code,
          ...(input.name_parts ? { name_parts: input.name_parts } : {}),
        },
      }),
    invalidates: [userKeys.lists(), userKeys.stats()],
    onSuccess: async (_data, vars) => {
      await queryClient.invalidateQueries({ queryKey: userKeys.detail(vars.id) });
      onSuccess?.();
    },
    onError: (message, error) => onError?.(message, error),
  });
}

/** AF-031: `platform_staff` only with `staff_manage`; `admin` never (server command). */
export type ChangeableRole = "student" | "teacher" | "supervisor" | "platform_staff";

export interface ChangeRoleInput {
  id: string;
  role: ChangeableRole;
  /** Remove a student's pending and approved enrolments when she becomes a teacher. */
  drop_enrollments?: boolean;
  /** AF-019 phase 4: a supervisor's teachers move to this supervisor... */
  reassign_to?: string;
  /** ...or are left without a supervisor. */
  unassign?: boolean;
}

/**
 * AF-019 phase 2: `PUT /api/admin/users/{id}/role`, the only way to change a
 * role. Refusals come back as `{error, code}`: `has_enrollments` (ask, then
 * resend with `drop_enrollments`), `teacher_has_rooms`, `own_role`,
 * `admin_role_locked`, `invalid_role`; phase 4: `supervisor_has_teachers`
 * (409 with `count`: resend with `reassign_to` or `unassign`) and
 * `invalid_reassign`; AF-031: `account_locked` (rank rule) and
 * `staff_manage_required` (to or from `platform_staff`).
 */
export function useChangeUserRole(
  onSuccess?: (user: UserPublic) => void,
  onError?: (message: string, error: unknown) => void,
) {
  const queryClient = useQueryClient();
  return useApiMutation<UserPublic, ChangeRoleInput>({
    mutationFn: async (input) => {
      const { data } = await api.put<UserPublic>(`admin/users/${input.id}/role`, {
        role: input.role,
        ...(input.drop_enrollments ? { drop_enrollments: true } : {}),
        ...(input.reassign_to ? { reassign_to: input.reassign_to } : {}),
        ...(input.unassign ? { unassign: true } : {}),
      });
      return data;
    },
    invalidates: [userKeys.lists(), userKeys.stats(), supervisionKeys.all],
    onSuccess: async (user, vars) => {
      await queryClient.invalidateQueries({ queryKey: userKeys.detail(vars.id) });
      onSuccess?.(user);
    },
    onError: (message, error) => onError?.(message, error),
  });
}

export interface StaffInviteInput {
  email: string;
  name: string;
  /** AF-031: `platform_staff` with `staff_manage` (else `403 staff_manage_required`). */
  role: "teacher" | "supervisor" | "platform_staff";
  /** AF-019 phase 4: a new teacher's supervisor. */
  supervisor_id?: string;
  /** Language of the invitation e-mail. */
  locale?: string;
}

export interface StaffInviteResult {
  user: UserPublic;
  /** The invitation e-mail was queued (mail is configured on the server). */
  email_sent: boolean;
  /** Where she signs in with Google; the admin can send it herself. */
  sign_in_url: string;
}

/**
 * AF-019 phase 2: `POST /api/admin/staff`. An address that already has an
 * account answers `409 {code: "email_exists", id, role}`.
 */
export function useInviteStaff(
  onSuccess?: (result: StaffInviteResult) => void,
  onError?: (message: string, error: unknown) => void,
) {
  return useApiMutation<StaffInviteResult, StaffInviteInput>({
    mutationFn: async (input) => {
      const { data } = await api.post<StaffInviteResult>("admin/staff", input);
      return data;
    },
    invalidates: [userKeys.lists(), userKeys.stats(), supervisionKeys.all],
    onSuccess: (result) => onSuccess?.(result),
    onError: (message, error) => onError?.(message, error),
  });
}

/** AF-062: one room of the أميرة being deleted, with what it holds. */
export interface DeletePreviewRoom {
  id: string;
  name: string;
  is_active: boolean;
  /** Approved enrolments. */
  students: number;
  /** Pending enrolment requests. */
  pending: number;
  sessions_upcoming: number;
  /** Held, running, or whose time has come. */
  sessions_held: number;
  recitations: number;
  attendance: number;
  certificates: number;
  recordings: number;
  google_events: number;
  live: boolean;
}

/** Why her rooms may not be deleted with her (they hold a record). */
export type DeleteRoomsBlocker = "held_sessions" | "recitations" | "attendance" | "certificates" | "recordings";

/** AF-062: a teaching account the rooms can move to. */
export interface MoveCandidate {
  id: string;
  name: string;
  email: string;
  role: Role;
  /** Active rooms she teaches now. */
  rooms: number;
}

/** `GET /api/users/{id}/delete-preview` (AF-062). */
export interface DeletePreview {
  id: string;
  name: string;
  role: Role;
  rooms: DeletePreviewRoom[];
  totals: DeletePreviewRoom;
  /** The viewer may delete rooms with the account (super admin). */
  may_delete_rooms: boolean;
  delete_rooms_blockers: DeleteRoomsBlocker[];
  /** The account keeps a record of her own: only the super admin deletes it. */
  needs_super_admin: boolean;
  google_connected: boolean;
  candidates: MoveCandidate[];
}

export function useDeletePreview(id: string | null, enabled: boolean) {
  return useQuery({
    queryKey: userKeys.deletePreview(id ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<DeletePreview>(`users/${id}/delete-preview`, { signal });
      return data;
    },
    enabled: enabled && !!id,
    staleTime: 0,
    gcTime: 0,
  });
}

/** What becomes of the rooms of a أميرة who still has some (AF-062). */
export interface DeleteUserInput {
  id: string;
  /** Move every room of hers to this teaching account. */
  moveRoomsTo?: string;
  /** Delete her rooms with her (no record only; super admin). */
  deleteRooms?: boolean;
}

/**
 * `DELETE /api/users/{id}[?move_rooms_to=…|?delete_rooms=true]`. AF-031
 * refusals: `403 account_locked` (rank rule) and `409 user_has_history`
 * (only the super admin deletes an account with history). AF-062: `409
 * teacher_has_rooms` (neither choice), `400 invalid_move_target`, `409
 * rooms_have_history`, `403 delete_rooms_forbidden`, `409
 * teacher_session_live`, `409 teacher_time_clash`.
 */
export function useDeleteUser(onSuccess?: () => void, onError?: (message: string, error: unknown) => void) {
  return useApiMutation<unknown, string | DeleteUserInput>({
    mutationFn: (input) => {
      const { id, moveRoomsTo, deleteRooms } = typeof input === "string" ? { id: input } : input;
      const params: Record<string, string> = {};
      if (moveRoomsTo) params.move_rooms_to = moveRoomsTo;
      else if (deleteRooms) params.delete_rooms = "true";
      return api.request({ method: "delete", url: `users/${id}`, params });
    },
    invalidates: [userKeys.lists(), userKeys.stats(), roomKeys.all, sessionKeys.all, supervisionKeys.all],
    onSuccess: () => onSuccess?.(),
    onError: (message, error) => onError?.(message, error),
  });
}

export function useSendSessionGuide(onSuccess?: () => void, onError?: (message: string) => void) {
  const queryClient = useQueryClient();
  return useApiMutation<{ queued: boolean }, string>({
    mutationFn: async (userId) => {
      const { data } = await api.post<{ queued: boolean }>(`users/${userId}/send-session-guide`);
      return data;
    },
    onSuccess: (_data, userId) => {
      void queryClient.invalidateQueries({ queryKey: userKeys.notifications(userId) });
      onSuccess?.();
    },
    onError: (message) => onError?.(message),
  });
}

export function useSendProfileReminder(onSuccess?: () => void, onError?: (message: string) => void) {
  const queryClient = useQueryClient();
  return useApiMutation<{ queued: boolean }, string>({
    mutationFn: async (userId) => {
      const { data } = await api.post<{ queued: boolean }>(`users/${userId}/send-profile-reminder`);
      return data;
    },
    onSuccess: (_data, userId) => {
      void queryClient.invalidateQueries({ queryKey: userKeys.notifications(userId) });
      onSuccess?.();
    },
    onError: (message) => onError?.(message),
  });
}

export interface CustomTeacherEmailInput {
  subject: string;
  message: string;
  locale: string;
}

export interface CustomTeacherEmailPreview {
  subject: string;
  html: string;
  text: string;
}

export function usePreviewCustomTeacherEmail(
  userId: string,
  onError?: (message: string) => void,
) {
  return useApiMutation<CustomTeacherEmailPreview, CustomTeacherEmailInput>({
    mutationFn: async (input) => {
      const { data } = await api.post<CustomTeacherEmailPreview>(
        `users/${userId}/preview-custom-email`,
        input,
      );
      return data;
    },
    onError: (message) => onError?.(message),
  });
}

export function useSendCustomTeacherEmail(
  userId: string,
  onSuccess?: () => void,
  onError?: (message: string) => void,
) {
  const queryClient = useQueryClient();
  return useApiMutation<{ queued: boolean }, CustomTeacherEmailInput>({
    mutationFn: async (input) => {
      const { data } = await api.post<{ queued: boolean }>(`users/${userId}/send-custom-email`, input);
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: userKeys.notifications(userId) });
      onSuccess?.();
    },
    onError: (message) => onError?.(message),
  });
}

export function useUserNotifications(userId: string | undefined) {
  return useQuery({
    queryKey: userKeys.notifications(userId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<{ items: UserNotificationItem[] }>(`users/${userId}/notifications`, {
        signal,
      });
      return data.items;
    },
    enabled: !!userId,
    refetchInterval: (query) => {
      const items = query.state.data;
      if (!items?.some((item) => item.status === "queued" || item.status === "sending")) {
        return false;
      }
      return 5000;
    },
  });
}

export function useResendUserNotification(userId: string, onError?: (message: string) => void) {
  const queryClient = useQueryClient();
  return useApiMutation<{ queued: boolean }, string>({
    mutationFn: async (notificationId) => {
      const { data } = await api.post<{ queued: boolean }>(
        `users/${userId}/notifications/${notificationId}/resend`,
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: userKeys.notifications(userId) });
    },
    onError: (message) => onError?.(message),
  });
}

interface UpdatePasswordInput {
  current_password?: string;
  new_password: string;
}

export function useUpdatePassword(onSuccess?: () => void, onError?: (message: string) => void) {
  return useApiMutation<unknown, UpdatePasswordInput>({
    mutationFn: (input) =>
      api.request({
        method: "put",
        url: "auth/password",
        data: input,
      }),
    onSuccess: () => onSuccess?.(),
    onError: (message) => onError?.(message),
  });
}

export interface UpdateAuthProfileInput {
  name: string;
  gender?: "male" | "female" | null;
  birth_year?: number | null;
  country_code?: string | null;
}

export function useUpdateProfile(
  onSuccess?: (user: User) => void,
  onError?: (message: string) => void,
) {
  return useApiMutation<User, UpdateAuthProfileInput>({
    mutationFn: async (input) => {
      const { data } = await api.request<User>({
        method: "put",
        url: "auth/profile",
        data: input,
      });
      return normalizeUserFromApi(data);
    },
    onSuccess: (user) => onSuccess?.(user),
    onError: (message) => onError?.(message),
  });
}
