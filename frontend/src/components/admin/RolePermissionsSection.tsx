// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «صلاحيات الأدوار». The admin's switches for the teacher role
// (`GET/PUT /api/admin/role-settings`). Each toggle first says what changes
// and asks for confirmation. `supervisor_manage` is stored on the server but
// gates nothing in phase 4 (supervisors only read), so it is not shown.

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

/** Switches shown on the screen: the teacher's six. */
export const VISIBLE_ROLE_SWITCHES: readonly RoleSwitchKey[] = [
  "teacher_create_rooms",
  "teacher_public_rooms",
  "teacher_invite_students",
  "teacher_manage_enrollments",
  "teacher_manage_sessions",
  "teacher_archive_rooms",
];

export function RolePermissionsSection() {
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

  const switches: RoleSwitchState[] = (query.data?.switches ?? []).filter((s) =>
    VISIBLE_ROLE_SWITCHES.includes(s.key),
  );

  function ask(s: RoleSwitchState) {
    setMessage(null);
    setPending({ key: s.key, enabled: !s.enabled });
  }

  function confirm() {
    if (!pending || update.isPending) return;
    update.mutate(pending);
  }

  return (
    <section aria-label={t("rolePermissions.title")} data-testid="role-permissions">
      <p className="text-sm text-[var(--color-text-muted)]">{t("rolePermissions.subtitle")}</p>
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
        <ul className="mt-4 divide-y divide-gray-100">
          {switches.map((s) => {
            const labelId = `role-switch-${s.key}`;
            const asking = pending?.key === s.key;
            return (
              <li key={s.key} className="py-4">
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0 flex-1 basis-56">
                    <h3 id={labelId} className="text-sm font-semibold text-[var(--color-text)]">
                      {t(`rolePermissions.switches.${s.key}.label`)}
                    </h3>
                    <p className="mt-1 text-xs text-[var(--color-text-muted)]">
                      {t(`rolePermissions.switches.${s.key}.off`)}
                    </p>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={s.enabled}
                    aria-labelledby={labelId}
                    data-testid={`role-switch-${s.key}`}
                    disabled={update.isPending}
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
                {asking && pending ? (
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
