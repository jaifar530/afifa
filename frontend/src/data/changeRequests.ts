// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: change requests (study R8, D9-D11, owner question 5).
// The أميرة asks to move or cancel one of her future حلقات
// (`POST /api/sessions/{id}/change-requests`), or her whole series while the
// admin's switch is on (`POST /api/series/{id}/change-requests`); her مشرفة
// (or the admin) approves or rejects (`/api/change-requests/{id}/approve|reject`);
// she may withdraw a pending one. Lists: `/api/me/change-requests` (hers) and
// `/api/change-requests?status=` (the ones the caller decides).
//
// Fix pass 2: a one-time move stays in its course week and never lands on
// another حلقة; the decider previews a series move before approving
// (`/api/change-requests/{id}/preview`); `can_approve` is false on a finished
// مقرر or while the admin's series switch is off (rejecting still works); a
// request nobody can act on any more becomes `expired`.

import axios from "axios";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { attendanceKeys, changeRequestKeys, courseKeys, inboxKeys, sessionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";

export type ChangeRequestStatus = "pending" | "approved" | "rejected" | "withdrawn" | "expired";
export type ChangeRequestKind = "time" | "cancel";
export type ChangeRequestScope = "one" | "series";

export interface ChangeRequest {
  id: string;
  room_id: string;
  room_name: string;
  teacher_id: string;
  teacher_name: string;
  /** The course zone: proposed and original times are read in it. */
  timezone: string;
  course_id: string | null;
  /** AF-046: the مقرر's name (older servers omit it). */
  course_name?: string | null;
  session_id: string | null;
  sequence_no: number | null;
  session_title: string | null;
  session_at: string | null;
  session_status: string | null;
  scope: ChangeRequestScope;
  kind: ChangeRequestKind;
  proposed_date: string | null;
  /** 0 = Monday … 6 = Sunday. */
  proposed_weekday: number | null;
  proposed_start_minute: number | null;
  proposed_at: string | null;
  original_at: string | null;
  original_weekday: number | null;
  original_start_minute: number | null;
  reason: string;
  status: ChangeRequestStatus;
  decided_by_name: string | null;
  decided_at: string | null;
  decision_note: string | null;
  applied_count: number | null;
  created_at: string;
  supervisor_name: string | null;
  /** Who decides: her مشرفة, or the admins (no مشرفة, or she is one). */
  decider: "supervisor" | "admins";
  /** Approve or reject: pending, and the caller decides it. */
  can_decide: boolean;
  /** Approving is possible now (not on a finished مقرر, not a series request
   *  while the admin's switch is off); rejecting needs only `can_decide`. */
  can_approve: boolean;
  can_withdraw: boolean;
}

/** Why a series move keeps a حلقة where it is. */
export type KeptReason = "past" | "outside_period" | "in_break" | "same_time" | "placed_by_request" | "collides";

export interface PreviewItem {
  session_id: string;
  sequence_no: number | null;
  title: string | null;
  /** Where it is now. */
  at: string;
  /** Where it goes (moves only). */
  to: string | null;
  reason: KeptReason | null;
}

/** What approving a request would do now (`GET change-requests/{id}/preview`). */
export interface ChangeRequestPreview {
  request_id: string;
  scope: ChangeRequestScope;
  kind: ChangeRequestKind;
  timezone: string;
  moves: PreviewItem[];
  unchanged: PreviewItem[];
  cancels: PreviewItem[];
  /** The refusal an approval would get now, if any. */
  refusal: string | null;
}

export type DecideFilter = "pending" | "decided" | "all";

export interface AskOneInput {
  kind: ChangeRequestKind;
  proposed_date?: string;
  proposed_start_minute?: number;
  reason: string;
}

export interface AskSeriesInput {
  proposed_weekday: number;
  proposed_start_minute: number;
  reason: string;
}

/** Refusal codes of the change-request endpoints (each has a message). */
export const CHANGE_REQUEST_ERROR_CODES = [
  "session_started",
  "session_cancelled",
  "request_pending",
  "request_not_pending",
  "course_read_only",
  "series_not_confirmed",
  "proposed_in_past",
  "proposed_outside_period",
  "proposed_in_break",
  "proposed_same_time",
  "proposed_outside_week",
  "proposed_collides",
  "proposed_time_required",
  "reason_required",
  "reason_too_long",
  "note_required",
  "note_too_long",
  "invalid_kind",
  "invalid_slot",
  "series_cancel_not_allowed",
  "not_a_series",
  "own_request",
  "permission_disabled",
  "switch_off",
  "too_many_requests",
  "invalid_text",
  // AF-046 (phase R): a series-wide move into an hour another series of hers holds.
  "teacher_time_clash",
] as const;

const CODES = new Set<string>(CHANGE_REQUEST_ERROR_CODES);

/** `changeRequests.errors.<code>` for a known refusal, else null. */
export function changeRequestErrorKey(err: unknown): string | null {
  if (!axios.isAxiosError(err)) return null;
  const data = err.response?.data as { code?: unknown; error?: unknown } | undefined;
  const code = typeof data?.code === "string" ? data.code : typeof data?.error === "string" ? data.error : null;
  return code && CODES.has(code) ? `changeRequests.errors.${code}` : null;
}

type OnError = (message: string, err: unknown) => void;

/** Everything a decision or a new request changes on screen. */
const AFTER_CHANGE = [changeRequestKeys.all, courseKeys.all, sessionKeys.all, inboxKeys.all, attendanceKeys.all];

export function useMyChangeRequests(enabled = true) {
  return useQuery({
    queryKey: changeRequestKeys.mine(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<ChangeRequest[]>("me/change-requests", { signal });
      return Array.isArray(data) ? data : [];
    },
    enabled,
  });
}

export function useChangeRequestsToDecide(status: DecideFilter, enabled = true) {
  return useQuery({
    queryKey: changeRequestKeys.toDecide(status),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<ChangeRequest[]>("change-requests", { signal, params: { status } });
      return Array.isArray(data) ? data : [];
    },
    enabled,
  });
}

/** The decider's preview of a request (fix pass 2, finding 5). */
export function useChangeRequestPreview(id: string, enabled: boolean) {
  return useQuery({
    queryKey: changeRequestKeys.preview(id),
    queryFn: async ({ signal }) => (await api.get<ChangeRequestPreview>(`change-requests/${id}/preview`, { signal })).data,
    enabled,
  });
}

/** `changeRequests.errors.<code>` for a known refusal code, else null. */
export function changeRequestCodeKey(code: string | null | undefined): string | null {
  return code && CODES.has(code) ? `changeRequests.errors.${code}` : null;
}

export function useAskSessionChange(sessionId: string, onSuccess?: (r: ChangeRequest) => void, onError?: OnError) {
  return useApiMutation<ChangeRequest, AskOneInput>({
    mutationFn: async (body) => (await api.post<ChangeRequest>(`sessions/${sessionId}/change-requests`, body)).data,
    invalidates: [changeRequestKeys.all],
    onSuccess: (r) => onSuccess?.(r),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useAskSeriesChange(roomId: string, onSuccess?: (r: ChangeRequest) => void, onError?: OnError) {
  return useApiMutation<ChangeRequest, AskSeriesInput>({
    mutationFn: async (body) => (await api.post<ChangeRequest>(`series/${roomId}/change-requests`, body)).data,
    invalidates: [changeRequestKeys.all],
    onSuccess: (r) => onSuccess?.(r),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useWithdrawChangeRequest(onSuccess?: () => void, onError?: OnError) {
  return useApiMutation<ChangeRequest, string>({
    mutationFn: async (id) => (await api.post<ChangeRequest>(`change-requests/${id}/withdraw`, {})).data,
    invalidates: AFTER_CHANGE,
    onSuccess: () => onSuccess?.(),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useDecideChangeRequest(onSuccess?: (r: ChangeRequest) => void, onError?: OnError) {
  return useApiMutation<ChangeRequest, { id: string; approve: boolean; note?: string }>({
    mutationFn: async ({ id, approve, note }) =>
      (
        await api.post<ChangeRequest>(`change-requests/${id}/${approve ? "approve" : "reject"}`, {
          note: note?.trim() ? note.trim() : undefined,
        })
      ).data,
    invalidates: AFTER_CHANGE,
    onSuccess: (r) => onSuccess?.(r),
    onError: (m, e) => onError?.(m, e),
  });
}

/** A pending request of hers on this حلقة, if any. */
export function pendingFor(list: ChangeRequest[] | undefined, sessionId: string): ChangeRequest | null {
  return (list ?? []).find((r) => r.session_id === sessionId && r.status === "pending") ?? null;
}

/** The local date («YYYY-MM-DD») and minute of an instant in a zone. */
export function localDateAndMinute(iso: string, timeZone: string): { date: string; minute: number } {
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).formatToParts(new Date(iso));
  const get = (t: string) => parts.find((p) => p.type === t)?.value ?? "00";
  return {
    date: `${get("year")}-${get("month")}-${get("day")}`,
    minute: Number(get("hour")) * 60 + Number(get("minute")),
  };
}
