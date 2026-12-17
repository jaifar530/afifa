// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: the in-app notifications list (study section 7, decision 5).
// `/api/me/notifications` (+ `/unread`, `/{id}/read`, `/read-all`).

import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { inboxKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import { setupNextHref } from "../lib/yearCourse";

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
  | "google_grants"
  // AF-035 (B2, `google/meet_life.rs`), to the series' أميرة: Google lost her
  // room and Afifa made another (`reason: not_found | no_permission`), or she
  // is the series' new أميرة (`teacher_changed`, `made`: a room was made for
  // her or not). Never a Meet address.
  | "meet_space_replaced"
  // AF-035 (B3, `attendance/meet.rs`), to the أميرة: the sheet confirmed
  // itself `{present, absent}`; students still need her decision `{left}`;
  // unknown participants were recorded «غير مسجّلة» at the automatic close.
  | "meet_attendance_auto_confirmed"
  | "meet_attendance_left"
  | "meet_attendance_unregistered"
  // AF-047, to the student: a certificate was handed over to her
  // (`{certificate_id, kind, template_name}`); opens «شهاداتي».
  | "certificate_released"
  // AF-046 (approval of an أميرة's series): to her مشرفة, series of her
  // أميرات wait in a مقرر `{course_id, course_name, count, teacher_name,
  // room_name}` (one line per مقرر, the latest); to the أميرة, the decision
  // `{room_id, room_name, course_id, course_name, decision, note}`.
  | "series_pending_approval"
  | "series_approval_decided"
  // AF-049 WZ4 (B3, `notifications/course_jobs.rs`), to admins and مشرفات
  // المنصة, once per مقرر from 30 days before its last teaching day:
  // `{course_id, course_name, surah, academic_year, teaching_ends_on, link}`;
  // opens the wizard with that مقرر as last year's.
  | "course_next_year";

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

/** The حلقة's attendance sheet of an AF-035 attendance notice (`{session_id, room_id, …}`). */
function sheetOf(entry: InboxEntry): string {
  const id = entry.payload.session_id;
  return typeof id === "string" ? `/sessions/${id}/attendance` : "/";
}

/**
 * W3: `meet_space_replaced`. A room made for a new أميرة, or a lost room
 * replaced, leads to the series («طريقة الحلقة» shows the new room; a room made
 * for one حلقة, to that حلقة); a new أميرة with no room made leads to her
 * profile, where she connects Google.
 */
function replacedLink(entry: InboxEntry): string {
  const p = entry.payload;
  if (p.reason === "teacher_changed" && p.made !== true) return "/profile";
  if (p.scope === "session" && typeof p.session_id === "string") return `/sessions/${p.session_id}`;
  return typeof p.room_id === "string" ? `/rooms/${p.room_id}` : "/";
}

/** W3: buttons under an entry, besides opening it (never nested in the entry's own button). */
export interface EntryAction {
  key: string;
  /** i18n key of the label. */
  label: string;
  to: string;
}

/**
 * The extra buttons of an entry. «مراجعة» opens the sheet a notice is about.
 * «أنشئي رابطًا جديدًا» (after an unregistered participant) leads to the series'
 * «طريقة الحلقة», where «رابط جديد» asks before replacing the room; it is
 * offered only to whoever may change the series (`mayEditSeries`).
 */
export function entryActions(entry: InboxEntry, mayEditSeries: boolean): EntryAction[] {
  const p = entry.payload;
  switch (entry.kind) {
    case "meet_attendance_auto_confirmed":
    case "meet_attendance_left":
      return [{ key: "review", label: "inbox.kinds.review", to: sheetOf(entry) }];
    case "meet_attendance_unregistered": {
      const out: EntryAction[] = [{ key: "review", label: "inbox.kinds.review", to: sheetOf(entry) }];
      if (mayEditSeries && typeof p.room_id === "string") {
        out.push({ key: "new-link", label: "inbox.kinds.newLinkAction", to: `/rooms/${p.room_id}` });
      }
      return out;
    }
    case "meet_space_replaced":
      if (p.reason === "teacher_changed" && p.made !== true && typeof p.room_id === "string") {
        return [{ key: "series", label: "inbox.kinds.openSeries", to: `/rooms/${p.room_id}` }];
      }
      return [];
    default:
      return [];
  }
}

const SETUP = "/admin/courses/setup";

/**
 * AF-049 WZ4: the server's `link` when it is the wizard's address, else the
 * wizard from `course_id`, else the wizard as it opens with nothing chosen.
 */
function courseNextYearLink(p: Record<string, unknown>): string {
  const link = p.link;
  if (typeof link === "string" && (link === SETUP || link.startsWith(`${SETUP}?`))) return link;
  return typeof p.course_id === "string" && p.course_id ? setupNextHref(p.course_id) : SETUP;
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
    case "meet_space_replaced":
      return replacedLink(entry);
    case "meet_attendance_auto_confirmed":
    case "meet_attendance_left":
    case "meet_attendance_unregistered":
      return sheetOf(entry);
    case "certificate_released":
      return "/certificates";
    // AF-046: «حلقات الأميرات» for her مشرفة; her own «أضيفي حلقاتكِ» at that مقرر.
    case "series_pending_approval":
      return "/supervision/series";
    case "series_approval_decided":
      return typeof entry.payload.course_id === "string"
        ? `/my-series?course=${encodeURIComponent(entry.payload.course_id)}`
        : "/my-series";
    // AF-049 WZ4: the wizard «إعداد مقرر العام» from this مقرر (`?from=<id>`).
    case "course_next_year":
      return courseNextYearLink(entry.payload);
    default:
      return "/";
  }
}
