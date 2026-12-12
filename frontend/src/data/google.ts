// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-009: Google Calendar connection, venue and Meet join.

import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { loadPublicConfig } from "../lib/publicConfig";
import { googleKeys, roomKeys, sessionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import type { SessionPublic, SessionVenue } from "../types";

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
}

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

export function useSetRoomVenue(
  roomId: string,
  onSuccess?: (venue: SessionVenue) => void,
  onError?: (code: string | null, message: string) => void,
) {
  return useApiMutation({
    mutationFn: async (venue: SessionVenue) => {
      const { data } = await api.put<{ room_id: string; venue: SessionVenue }>(`rooms/${roomId}/venue`, { venue });
      return data;
    },
    invalidates: [roomKeys.detail(roomId), sessionKeys.all],
    onSuccess: (data) => onSuccess?.(data.venue),
    onError: (message, error) => onError?.(googleErrorCode(error), message),
  });
}

/** Record the click and get the Meet link. Errors carry the API code. */
export async function joinMeet(sessionId: string): Promise<string> {
  const { data } = await api.post<{ url: string }>(`sessions/${sessionId}/join-meet`);
  return data.url;
}

export function useInvalidateAfterMeetJoin() {
  const qc = useQueryClient();
  return (sessionId: string) => {
    void qc.invalidateQueries({ queryKey: sessionKeys.detail(sessionId) });
    void qc.invalidateQueries({ queryKey: sessionKeys.all });
  };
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

/** Same window as the backend: 15 min before start until 30 min after the end. */
export const MEET_JOIN_OPENS_BEFORE_MIN = 15;
export const MEET_JOIN_CLOSES_AFTER_END_MIN = 30;

export function isMeetSession(session: Pick<SessionPublic, "venue">): boolean {
  return session.venue === "google_meet";
}

/** Whether `join-meet` would accept a click now (mirrors `join_window_open` on the backend). */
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
