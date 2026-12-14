// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-009: Google Calendar connection and the admin card. AF-030: the venue and
// the join moved to `data/venue.ts` and `data/join.ts` (the `/j/<code>` link).

import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { loadPublicConfig } from "../lib/publicConfig";
import { CalendarCodeError, requestCalendarCode, requestMeetCode } from "../lib/googleAuth";
import { apiErrorCode } from "./join";
import { googleKeys, roomKeys, sessionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import type { SessionPublic } from "../types";

export interface CalendarStatus {
  enabled: boolean;
  meet_enabled: boolean;
  connected: boolean;
  /** `active` | `error` */
  status: string | null;
  google_email: string | null;
  connected_at: string | null;
  last_sync_at: string | null;
  last_error: string | null;
  paused_until: string | null;
  pending_jobs: number;
  failed_jobs: number;
}

export interface AdminGoogleFailedJob {
  id: string;
  kind: string;
  organizer_id: string;
  organizer_name: string | null;
  attempts: number;
  last_error: string | null;
  created_at: string;
  finished_at: string | null;
}

export interface AdminGoogle {
  sign_in_enabled: boolean;
  calendar_enabled: boolean;
  meet_enabled: boolean;
  missing_settings: string[];
  queue_length: number;
  failed_jobs: number;
  recent_failed: AdminGoogleFailedJob[];
  connected_teachers: number;
  credentials_in_error: number;
  paused_teachers: number;
  lifetime_grants: number;
  last_quota_exceeded_at: string | null;
  /** AF-035: the lifetime grant counter (older servers omit it). */
  grants?: AdminGoogleGrants;
  /** AF-035: the test accounts of `meet_auto_mode` / `calendar_sync_mode`. */
  testers?: GoogleTester[];
  /** AF-035: calendar events Google added a Meet to (the worker removes it). */
  calendar_meet_cleared?: number;
  /** AF-035: rooms made by Afifa, by state. */
  meet_spaces?: { active: number; lost: number; unmanaged: number };
  /** AF-035: the Meet API can be used (client, secret and key present). */
  meet_api_ready?: boolean;
  /** AF-035: users holding a working connection with the Meet permission. */
  meet_connected?: number;
}

/** AF-035 (plan 5.7): users who ever granted a Google permission; never goes down. */
export interface AdminGoogleGrants {
  count: number;
  cap: number;
  warn_at: number;
  guard_at: number;
  guard_lifted: boolean;
}

/** Plan 5.7: amber from `warn_at`, red from `guard_at`, only while Google has not verified the app. */
export function grantsTone(grants: AdminGoogleGrants, verified: boolean): "normal" | "amber" | "red" {
  if (verified) return "normal";
  if (grants.count >= grants.guard_at) return "red";
  if (grants.count >= grants.warn_at) return "amber";
  return "normal";
}

export interface GoogleTester {
  id: string;
  name: string;
  email: string;
  role: string;
}

/** AF-035 (contract 1.4): `GET /api/google/status`, for the signed-in user. */
export interface GoogleStatus {
  connected: boolean;
  google_email: string | null;
  /** The stored grant covers Calendar. */
  calendar: boolean;
  /** The stored grant covers Meet (`meetings.space.created`). */
  meet: boolean;
  /** She may connect Meet now: permission, config and `meet_auto_mode`. */
  meet_offered: boolean;
  calendar_offered: boolean;
  google_verified: boolean;
  /** Offered, not verified, and the guard is reached: she cannot connect now. */
  meet_paused: boolean;
}

export type GooglePurpose = "meet" | "calendar";

/** API error code from an AF-009 endpoint (`{"error": "...", "code": "..."}`). */
export function googleErrorCode(err: unknown): string | null {
  const data = (err as { response?: { data?: { error?: string; code?: string } } })?.response?.data;
  return data?.error ?? data?.code ?? null;
}

export function useCalendarStatus(enabled = true) {
  return useQuery({
    queryKey: googleKeys.calendarStatus(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<CalendarStatus>("google/calendar/status", { signal });
      return data;
    },
    enabled,
    staleTime: 30_000,
  });
}

/** POST the one-time code from Google's popup. */
export async function connectCalendar(code: string): Promise<CalendarStatus> {
  const { data } = await api.post<CalendarStatus>(
    "google/calendar/connect",
    { code },
    { headers: { "X-Requested-With": "XmlHttpRequest" } },
  );
  return data;
}

export function useDisconnectCalendar(onSuccess?: () => void, onError?: (message: string) => void) {
  return useApiMutation({
    mutationFn: async () => {
      await api.delete("google/calendar");
    },
    invalidates: [googleKeys.calendarStatus()],
    onSuccess: () => onSuccess?.(),
    onError: (message) => onError?.(message),
  });
}

/** AF-035: the signed-in user's Google connection. 404 (older server) → null. */
export function useGoogleStatus(enabled = true) {
  return useQuery({
    queryKey: googleKeys.status(),
    queryFn: async ({ signal }) => {
      try {
        const { data } = await api.get<GoogleStatus>("google/status", { signal });
        return data;
      } catch (err) {
        if ((err as { response?: { status?: number } })?.response?.status === 404) return null;
        throw err;
      }
    },
    enabled,
    staleTime: 30_000,
    retry: false,
  });
}

/** AF-035: POST the code from Google's popup with what it was asked for. */
export async function connectGoogle(code: string, purpose: GooglePurpose): Promise<GoogleStatus> {
  const { data } = await api.post<GoogleStatus>(
    "google/connect",
    { code, purpose },
    { headers: { "X-Requested-With": "XmlHttpRequest" } },
  );
  return data;
}

export type GrantResult =
  | { kind: "granted"; status: GoogleStatus }
  /** Popup closed, cancelled, or the permission unticked (`scope_missing`): nothing stored. */
  | { kind: "denied"; status?: GoogleStatus }
  | { kind: "error"; error: unknown };

/**
 * AF-035 (plan 5.6): Google's popup for one permission (to be called inside
 * her press), then `POST /api/google/connect` with what it was asked for.
 */
export async function grantGooglePermission(purpose: GooglePurpose, loginHint?: string): Promise<GrantResult> {
  let code: string;
  try {
    code = purpose === "meet" ? await requestMeetCode(loginHint) : await requestCalendarCode(loginHint);
  } catch (err) {
    if (err instanceof CalendarCodeError && (err.reason === "closed" || err.reason === "denied")) return { kind: "denied" };
    return { kind: "error", error: err };
  }
  try {
    const status = await connectGoogle(code, purpose);
    const granted = purpose === "meet" ? status.meet : status.calendar;
    return granted ? { kind: "granted", status } : { kind: "denied", status };
  } catch (err) {
    if (apiErrorCode(err) === "scope_missing") return { kind: "denied" };
    return { kind: "error", error: err };
  }
}

/** AF-035: revoke at Google and forget the credential (Calendar and Meet together). */
export function useDisconnectGoogle(onSuccess?: () => void, onError?: (message: string) => void) {
  return useApiMutation({
    mutationFn: async () => {
      await api.delete("google");
    },
    invalidates: [googleKeys.all, roomKeys.all, sessionKeys.all],
    onSuccess: () => onSuccess?.(),
    onError: (message) => onError?.(message),
  });
}

/** AF-035: replace the test accounts list (super admin). */
export function useSetGoogleTesters(onSuccess?: () => void, onError?: (message: string, err: unknown) => void) {
  return useApiMutation<unknown, string[]>({
    mutationFn: async (userIds) => (await api.put("admin/google/testers", { user_ids: userIds })).data,
    invalidates: [googleKeys.admin()],
    onSuccess: () => onSuccess?.(),
    onError: (message, err) => onError?.(message, err),
  });
}

/** W3: the key for the testers PUT's refusals (`google/handlers.rs`): over 200 accounts, or an unknown id. */
export function testersErrorKey(err: unknown): string | null {
  const code = googleErrorCode(err);
  if (code === "too_many_testers" || code === "unknown_user") return `adminGoogleSettings.testersErrors.${code}`;
  return null;
}

export function useAdminGoogle(enabled = true) {
  return useQuery({
    queryKey: googleKeys.admin(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<AdminGoogle>("admin/google", { signal });
      return data;
    },
    enabled,
    staleTime: 30_000,
  });
}

export function useRetryGoogleJob(onError?: (message: string) => void) {
  return useApiMutation({
    mutationFn: async (jobId: string) => {
      await api.post(`admin/google/jobs/${jobId}/retry`);
    },
    invalidates: [googleKeys.admin()],
    onError: (message) => onError?.(message),
  });
}

/** `/api/config` flags (cached once per page load). */
export function usePublicGoogleFeatures() {
  return useQuery({
    queryKey: googleKeys.publicConfig(),
    queryFn: loadPublicConfig,
    staleTime: Infinity,
  });
}

/** AF-030: the admin's Meet switch (`/api/config`); on while unknown. */
export function useMeetDeliveryEnabled(): boolean {
  return usePublicGoogleFeatures().data?.meet_delivery_enabled !== false;
}

/** Same window as the backend: 15 min before start until 30 min after the end. */
export const MEET_JOIN_OPENS_BEFORE_MIN = 15;
export const MEET_JOIN_CLOSES_AFTER_END_MIN = 30;

export function isMeetSession(session: Pick<SessionPublic, "venue">): boolean {
  return session.venue === "google_meet";
}

/** Whether the join window is open now (mirrors `join_window_open` on the backend). */
export function meetJoinWindowOpen(
  session: Pick<SessionPublic, "status" | "scheduled_at" | "duration_minutes">,
  now: number = Date.now(),
): boolean {
  if (session.status === "cancelled" || session.status === "completed") return false;
  if (session.status === "in_progress") return true;
  const start = new Date(session.scheduled_at).getTime();
  if (Number.isNaN(start)) return false;
  const opens = start - MEET_JOIN_OPENS_BEFORE_MIN * 60_000;
  const closes = start + (Math.max(0, session.duration_minutes) + MEET_JOIN_CLOSES_AFTER_END_MIN) * 60_000;
  return now >= opens && now <= closes;
}

/** Current time, refreshed every `intervalMs` so join windows open on time. */
export function useNowTick(intervalMs = 30_000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), intervalMs);
    return () => window.clearInterval(id);
  }, [intervalMs]);
  return now;
}
