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
import { AUDIT_ACTIONS, useAuditLog, type AuditAction, type AuditEntry } from "../../data/auditLog";
import { ROLE_SWITCH_KEYS } from "../../data/roleSettings";
import { intlLocaleForAppLanguage } from "../../lib/intlLocale";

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
  if ((ROLE_SWITCH_KEYS as readonly string[]).includes(key)) return t(`rolePermissions.switches.${key}.label`);
  return key;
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
      if (typeof d.to === "string") {
        return t("auditLog.details.settingValue", {
          name: settingWord(t, d.key),
          from: String(d.from ?? "") || "—",
          to: d.to || "—",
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
      const parts = [t("auditLog.details.venueChanged", { from: venueWord(t, d.from), to: venueWord(t, d.to) })];
      if (d.apply_to_series === true) parts.push(t("auditLog.details.venueWholeSeries"));
      if (d.link_changed === true) parts.push(t("auditLog.details.meetLinkChanged"));
      return parts.join(" · ");
    }
    case "join_code_regenerated":
      return t("auditLog.details.venueChanged", { from: String(d.from ?? ""), to: String(d.to ?? "") });
    default:
      return "";
  }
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
  return (AUDIT_ACTIONS as readonly string[]).includes(action) ? t(`auditLog.actions.${action}`) : action;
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
              const who = e.actor_email === "cli" && !e.actor_id ? t("auditLog.cli") : e.actor_name || e.actor_email;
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
