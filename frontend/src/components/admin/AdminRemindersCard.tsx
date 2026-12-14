// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-036 (plan 13.2 R4, build notes D4): the two reminder stages before each
// online حلقة, platform settings of the super admin. Stage A 60..1440 minutes
// (default 180), stage B 5..60 (default 15), each on or off; the same ranges
// as the server (400 `invalid_setting`). The e-mails sent this month against
// the monthly budget are shown read only.

import { useEffect, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import { PageCard } from "../layout/PageCard";
import { Button } from "../ui/Button";
import { Input } from "../ui/Input";
import { SwitchRow } from "./SettingSwitchRow";
import { parseRangedInt, useUpdateAdminSettings, type AdminSettings } from "../../data/adminSettings";

export function AdminRemindersCard({ settings }: { settings: AdminSettings }) {
  const { t } = useTranslation();
  const storedA = settings.reminder_a_minutes ?? 180;
  const storedB = settings.reminder_b_minutes ?? 15;
  const [aOn, setAOn] = useState(settings.reminder_a_enabled ?? true);
  const [bOn, setBOn] = useState(settings.reminder_b_enabled ?? true);
  const [aMin, setAMin] = useState(String(storedA));
  const [bMin, setBMin] = useState(String(storedB));
  const [errors, setErrors] = useState<{ a?: string; b?: string }>({});
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);

  useEffect(() => {
    setAOn(settings.reminder_a_enabled ?? true);
    setBOn(settings.reminder_b_enabled ?? true);
    setAMin(String(settings.reminder_a_minutes ?? 180));
    setBMin(String(settings.reminder_b_minutes ?? 15));
  }, [settings.reminder_a_enabled, settings.reminder_b_enabled, settings.reminder_a_minutes, settings.reminder_b_minutes]);

  const update = useUpdateAdminSettings(
    () => setMessage({ kind: "ok", text: t("adminSettings.saved") }),
    (text, code) =>
      setMessage({
        kind: "error",
        text: code === "invalid_setting" ? t("adminGoogleSettings.invalidSetting") : text || t("adminSettings.saveError"),
      }),
  );

  function save(e: FormEvent) {
    e.preventDefault();
    if (update.isPending) return;
    const a = parseRangedInt(aMin, "reminder_a_minutes");
    const b = parseRangedInt(bMin, "reminder_b_minutes");
    const next = {
      a: a === null ? t("adminReminders.invalidA") : undefined,
      b: b === null ? t("adminReminders.invalidB") : undefined,
    };
    setErrors(next);
    setMessage(null);
    if (a === null || b === null) return;
    update.mutate({ reminder_a_enabled: aOn, reminder_a_minutes: a, reminder_b_enabled: bOn, reminder_b_minutes: b });
  }

  const month = settings.email_month;
  const monthShare = month && month.budget > 0 ? month.sent / month.budget : 0;

  return (
    <PageCard className="mt-4">
      <form onSubmit={save} noValidate className="space-y-6" data-testid="admin-reminders">
        <div>
          <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("adminReminders.title")}</h2>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("adminReminders.intro")}</p>
        </div>

        <div className="space-y-3">
          <SwitchRow
            id="reminder-a-label"
            label={t("adminReminders.stageA")}
            help={t("adminReminders.stageAHint")}
            on={aOn}
            disabled={update.isPending}
            onToggle={() => setAOn((v) => !v)}
            testId="reminder-a-switch"
          />
          <div className="sm:max-w-xs">
            <Input
              id="reminder-a-minutes"
              name="reminder_a_minutes"
              label={t("adminReminders.minutesBefore")}
              type="number"
              inputMode="numeric"
              min={60}
              max={1440}
              dir="ltr"
              value={aMin}
              onChange={(e) => setAMin(e.target.value)}
              error={errors.a}
            />
          </div>
        </div>

        <div className="space-y-3 border-t border-gray-100 pt-6">
          <SwitchRow
            id="reminder-b-label"
            label={t("adminReminders.stageB")}
            help={t("adminReminders.stageBHint")}
            on={bOn}
            disabled={update.isPending}
            onToggle={() => setBOn((v) => !v)}
            testId="reminder-b-switch"
          />
          <div className="sm:max-w-xs">
            <Input
              id="reminder-b-minutes"
              name="reminder_b_minutes"
              label={t("adminReminders.minutesBefore")}
              type="number"
              inputMode="numeric"
              min={5}
              max={60}
              dir="ltr"
              value={bMin}
              onChange={(e) => setBMin(e.target.value)}
              error={errors.b}
            />
          </div>
        </div>

        {month ? (
          <p
            className={cn(
              "rounded-xl border px-4 py-3 text-sm",
              monthShare >= 0.8 ? "border-amber-200 bg-amber-50 text-amber-900" : "border-gray-100 text-[var(--color-text)]",
            )}
            data-testid="email-month"
          >
            {t("adminReminders.emailMonth", { sent: month.sent, budget: month.budget })}
          </p>
        ) : null}

        <Button type="submit" disabled={update.isPending} data-testid="reminders-save">
          {t("adminReminders.save")}
        </Button>
        {message ? (
          <p
            className={cn("text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
            role={message.kind === "ok" ? "status" : "alert"}
            data-testid="admin-reminders-message"
          >
            {message.text}
          </p>
        ) : null}
      </form>
    </PageCard>
  );
}
