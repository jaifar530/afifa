// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020: admin settings. Switches: male registration (off by default) and,
// AF-024, the university e-mail check at sign-up (on by default; it only asks
// students whose institution has e-mail domains).
// AF-026: support contact (switch, WhatsApp number, e-mail) for the floating button and the home page.
// AF-031: the page opens with `operations_settings` (platform staff too). The
// two platform switches and the recordings usage need `app_settings` (the
// super admin); without it the switches show their value, disabled, with the
// line «يغيّرها مدير النظام».
// AF-030: «السماح بعقد الحلقات على Google Meet» (on by default); a platform switch, super admin only (AF-038).

import { useEffect, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { cn } from "@/lib/utils";
import { useAdminSettings, useUpdateAdminSettings, type AdminSettings } from "../../data/adminSettings";
import { InstitutionsCard } from "../../components/admin/InstitutionsCard";
import { PlacesCard } from "../../components/courses/PlacesCard";
import { RecordingUsageCard } from "../../components/admin/RecordingUsageCard";
import { usePublicConfig } from "../../lib/publicConfig";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";

function SwitchRow({
  id,
  label,
  help,
  on,
  disabled,
  onToggle,
  testId,
  note,
}: {
  id: string;
  label: string;
  help: string;
  on: boolean;
  disabled: boolean;
  onToggle: () => void;
  testId: string;
  /** AF-031: why the switch cannot be changed here. */
  note?: string;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex items-start justify-between gap-4">
      <div className="min-w-0">
        <h2 id={id} className="text-base font-semibold text-[var(--color-text)]">
          {label}
        </h2>
        <p className="mt-1 text-sm text-[var(--color-text-muted)]">{help}</p>
        {note ? (
          <p id={`${id}-note`} className="mt-1 text-xs font-medium text-[var(--color-text-muted)]" role="note">
            {note}
          </p>
        ) : null}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={on}
        aria-labelledby={id}
        aria-describedby={note ? `${id}-note` : undefined}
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
  // AF-027: the recordings space only matters while recording is switched on.
  const recordingOn = usePublicConfig()?.recording_enabled === true;
  const mayChangePlatform = can(useAuthStore((s) => s.user), "app_settings");
  const lockedNote = mayChangePlatform ? undefined : t("adminSettings.superAdminOnly");
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const update = useUpdateAdminSettings(
    () => setMessage({ kind: "ok", text: t("adminSettings.saved") }),
    (text) => setMessage({ kind: "error", text: text || t("adminSettings.saveError") }),
  );

  const open = query.data?.male_registration_open ?? false;
  // Older servers do not send it: shown as on (the default), and not sent.
  const universityCheck = query.data?.university_email_check ?? true;
  const meetDelivery = query.data?.meet_delivery_enabled ?? true;

  function toggle(patch: Partial<AdminSettings>) {
    if (!mayChangePlatform || !query.data || update.isPending) return;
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
              disabled={!mayChangePlatform || !query.data || update.isPending}
              onToggle={() => toggle({ male_registration_open: !open })}
              testId="male-registration-switch"
              note={lockedNote}
            />
            <div className="border-t border-gray-100 pt-6">
              <SwitchRow
                id="university-email-switch-label"
                label={t("adminSettings.universitySwitch")}
                help={t("adminSettings.universitySwitchHelp")}
                on={universityCheck}
                disabled={
                  !mayChangePlatform ||
                  !query.data ||
                  update.isPending ||
                  query.data.university_email_check === undefined
                }
                onToggle={() => toggle({ university_email_check: !universityCheck })}
                testId="university-email-switch"
                note={lockedNote}
              />
            </div>
            <div className="border-t border-gray-100 pt-6">
              <SwitchRow
                id="meet-delivery-switch-label"
                label={t("adminSettings.meetSwitch")}
                help={t("adminSettings.meetSwitchHelp")}
                on={meetDelivery}
                disabled={
                  !mayChangePlatform ||
                  !query.data ||
                  update.isPending ||
                  query.data.meet_delivery_enabled === undefined
                }
                onToggle={() => toggle({ meet_delivery_enabled: !meetDelivery })}
                testId="meet-delivery-switch"
                note={lockedNote}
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
      {query.data ? <SupportContactCard settings={query.data} /> : null}
      <InstitutionsCard />
      <PlacesCard />
      {recordingOn && mayChangePlatform ? <RecordingUsageCard /> : null}
    </PageShell>
  );
}

/** AF-026: the support contact. Saved together; the server checks the number and the address. */
function SupportContactCard({ settings }: { settings: AdminSettings }) {
  const { t } = useTranslation();
  const [enabled, setEnabled] = useState(settings.support_enabled);
  const [whatsapp, setWhatsapp] = useState(withPlus(settings.support_whatsapp));
  const [email, setEmail] = useState(settings.support_email);
  const [fieldError, setFieldError] = useState<{ field: "whatsapp" | "email"; text: string } | null>(null);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);

  useEffect(() => {
    setEnabled(settings.support_enabled);
    setWhatsapp(withPlus(settings.support_whatsapp));
    setEmail(settings.support_email);
  }, [settings.support_enabled, settings.support_whatsapp, settings.support_email]);

  const update = useUpdateAdminSettings(
    () => setMessage({ kind: "ok", text: t("adminSettings.saved") }),
    (text, code) => {
      if (code === "invalid_whatsapp") setFieldError({ field: "whatsapp", text: t("adminSettings.invalidWhatsapp") });
      else if (code === "invalid_email") setFieldError({ field: "email", text: t("adminSettings.invalidEmail") });
      else setMessage({ kind: "error", text: text || t("adminSettings.saveError") });
    },
  );

  function save(e: FormEvent) {
    e.preventDefault();
    if (update.isPending) return;
    setFieldError(null);
    setMessage(null);
    update.mutate({ support_enabled: enabled, support_whatsapp: whatsapp.trim(), support_email: email.trim() });
  }

  return (
    <PageCard className="mt-4">
      <form onSubmit={save} noValidate>
        <div className="flex items-start justify-between gap-4">
          <div>
            <h2 id="support-switch-label" className="text-base font-semibold text-[var(--color-text)]">
              {t("adminSettings.supportTitle")}
            </h2>
            <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("adminSettings.supportHelp")}</p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={enabled}
            aria-label={t("adminSettings.supportSwitch")}
            data-testid="support-switch"
            disabled={update.isPending}
            onClick={() => setEnabled((v) => !v)}
            className={cn(
              "inline-flex shrink-0 items-center gap-2 rounded-full border px-4 py-2 text-sm font-medium transition disabled:opacity-60",
              enabled
                ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
                : "border-gray-200 bg-white text-[var(--color-text)]",
            )}
          >
            <span aria-hidden className={cn("h-2.5 w-2.5 rounded-full", enabled ? "bg-white" : "bg-gray-300")} />
            {enabled ? t("adminSettings.on") : t("adminSettings.off")}
          </button>
        </div>
        <div className="mt-4 grid gap-4 md:grid-cols-2">
          <div>
            <Input
              id="support-whatsapp"
              name="support_whatsapp"
              label={t("adminSettings.supportWhatsapp")}
              type="tel"
              inputMode="tel"
              dir="ltr"
              autoComplete="off"
              value={whatsapp}
              onChange={(e) => setWhatsapp(e.target.value)}
              error={fieldError?.field === "whatsapp" ? fieldError.text : undefined}
            />
            <p className="mt-1 text-xs text-[var(--color-text-muted)]">{t("adminSettings.supportWhatsappHelp")}</p>
          </div>
          <Input
            id="support-email"
            name="support_email"
            label={t("adminSettings.supportEmail")}
            type="email"
            dir="ltr"
            autoComplete="off"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            error={fieldError?.field === "email" ? fieldError.text : undefined}
          />
        </div>
        <div className="mt-4">
          <Button type="submit" disabled={update.isPending} data-testid="support-save">
            {t("adminSettings.supportSave")}
          </Button>
        </div>
        {message ? (
          <p
            className={cn("mt-4 text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
            role={message.kind === "ok" ? "status" : "alert"}
          >
            {message.text}
          </p>
        ) : null}
      </form>
    </PageCard>
  );
}

/** The stored number is digits only (`wa.me` format); show it with its `+`. */
function withPlus(digits: string): string {
  return digits ? `+${digits}` : "";
}
