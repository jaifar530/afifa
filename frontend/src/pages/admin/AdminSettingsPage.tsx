// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020: admin settings. Switches: male registration (off by default) and,
// AF-024, the university e-mail check at sign-up (on by default; it only asks
// students whose institution has e-mail domains).

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { cn } from "@/lib/utils";
import { useAdminSettings, useUpdateAdminSettings, type AdminSettings } from "../../data/adminSettings";
import { InstitutionsCard } from "../../components/admin/InstitutionsCard";
import { PlacesCard } from "../../components/courses/PlacesCard";
import { RecordingUsageCard } from "../../components/admin/RecordingUsageCard";

function SwitchRow({
  id,
  label,
  help,
  on,
  disabled,
  onToggle,
  testId,
}: {
  id: string;
  label: string;
  help: string;
  on: boolean;
  disabled: boolean;
  onToggle: () => void;
  testId: string;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex items-start justify-between gap-4">
      <div className="min-w-0">
        <h2 id={id} className="text-base font-semibold text-[var(--color-text)]">
          {label}
        </h2>
        <p className="mt-1 text-sm text-[var(--color-text-muted)]">{help}</p>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={on}
        aria-labelledby={id}
        data-testid={testId}
        disabled={disabled}
        onClick={onToggle}
        className={cn(
          "inline-flex shrink-0 items-center gap-2 rounded-full border px-4 py-2 text-sm font-medium transition disabled:opacity-60",
          on
            ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
            : "border-gray-200 bg-white text-[var(--color-text)]",
        )}
      >
        <span aria-hidden className={cn("h-2.5 w-2.5 rounded-full", on ? "bg-white" : "bg-gray-300")} />
        {on ? t("adminSettings.on") : t("adminSettings.off")}
      </button>
    </div>
  );
}

export function AdminSettingsPage() {
  const { t } = useTranslation();
  const query = useAdminSettings();
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const update = useUpdateAdminSettings(
    () => setMessage({ kind: "ok", text: t("adminSettings.saved") }),
    (text) => setMessage({ kind: "error", text: text || t("adminSettings.saveError") }),
  );

  const open = query.data?.male_registration_open ?? false;
  // Older servers do not send it: shown as on (the default), and not sent.
  const universityCheck = query.data?.university_email_check ?? true;

  function toggle(patch: Partial<AdminSettings>) {
    if (!query.data || update.isPending) return;
    setMessage(null);
    update.mutate(patch);
  }

  return (
    <PageShell
      breadcrumb={[{ label: t("adminSettings.title") }]}
      title={t("adminSettings.title")}
      description={t("adminSettings.subtitle")}
    >
      <PageCard>
        {query.isError ? (
          <div>
            <p className="text-sm text-red-600" role="alert">
              {t("adminSettings.loadError")}
            </p>
            <Button type="button" variant="outline" className="mt-3" onClick={() => void query.refetch()}>
              {t("admin.dashboard.retry")}
            </Button>
          </div>
        ) : (
          <div className="space-y-6">
            <SwitchRow
              id="male-switch-label"
              label={t("adminSettings.maleSwitch")}
              help={t("adminSettings.maleSwitchHelp")}
              on={open}
              disabled={!query.data || update.isPending}
              onToggle={() => toggle({ male_registration_open: !open })}
              testId="male-registration-switch"
            />
            <div className="border-t border-gray-100 pt-6">
              <SwitchRow
                id="university-email-switch-label"
                label={t("adminSettings.universitySwitch")}
                help={t("adminSettings.universitySwitchHelp")}
                on={universityCheck}
                disabled={!query.data || update.isPending || query.data.university_email_check === undefined}
                onToggle={() => toggle({ university_email_check: !universityCheck })}
                testId="university-email-switch"
              />
            </div>
          </div>
        )}
        {message ? (
          <p
            className={cn("mt-4 text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
            role={message.kind === "ok" ? "status" : "alert"}
          >
            {message.text}
          </p>
        ) : null}
      </PageCard>
      <InstitutionsCard />
      <PlacesCard />
      <RecordingUsageCard />
    </PageShell>
  );
}
