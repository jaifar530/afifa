// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «سجلّ التدقيق» (`/admin/audit`, admins only). Read only:
// who changed a role, invited staff, switched a setting, deleted an account,
// changed an e-mail or purged a halaqah, newest first, times in Muscat.

import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { ListPagination } from "../../components/ui/ListPagination";
import { FormSelect } from "../../components/ui/select";
import { AUDIT_ACTIONS, courseSurahChangedDetails, useAuditLog, type AuditAction, type AuditEntry } from "../../data/auditLog";
import { ROLE_SWITCH_KEYS } from "../../data/roleSettings";
import { intlLocaleForAppLanguage } from "../../lib/intlLocale";
import i18n from "i18next";

const AUDIT_TIME_ZONE = "Asia/Muscat";

function roleWord(t: TFunction, role: unknown): string {
  if (role === "teacher" || role === "student" || role === "admin" || role === "supervisor") return t(`auth.${role}`);
  // AF-031: the fifth role.
  if (role === "platform_staff") return t("auth.platformStaff");
  return typeof role === "string" ? role : "";
}

function settingWord(t: TFunction, key: unknown): string {
  if (typeof key !== "string") return "";
  if (key === "male_registration_open") return t("adminSettings.maleSwitch");
  if (key === "university_email_check") return t("adminSettings.universitySwitch");
  // AF-031 (build notes B4): support-contact changes are logged, since platform staff can make them too.
  if (key === "support_enabled") return t("adminSettings.supportSwitch");
  if (key === "support_whatsapp") return t("adminSettings.supportWhatsapp");
  if (key === "support_email") return t("adminSettings.supportEmail");
  if (key === "meet_delivery_enabled") return t("adminSettings.meetSwitch");
  // AF-035 / AF-036: the Google card and the reminders card.
  const af035 = AF035_SETTING_LABELS[key];
  if (af035) return t(af035);
  if ((ROLE_SWITCH_KEYS as readonly string[]).includes(key)) return t(`rolePermissions.switches.${key}.label`);
  // AF-046: the three settings of «إعدادات المقررات».
  const af046 = AF046_SETTING_LABELS[key];
  if (af046) return t(af046);
  return key;
}

const AF046_SETTING_LABELS: Record<string, string> = {
  // AF-049 W5: the setting reads «عدد المقررات في العام» (W2's label on the card).
  "courses.parallel": "courses.settings.perYear",
  "courses.teacher_course_limit": "courses.settings.limit",
  "courses.series_approval": "courses.settings.approval",
};

const AF035_SETTING_LABELS: Record<string, string> = {
  meet_auto_mode: "adminGoogleSettings.meetAutoMode",
  calendar_sync_mode: "adminGoogleSettings.calendarSyncMode",
  google_testers: "adminGoogleSettings.testers",
  google_verified: "adminGoogleSettings.verified",
  google_cap_guard_lifted: "adminGoogleSettings.guardLifted",
  meet_rest_access: "adminGoogleSettings.restAccess",
  meet_attendance_enabled: "adminGoogleSettings.attendanceEnabled",
  meet_attendance_auto_close_hours: "adminGoogleSettings.autoCloseHours",
  meet_self_confirm_absent: "adminGoogleSettings.selfConfirm",
  reminder_a_enabled: "adminReminders.stageA",
  reminder_a_minutes: "adminReminders.stageA",
  reminder_b_enabled: "adminReminders.stageB",
  reminder_b_minutes: "adminReminders.stageB",
};

/** AF-035: a setting's value in words (enums by name, numbers as they are, lists by size). */
function settingValueWord(t: TFunction, key: unknown, value: unknown): string {
  if (value === null || value === undefined || value === "") return "—";
  // AF-049 W5: «مقرر واحد» / «عدة مقررات» (on = several).
  if (key === "courses.parallel" && typeof value === "boolean")
    return t(value ? "auditLog.details.perYearSeveral" : "auditLog.details.perYearOne");
  if (typeof value === "number") return String(value);
  if (Array.isArray(value)) return String(value.length);
  if (typeof value === "string") {
    if (key === "meet_auto_mode" || key === "calendar_sync_mode") {
      return ["off", "testers", "on"].includes(value) ? t(`adminGoogleSettings.mode.${value}`) : value;
    }
    if (key === "meet_rest_access") {
      return ["TRUSTED", "RESTRICTED", "none"].includes(value) ? t(`adminGoogleSettings.rest.${value}`) : value;
    }
    return value;
  }
  return String(value);
}

/** One line in words for the details of an entry. */
export function auditDetails(t: TFunction, e: AuditEntry): string {
  const d = e.details ?? {};
  switch (e.action) {
    case "role_changed": {
      const line = t("auditLog.details.roleChanged", { from: roleWord(t, d.from), to: roleWord(t, d.to) });
      const dropped = typeof d.dropped_enrollments === "number" ? d.dropped_enrollments : 0;
      const parts = [line];
      if (dropped > 0) parts.push(t("auditLog.details.dropped", { n: dropped }));
      // AF-019 phase 4: a supervisor's teachers moved, or left without one.
      const teachers = typeof d.teachers === "number" ? d.teachers : 0;
      if (teachers > 0) {
        parts.push(
          t(d.unassigned ? "auditLog.details.teachersUnassigned" : "auditLog.details.teachersMoved", { n: teachers }),
        );
      }
      return parts.join(" · ");
    }
    case "setting_changed":
      // AF-031: the support number and address are text, not a switch.
      // AF-035 / AF-036: also modes, numbers (minutes, hours) and the testers list.
      // AF-049 W5: «عدد المقررات في العام» reads as a value, not on/off.
      if (typeof d.to !== "boolean" || d.key === "courses.parallel") {
        return t("auditLog.details.settingValue", {
          name: settingWord(t, d.key),
          from: settingValueWord(t, d.key, d.from),
          to: settingValueWord(t, d.key, d.to),
        });
      }
      return t(d.to ? "auditLog.details.settingOn" : "auditLog.details.settingOff", { name: settingWord(t, d.key) });
    case "user_email_changed":
      return t("auditLog.details.emailChanged", { from: String(d.from ?? ""), to: String(d.to ?? "") });
    case "staff_invited":
      return `${roleWord(t, d.role)} · ${t(d.email_sent ? "auditLog.details.emailSent" : "auditLog.details.emailNotSent")}`;
    case "user_deleted":
      return roleWord(t, d.role);
    case "room_purged":
      return typeof d.name === "string" ? d.name : "";
    case "university_email_verified":
      return typeof d.email === "string" && d.email
        ? t("auditLog.details.universityEmailManual", { email: d.email })
        : t("auditLog.details.universityEmailNone");
    // AF-024 phase D: the حلقة is the entry's target; this says what changed.
    case "attendance_changed":
      return t("auditLog.details.attendanceChanged", {
        from: attendanceWord(t, d.from),
        to: attendanceWord(t, d.to),
      });
    case "attendance_not_held_changed": {
      const from = typeof d.from === "string" ? d.from : "";
      const to = typeof d.to === "string" ? d.to : "";
      const line = !to
        ? t("auditLog.details.notHeldWithdrawn", { reason: from })
        : !from
          ? t("auditLog.details.notHeldSet", { reason: to })
          : t("auditLog.details.notHeldChanged", { from, to });
      return line;
    }
    // AF-024 phase E: the حلقة (or the series) is the target; what was asked,
    // how many حلقات moved and the decision note.
    case "change_request_approved":
    case "change_request_rejected": {
      const what =
        d.scope === "series"
          ? t("auditLog.details.requestSeries")
          : d.kind === "cancel"
            ? t("auditLog.details.requestCancel")
            : t("auditLog.details.requestTime");
      const parts = [what];
      if (d.scope === "series" && typeof d.applied_count === "number") {
        parts.push(t("auditLog.details.requestMoved", { n: d.applied_count }));
      }
      if (typeof d.note === "string" && d.note) parts.push(t("auditLog.details.note", { note: d.note }));
      return parts.join(" · ");
    }
    // AF-031 (B4): the institutions card logs created / updated / deleted;
    // a user's institution change (AF-024) logs `{from, to}` codes.
    case "institution_changed": {
      const code = typeof d.code === "string" ? d.code : e.target_label ?? "";
      if (d.op === "created" || d.op === "updated" || d.op === "deleted") {
        return t(`auditLog.details.institution_${d.op}`, { code });
      }
      if (typeof d.from === "string" || typeof d.to === "string") {
        return t("auditLog.details.emailChanged", { from: String(d.from ?? "") || "—", to: String(d.to ?? "") || "—" });
      }
      return "";
    }
    case "course_cloned":
      return t("auditLog.details.courseCloned", {
        drafts: typeof d.drafts === "number" ? d.drafts : 0,
        skipped: typeof d.skipped === "number" ? d.skipped : 0,
      });
    // AF-030: mode names only; the audit never holds a Meet link.
    case "venue_changed":
    case "session_venue_switched": {
      // AF-035 (B1): a room made by Afifa is written as `venue_changed` with
      // `link_source: "google"` (and `replaced` for «رابط جديد»). B2 adds a
      // `reason` when the server made it: `lost` (Google no longer finds the
      // old room) or `teacher_changed` (the series' new أميرة).
      if (d.link_source === "google" && d.from === undefined && d.to === undefined) {
        const head =
          d.reason === "lost"
            ? "auditLog.details.meetSpaceLost"
            : d.reason === "teacher_changed"
              ? "auditLog.details.meetSpaceTeacherChanged"
              : d.replaced === true
                ? "auditLog.actions.meet_space_replaced"
                : "auditLog.actions.meet_space_created";
        const parts = [t(head)];
        parts.push(t(d.scope === "session" ? "auditLog.details.meetSpaceForSession" : "auditLog.details.meetSpaceForSeries"));
        return parts.join(" · ");
      }
      const parts = [t("auditLog.details.venueChanged", { from: venueWord(t, d.from), to: venueWord(t, d.to) })];
      if (d.apply_to_series === true) parts.push(t("auditLog.details.venueWholeSeries"));
      if (d.link_changed === true) parts.push(t("auditLog.details.meetLinkChanged"));
      return parts.join(" · ");
    }
    case "join_code_regenerated":
      return t("auditLog.details.venueChanged", { from: String(d.from ?? ""), to: String(d.to ?? "") });
    // AF-039: `{reason: "next_started", new_session_id, connected, …}`.
    case "session_auto_completed": {
      const parts = [t("auditLog.details.autoCompletedNext")];
      if (typeof d.connected === "number") parts.push(t("auditLog.details.stillConnected", { n: d.connected }));
      return parts.join(" · ");
    }
    // AF-035 (B2): `{reason: "teacher_in_meet", teacher_id, matched_by: owner | identity}`.
    case "session_auto_started":
      return d.matched_by === "identity"
        ? t("auditLog.details.autoStartedIdentity")
        : d.matched_by === "owner"
          ? t("auditLog.details.autoStartedOwner")
          : t("auditLog.details.autoStartedInMeet");
    // AF-042: `{op: created | updated | deleted | imported, code?, created?, updated?}`.
    case "help_video_changed": {
      if (d.op === "imported") {
        return t("auditLog.details.helpVideosImported", {
          created: Array.isArray(d.created) ? d.created.length : 0,
          updated: Array.isArray(d.updated) ? d.updated.length : 0,
        });
      }
      const code = typeof d.code === "string" ? d.code : e.target_label ?? "";
      return d.op === "created" || d.op === "updated" || d.op === "deleted" ? t(`auditLog.details.helpVideo_${d.op}`, { code }) : code;
    }
    // AF-046: `{course_id, teacher_id, note}` (the series is the target).
    case "series_approved":
    case "series_returned":
      return typeof d.note === "string" && d.note ? t("auditLog.details.approvalNote", { note: d.note }) : "";
    // `{count}` (the setting is the target).
    case "series_approved_all":
      return t("auditLog.details.approvedAll", { n: typeof d.count === "number" ? d.count : 0 });
    // `{source_year_id, weeks, courses, drafts}` (the new year is the target).
    case "academic_year_copied":
      return t("auditLog.details.yearCopied", {
        courses: typeof d.courses === "number" ? d.courses : 0,
        drafts: typeof d.drafts === "number" ? d.drafts : 0,
        weeks: typeof d.weeks === "number" ? d.weeks : 0,
      });
    // AF-049: `{surah: {from, to}, name_ar: {from, to}, series_renamed}` (the مقرر is the target).
    case "course_surah_changed":
      return courseSurahChangedDetails(t, d, i18n.language || "ar");
    // `{from_id, from_name, courses}` (the year kept is the target).
    case "academic_year_merged":
      return t("auditLog.details.yearMerged", {
        from: typeof d.from_name === "string" ? d.from_name : "",
        courses: typeof d.courses === "number" ? d.courses : 0,
      });
    // AF-035: names from the build brief, in case the server writes them.
    case "meet_space_created":
    case "meet_space_replaced":
    case "meet_space_retired":
      return t(d.scope === "session" ? "auditLog.details.meetSpaceForSession" : "auditLog.details.meetSpaceForSeries");
    case "google_connected":
    case "google_disconnected":
      return d.purpose === "meet" || d.scope === "meet"
        ? t("auditLog.details.googleScopeMeet")
        : d.purpose === "calendar" || d.scope === "calendar"
          ? t("auditLog.details.googleScopeCalendar")
          : "";
    default:
      return "";
  }
}

/** Who did it: the command line, the server itself (W3: B2's automatic rows), or the person. */
export function auditActor(t: TFunction, e: AuditEntry): string {
  if (!e.actor_id && e.actor_email === "cli") return t("auditLog.cli");
  if (!e.actor_id && e.actor_email === "system") return t("auditLog.system");
  return e.actor_name || e.actor_email;
}

function venueWord(t: TFunction, venue: unknown): string {
  if (venue === "livekit") return t("delivery.afifa");
  if (venue === "google_meet") return t("delivery.meet");
  if (venue === "in_person") return t("delivery.inPerson");
  return t("auditLog.details.venueFollowSeries");
}

function attendanceWord(t: TFunction, status: unknown): string {
  return typeof status === "string" && ["present", "late", "excused", "absent"].includes(status)
    ? t(`attendance.status.${status}`)
    : t("attendance.status.none");
}

function actionWord(t: TFunction, action: string): string {
  // AF-035: labels also exist for actions the filter does not offer (names from the brief).
  if ((AUDIT_ACTIONS as readonly string[]).includes(action) || i18n.exists(`auditLog.actions.${action}`)) {
    return t(`auditLog.actions.${action}`);
  }
  return action;
}

export function AuditLogPage() {
  const { t, i18n } = useTranslation();
  const [action, setAction] = useState<AuditAction | "">("");
  const [page, setPage] = useState(1);
  const query = useAuditLog(action, page);
  const data = query.data;
  const perPage = data?.per_page ?? 50;

  const timeFormat = useMemo(
    () =>
      new Intl.DateTimeFormat(intlLocaleForAppLanguage(i18n.language), {
        dateStyle: "medium",
        timeStyle: "short",
        timeZone: AUDIT_TIME_ZONE,
      }),
    [i18n.language],
  );

  const options = [
    { value: "all", label: t("auditLog.allActions") },
    ...AUDIT_ACTIONS.map((a) => ({ value: a, label: t(`auditLog.actions.${a}`) })),
  ];

  return (
    <PageShell
      helpScreen="admin-audit"
      breadcrumb={[{ label: t("auditLog.title") }]}
      title={t("auditLog.title")}
      description={t("auditLog.subtitle")}
    >
      <PageCard>
        <div className="max-w-xs">
          <label htmlFor="audit-action-filter" className="mb-1.5 block text-sm font-medium text-[var(--color-text)]">
            {t("auditLog.filterLabel")}
          </label>
          <FormSelect
            id="audit-action-filter"
            aria-label={t("auditLog.filterLabel")}
            triggerClassName="w-full rounded-xl border border-gray-200 bg-[var(--color-surface)] py-2.5 text-start"
            value={action || "all"}
            onValueChange={(v) => {
              setAction(v === "all" ? "" : (v as AuditAction));
              setPage(1);
            }}
            options={options}
          />
        </div>
      </PageCard>
      <PageCard>
        {query.isError ? (
          <div>
            <p className="text-sm text-red-600" role="alert">
              {t("auditLog.loadError")}
            </p>
            <Button type="button" variant="outline" className="mt-3" onClick={() => void query.refetch()}>
              {t("admin.dashboard.retry")}
            </Button>
          </div>
        ) : query.isPending ? (
          <div className="flex justify-center py-10">
            <div className="h-8 w-8 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
          </div>
        ) : (data?.items.length ?? 0) === 0 ? (
          <p className="py-6 text-center text-sm text-[var(--color-text-muted)]">{t("auditLog.empty")}</p>
        ) : (
          <ul className="divide-y divide-gray-100" data-testid="audit-log-list">
            {data?.items.map((e) => {
              const who = auditActor(t, e);
              const details = auditDetails(t, e);
              return (
                <li key={e.id} className="grid gap-1 py-3 sm:grid-cols-[11rem_1fr] sm:gap-4" data-testid="audit-log-entry">
                  <time dateTime={e.at} className="text-xs text-[var(--color-text-muted)] sm:text-sm">
                    {timeFormat.format(new Date(e.at))}
                  </time>
                  <div className="min-w-0 space-y-0.5">
                    <p className="text-sm text-[var(--color-text)]">
                      <span className="font-semibold">{actionWord(t, e.action)}</span>
                      {e.target_label ? (
                        <>
                          {" · "}
                          <bdi className="break-all">{e.target_label}</bdi>
                        </>
                      ) : null}
                    </p>
                    {details ? <p className="break-words text-sm text-[var(--color-text-muted)]">{details}</p> : null}
                    <p className="text-xs text-[var(--color-text-muted)]">
                      {t("auditLog.by")} <bdi className="break-all">{who}</bdi>
                      {e.ip ? (
                        <>
                          {" · "}
                          <bdi dir="ltr">{e.ip}</bdi>
                        </>
                      ) : null}
                    </p>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
        {data && data.total > perPage ? (
          <ListPagination
            className="mt-4"
            total={data.total}
            limit={perPage}
            offset={(page - 1) * perPage}
            onOffsetChange={(offset) => setPage(Math.floor(offset / perPage) + 1)}
            disabled={query.isFetching}
          />
        ) : null}
      </PageCard>
    </PageShell>
  );
}
