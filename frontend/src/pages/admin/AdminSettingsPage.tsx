// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020: admin settings. For now one switch: male registration (off by default).

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { cn } from "@/lib/utils";
import { useAdminSettings, useUpdateAdminSettings } from "../../data/adminSettings";
import { InstitutionsCard } from "../../components/admin/InstitutionsCard";
import { PlacesCard } from "../../components/courses/PlacesCard";

export function AdminSettingsPage() {
  const { t } = useTranslation();
  const query = useAdminSettings();
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const update = useUpdateAdminSettings(
    () => setMessage({ kind: "ok", text: t("adminSettings.saved") }),
    (text) => setMessage({ kind: "error", text: text || t("adminSettings.saveError") }),
  );

  const open = query.data?.male_registration_open ?? false;

  function toggle() {
    if (!query.data || update.isPending) return;
    setMessage(null);
    update.mutate({ male_registration_open: !open });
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
          <div className="flex items-start justify-between gap-4">
            <div>
              <h2 id="male-switch-label" className="text-base font-semibold text-[var(--color-text)]">
                {t("adminSettings.maleSwitch")}
              </h2>
              <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("adminSettings.maleSwitchHelp")}</p>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={open}
              aria-labelledby="male-switch-label"
              data-testid="male-registration-switch"
              disabled={!query.data || update.isPending}
              onClick={toggle}
              className={cn(
                "inline-flex shrink-0 items-center gap-2 rounded-full border px-4 py-2 text-sm font-medium transition disabled:opacity-60",
                open
                  ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
                  : "border-gray-200 bg-white text-[var(--color-text)]",
              )}
            >
              <span
                aria-hidden
                className={cn("h-2.5 w-2.5 rounded-full", open ? "bg-white" : "bg-gray-300")}
              />
              {open ? t("adminSettings.on") : t("adminSettings.off")}
            </button>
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
    </PageShell>
  );
}
