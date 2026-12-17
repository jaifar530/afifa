// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: the audit log (`GET /api/admin/audit-log`), read only.

import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { adminKeys } from "../lib/queryKeys";
import { surahNumberOf, surahPlainName } from "./courses";

export const AUDIT_ACTIONS = [
  "role_changed",
  "staff_invited",
  "setting_changed",
  "user_deleted",
  "user_email_changed",
  "room_purged",
  "admin_created",
  // AF-019 phase 4: one row per teacher whose supervisor changes.
  "supervisor_assigned",
  "supervisor_changed",
  "supervisor_unassigned",
  // AF-019 phase 5: a student moved to another halaqah.
  "enrollment_moved",
  // AF-024: the admin confirmed a student's university e-mail by hand.
  "university_email_verified",
  // AF-024 phase D: attendance changed after it was confirmed, and a
  // «لم تُعقد» reason set, changed or taken back.
  "attendance_changed",
  "attendance_not_held_changed",
  // AF-024 phase E: change requests decided; a مقرر copied, archived or
  // taken out of the archive.
  "change_request_approved",
  "change_request_rejected",
  "course_cloned",
  "course_archived",
  "course_unarchived",
  // AF-024 fix pass 1: a student removed from a course series (finding 6),
  // and the admin changed a student's institution (finding 4).
  "enrollment_removed",
  "institution_changed",
  // AF-030: a series or حلقة changed its delivery mode or Meet link, the
  // join code was regenerated, and a running حلقة was switched.
  "venue_changed",
  "join_code_regenerated",
  "session_venue_switched",
  // AF-039: a start ended her earlier حلقة that was past its time.
  "session_auto_completed",
  // AF-035 (B2): the server started a حلقة because its أميرة was already in
  // its Google Meet room (`audit::Action::SessionAutoStarted`, parsed by the
  // list's filter like every action of `Action::ALL`).
  "session_auto_started",
  // AF-042: a help video created, changed or deleted, or the catalogue imported.
  "help_video_changed",
  // AF-046: an أميرة's series approved or returned by her مشرفة (or the
  // admin, مشرفة المنصة); every waiting series approved when approval was
  // turned off; an academic year copied into another, or merged into another.
  "series_approved",
  "series_returned",
  "series_approved_all",
  "academic_year_copied",
  "academic_year_merged",
  // AF-049 (B1): the سورة of a مقرر changed on its page (`courses.rs` update).
  "course_surah_changed",
] as const;

export type AuditAction = (typeof AUDIT_ACTIONS)[number];

export interface AuditEntry {
  id: number;
  at: string;
  actor_id: string | null;
  actor_email: string;
  actor_role: string;
  actor_name: string | null;
  action: string;
  target_type: string | null;
  target_id: string | null;
  target_label: string | null;
  details: Record<string, unknown>;
  ip: string | null;
}

export interface AuditLogPage {
  items: AuditEntry[];
  total: number;
  page: number;
  per_page: number;
}

export function useAuditLog(action: AuditAction | "", page: number) {
  return useQuery({
    queryKey: adminKeys.auditLog({ action, page }),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<AuditLogPage>("admin/audit-log", {
        signal,
        params: { page, ...(action ? { action } : {}) },
      });
      return data;
    },
    placeholderData: keepPreviousData,
  });
}

/**
 * AF-049: the details line of `course_surah_changed`
 * (`{surah: {from, to}, name_ar: {from, to}, series_renamed}`): «من سورة مريم
 * إلى سورة الملك», or the سورة set or removed, and the series renamed with it.
 */
export function courseSurahChangedDetails(
  t: (key: string, opts?: Record<string, unknown>) => string,
  d: Record<string, unknown>,
  locale = "ar",
): string {
  const surah = d.surah && typeof d.surah === "object" ? (d.surah as { from?: unknown; to?: unknown }) : {};
  const name = (v: unknown) => {
    const n = surahNumberOf(v);
    return n === null ? null : surahPlainName(n, locale);
  };
  const from = name(surah.from);
  const to = name(surah.to);
  const parts: string[] = [];
  if (from && to) parts.push(t("auditLog.details.courseSurahChanged", { from, to }));
  else if (to) parts.push(t("auditLog.details.courseSurahSet", { to }));
  else if (from) parts.push(t("auditLog.details.courseSurahCleared", { from }));
  if (typeof d.series_renamed === "number" && d.series_renamed > 0)
    parts.push(t("auditLog.details.seriesRenamed", { n: d.series_renamed }));
  return parts.join(" · ");
}
