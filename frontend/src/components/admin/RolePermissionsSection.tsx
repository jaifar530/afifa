// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «صلاحيات الأدوار». The admin's switches for the teacher role
// (`GET/PUT /api/admin/role-settings`). Each toggle first says what changes
// and asks for confirmation. Phase 5: `supervisor_manage` («إدارة المشرفات
// لحلقات أميراتهن») in its own group «المشرفات», with a one-line description;
// off, supervisors keep viewing and listening.
// AF-047: group «الشهادات», who issues certificates (two switches).
// AF-031: `readOnly` (no `app_settings`): the switches show their state,
// disabled, under the line «يغيّرها مدير النظام».

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { cn } from "@/lib/utils";
import {
  useRoleSettings,
  useUpdateRoleSetting,
  type RoleSwitchKey,
  type RoleSwitchState,
} from "../../data/roleSettings";

/** The teacher's six switches, group «الأميرات». */
export const TEACHER_ROLE_SWITCHES: readonly RoleSwitchKey[] = [
  "teacher_create_rooms",
  "teacher_public_rooms",
  "teacher_invite_students",
  "teacher_manage_enrollments",
  "teacher_manage_sessions",
  "teacher_archive_rooms",
];

/** Phase 5 and AF-024 phase D: the supervisor's switches, group «المشرفات». */
export const SUPERVISOR_ROLE_SWITCHES: readonly RoleSwitchKey[] = ["supervisor_manage", "supervisor_edit_attendance"];

/** AF-024: the series switches of the أميرة, group «سلاسل الحلقات في المقرر». */
export const COURSE_ROLE_SWITCHES: readonly RoleSwitchKey[] = ["teacher_change_place", "teacher_change_series_time"];

/** AF-047: who issues certificates, group «الشهادات» (مشرفات الأميرات on, الأميرات off). */
export const CERTIFICATE_ROLE_SWITCHES: readonly RoleSwitchKey[] = [
  "supervisor_issue_certificates",
  "teacher_issue_certificates",
];

/** Switches shown on the screen, in their groups' order. */
export const VISIBLE_ROLE_SWITCHES: readonly RoleSwitchKey[] = [
  ...TEACHER_ROLE_SWITCHES,
  ...SUPERVISOR_ROLE_SWITCHES,
  ...COURSE_ROLE_SWITCHES,
  ...CERTIFICATE_ROLE_SWITCHES,
];

/** The line under a switch: its description when it has one, else what turning it off does. */
function descriptionKey(key: RoleSwitchKey): string {
  return SUPERVISOR_ROLE_SWITCHES.includes(key) ||
    COURSE_ROLE_SWITCHES.includes(key) ||
    CERTIFICATE_ROLE_SWITCHES.includes(key)
    ? `rolePermissions.switches.${key}.description`
    : `rolePermissions.switches.${key}.off`;
}

/** The group's switches in a fixed order (only those the server sent). */
function inOrder(keys: readonly RoleSwitchKey[], all: RoleSwitchState[]): RoleSwitchState[] {
  return keys.map((k) => all.find((s) => s.key === k)).filter((s): s is RoleSwitchState => Boolean(s));
}

export function RolePermissionsSection({ readOnly = false }: { readOnly?: boolean } = {}) {
  const { t } = useTranslation();
  const query = useRoleSettings();
  const [pending, setPending] = useState<{ key: RoleSwitchKey; enabled: boolean } | null>(null);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const update = useUpdateRoleSetting(
    () => {
      setPending(null);
      setMessage({ kind: "ok", text: t("rolePermissions.saved") });
    },
    (text) => setMessage({ kind: "error", text: text || t("adminSettings.saveError") }),
  );

  const all: RoleSwitchState[] = query.data?.switches ?? [];
  const groups = [
    { key: "teachers", switches: all.filter((s) => TEACHER_ROLE_SWITCHES.includes(s.key)) },
    { key: "supervisors", switches: all.filter((s) => SUPERVISOR_ROLE_SWITCHES.includes(s.key)) },
    { key: "courses", switches: inOrder(COURSE_ROLE_SWITCHES, all) },
    { key: "certificates", switches: inOrder(CERTIFICATE_ROLE_SWITCHES, all) },
  ].filter((g) => g.switches.length > 0);

  function ask(s: RoleSwitchState) {
    if (readOnly) return;
    setMessage(null);
    setPending({ key: s.key, enabled: !s.enabled });
  }

  function confirm() {
    if (readOnly || !pending || update.isPending) return;
    update.mutate(pending);
  }

  return (
    <section aria-label={t("rolePermissions.title")} data-testid="role-permissions">
      <p className="text-sm text-[var(--color-text-muted)]">{t("rolePermissions.subtitle")}</p>
      {readOnly ? (
        <p
          className="mt-3 rounded-lg border border-gray-200 bg-[var(--color-bg)] px-3 py-2 text-sm text-[var(--color-text)]"
          role="note"
          data-testid="role-permissions-read-only"
        >
          {t("rolePermissions.readOnly")}
        </p>
      ) : null}
      {query.isError ? (
        <div className="mt-4">
          <p className="text-sm text-red-600" role="alert">
            {t("rolePermissions.loadError")}
          </p>
          <Button type="button" variant="outline" className="mt-3" onClick={() => void query.refetch()}>
            {t("admin.dashboard.retry")}
          </Button>
        </div>
      ) : (
        groups.map((g) => (
          <div key={g.key} className="mt-4" data-testid={`role-group-${g.key}`}>
            <h2 className="text-sm font-bold text-[var(--color-text)]">{t(`rolePermissions.groups.${g.key}`)}</h2>
            <ul className="mt-1 divide-y divide-gray-100">
              {g.switches.map((s) => {
                const labelId = `role-switch-${s.key}`;
                const asking = pending?.key === s.key;
                return (
                  <li key={s.key} className="py-4">
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <div className="min-w-0 flex-1 basis-56">
                        <h3 id={labelId} className="text-sm font-semibold text-[var(--color-text)]">
                          {t(`rolePermissions.switches.${s.key}.label`)}
                        </h3>
                        <p className="mt-1 text-xs text-[var(--color-text-muted)]">{t(descriptionKey(s.key))}</p>
                      </div>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={s.enabled}
                        aria-labelledby={labelId}
                        data-testid={`role-switch-${s.key}`}
                        disabled={readOnly || update.isPending}
                        onClick={() => ask(s)}
                        className={cn(
                          "inline-flex shrink-0 items-center gap-2 rounded-full border px-4 py-2 text-sm font-medium transition disabled:opacity-60",
                          s.enabled
                            ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
                            : "border-gray-200 bg-white text-[var(--color-text)]",
                        )}
                      >
                        <span aria-hidden className={cn("h-2.5 w-2.5 rounded-full", s.enabled ? "bg-white" : "bg-gray-300")} />
                        {s.enabled ? t("adminSettings.on") : t("adminSettings.off")}
                      </button>
                    </div>
                    {asking && pending && !readOnly ? (
                      <div
                        className="mt-3 space-y-3 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900"
                        role="alertdialog"
                        aria-labelledby={`${labelId}-confirm`}
                        data-testid={`role-switch-confirm-${s.key}`}
                      >
                        <p id={`${labelId}-confirm`}>
                          {pending.enabled
                            ? t("rolePermissions.confirmOn", { name: t(`rolePermissions.switches.${s.key}.label`) })
                            : t("rolePermissions.confirmOff", {
                                name: t(`rolePermissions.switches.${s.key}.label`),
                                effect: t(`rolePermissions.switches.${s.key}.off`),
                              })}
                        </p>
                        <div className="flex flex-wrap gap-2">
                          <Button
                            type="button"
                            size="sm"
                            variant={pending.enabled ? "primary" : "danger"}
                            loading={update.isPending}
                            onClick={confirm}
                          >
                            {pending.enabled ? t("rolePermissions.turnOn") : t("rolePermissions.turnOff")}
                          </Button>
                          <Button type="button" size="sm" variant="outline" onClick={() => setPending(null)}>
                            {t("common.cancel")}
                          </Button>
                        </div>
                      </div>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          </div>
        ))
      )}
      {message ? (
        <p
          className={cn("mt-2 text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
          role={message.kind === "ok" ? "status" : "alert"}
        >
          {message.text}
        </p>
      ) : null}
    </section>
  );
}
