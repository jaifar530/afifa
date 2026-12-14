// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: the in-app notifications list (study section 7, decision 5).
// `/api/me/notifications` (+ `/unread`, `/{id}/read`, `/read-all`).

import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { inboxKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";

export type InboxKind =
  | "title_reminder"
  | "attendance_due"
  | "attendance_notice"
  // AF-024 phase E: a new request for its deciders; the decision for her.
  | "change_request"
  | "change_request_decided"
  // Fix pass 1 (finding 2): a seat change, and the latest place of a series.
  | "series_seat"
  | "place_changed"
  // AF-036: the two reminders before a حلقة (link `/j/<code>`), and for the
  // super admins tomorrow's forecast and the month's e-mail at 80%.
  | "session_reminder_a"
  | "session_reminder_b"
  | "reminder_forecast"
  | "email_month_80"
  // AF-035: Google grants crossed 50 or 80 (super admins).
  | "google_grants";

export interface InboxSession {
  session_id: string;
  room_id: string;
  room_name: string;
  title?: string | null;
  sequence_no: number | null;
  scheduled_at: string;
  timezone: string;
  teacher_id?: string;
  teacher_name?: string;
  days_left?: number;
}

export interface InboxEntry {
  id: string;
  kind: InboxKind | string;
  payload: Record<string, unknown>;
  created_at: string;
  read_at: string | null;
}

export interface InboxResponse {
  items: InboxEntry[];
  unread: number;
}

/** How often the bell asks for the count. */
export const UNREAD_POLL_MS = 60_000;

export function useInbox(enabled = true) {
  return useQuery({
    queryKey: inboxKeys.list(),
    queryFn: async ({ signal }) => (await api.get<InboxResponse>("me/notifications", { signal })).data,
    enabled,
  });
}

export function useInboxUnread(enabled = true) {
  return useQuery({
    queryKey: inboxKeys.unread(),
    queryFn: async ({ signal }) => (await api.get<{ unread: number }>("me/notifications/unread", { signal })).data.unread,
    enabled,
    refetchInterval: UNREAD_POLL_MS,
    staleTime: 30_000,
  });
}

export function useMarkRead() {
  return useApiMutation<{ unread: number }, string>({
    mutationFn: async (id) => (await api.post<{ unread: number }>(`me/notifications/${id}/read`, {})).data,
    invalidates: [inboxKeys.all],
  });
}

export function useMarkAllRead() {
  return useApiMutation<{ unread: number }, void>({
    mutationFn: async () => (await api.post<{ unread: number }>("me/notifications/read-all", {})).data,
    invalidates: [inboxKeys.all],
  });
}

/** The sessions of an entry (one for attendance entries, several for titles). */
export function entrySessions(entry: InboxEntry): InboxSession[] {
  const p = entry.payload;
  if (Array.isArray(p.sessions)) return p.sessions as InboxSession[];
  if (typeof p.session_id === "string") return [p as unknown as InboxSession];
  return [];
}

/** Where an entry leads. */
export function entryLink(entry: InboxEntry): string {
  const sessions = entrySessions(entry);
  switch (entry.kind) {
    case "title_reminder": {
      const rooms = new Set(sessions.map((s) => s.room_id));
      return rooms.size === 1 ? `/series/${sessions[0].room_id}/titles` : "/my-series";
    }
    case "attendance_due":
      return sessions[0] ? `/sessions/${sessions[0].session_id}/attendance` : "/";
    case "attendance_notice":
      return sessions[0] ? `/sessions/${sessions[0].session_id}/attendance` : "/attendance/open";
    case "change_request":
      return "/change-requests";
    case "change_request_decided":
      return "/my-change-requests";
    case "series_seat":
    case "place_changed":
      return typeof entry.payload.room_id === "string" ? `/rooms/${entry.payload.room_id}` : "/";
    // AF-036: the join link (never a Meet address); else the حلقة.
    case "session_reminder_a":
    case "session_reminder_b": {
      const link = entry.payload.link;
      if (typeof link === "string" && link.startsWith("/j/")) return link;
      return sessions[0] ? `/sessions/${sessions[0].session_id}` : "/";
    }
    case "reminder_forecast":
    case "email_month_80":
    case "google_grants":
      return "/admin/settings";
    default:
      return "/";
  }
}
