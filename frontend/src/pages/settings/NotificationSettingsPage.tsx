// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-013: notification preferences. Default: everything on.
//
// Two ways in:
// - signed in, from the profile page (inside the app layout);
// - from the link at the bottom of an email: `?token=...`, no sign-in needed.

import { useCallback, useEffect, useState, type ReactNode } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { BellRing, CalendarDays, CalendarClock, Mail, MailPlus, ShieldCheck } from "lucide-react";
import { api, userFacingApiError } from "../../lib/api";
import { PageCard } from "../../components/layout/PageCard";
import { PageShell } from "../../components/layout/PageShell";
import { AuthBrandHeader } from "../../components/auth/AuthBrandHeader";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { ProtectedRoute } from "../../components/ui/ProtectedRoute";
import { AppLayout } from "../../components/layout/AppLayout";

export type NotificationPrefKey =
  | "calendar_invites"
  | "invitation_emails"
  | "session_reminders"
  | "session_updates"
  | "other_emails";

export type NotificationPrefs = Record<NotificationPrefKey, boolean>;

interface PrefsResponse extends NotificationPrefs {
  name: string;
}

function prefsOnly(data: PrefsResponse): NotificationPrefs {
  return {
    calendar_invites: data.calendar_invites,
    invitation_emails: data.invitation_emails,
    session_reminders: data.session_reminders,
    session_updates: data.session_updates,
    other_emails: data.other_emails,
  };
}

const ROWS: { key: NotificationPrefKey; icon: ReactNode }[] = [
  { key: "calendar_invites", icon: <CalendarDays className="h-5 w-5" aria-hidden /> },
  { key: "invitation_emails", icon: <MailPlus className="h-5 w-5" aria-hidden /> },
  { key: "session_reminders", icon: <BellRing className="h-5 w-5" aria-hidden /> },
  { key: "session_updates", icon: <CalendarClock className="h-5 w-5" aria-hidden /> },
  { key: "other_emails", icon: <Mail className="h-5 w-5" aria-hidden /> },
];

function Toggle({
  checked,
  disabled,
  onChange,
  labelledBy,
  describedBy,
}: {
  checked: boolean;
  disabled?: boolean;
  onChange: (next: boolean) => void;
  labelledBy: string;
  describedBy: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-labelledby={labelledBy}
      aria-describedby={describedBy}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative inline-flex h-7 w-12 shrink-0 cursor-pointer items-center rounded-full transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)] focus-visible:ring-offset-2 disabled:cursor-not-allowed disabled:opacity-60 ${
        checked ? "bg-primary" : "bg-gray-300"
      }`}
    >
      <span
        className={`inline-block h-5 w-5 rounded-full bg-white shadow transition-transform ${
          checked ? "translate-x-6 rtl:-translate-x-6" : "translate-x-1 rtl:-translate-x-1"
        }`}
      />
    </button>
  );
}

/** The list of switches, shared by both entry points. */
function PreferencesForm({ token }: { token: string | null }) {
  const { t } = useTranslation();
  const [prefs, setPrefs] = useState<NotificationPrefs | null>(null);
  const [name, setName] = useState("");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saving, setSaving] = useState<NotificationPrefKey | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [savedKey, setSavedKey] = useState<NotificationPrefKey | null>(null);

  const url = token ? "notification-preferences/token" : "notification-preferences";
  const params = token ? { token } : undefined;

  useEffect(() => {
    let cancelled = false;
    api
      .get<PrefsResponse>(url, { params })
      .then(({ data }) => {
        if (cancelled) return;
        setPrefs(prefsOnly(data));
        setName(data.name);
      })
      .catch((err) => {
        if (!cancelled) setLoadError(userFacingApiError(err));
      });
    return () => {
      cancelled = true;
    };
  }, [url, token]);

  const change = useCallback(
    async (key: NotificationPrefKey, value: boolean) => {
      if (!prefs) return;
      const previous = prefs;
      setPrefs({ ...prefs, [key]: value });
      setSaving(key);
      setSaveError(null);
      setSavedKey(null);
      try {
        const { data } = await api.put<PrefsResponse>(url, { [key]: value }, { params });
        setPrefs(prefsOnly(data));
        setSavedKey(key);
        window.setTimeout(() => setSavedKey((k) => (k === key ? null : k)), 2500);
      } catch (err) {
        setPrefs(previous);
        setSaveError(userFacingApiError(err));
      } finally {
        setSaving(null);
      }
    },
    [prefs, url, token],
  );

  if (loadError) {
    return (
      <p className="text-sm text-red-600" role="alert">
        {token ? t("notificationPrefs.invalidLink") : loadError}
      </p>
    );
  }
  if (!prefs) {
    return (
      <div className="flex justify-center py-8">
        <div
          className="h-8 w-8 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent"
          role="status"
          aria-label={t("common.loading")}
        />
      </div>
    );
  }

  return (
    <div className="space-y-4">
      {token && name ? (
        <p className="text-base text-[var(--color-text)]">{t("notificationPrefs.greeting", { name })}</p>
      ) : null}
      <p className="text-sm text-[var(--color-text-muted)]">{t("notificationPrefs.intro")}</p>

      <ul className="divide-y divide-[var(--border)] rounded-xl border border-[var(--border)]">
        {ROWS.map(({ key, icon }) => {
          const labelId = `pref-${key}-label`;
          const descId = `pref-${key}-desc`;
          return (
            <li key={key} className="flex items-start gap-3 p-4">
              <span className="mt-0.5 text-[var(--color-primary)]">{icon}</span>
              <div className="min-w-0 flex-1">
                <p id={labelId} className="font-medium text-[var(--color-text)]">
                  {t(`notificationPrefs.${key}.label`)}
                </p>
                <p id={descId} className="mt-1 text-sm leading-relaxed text-[var(--color-text-muted)]">
                  {t(`notificationPrefs.${key}.description`)}
                </p>
                {savedKey === key ? (
                  <p className="mt-1 text-xs text-[var(--color-primary)]" role="status">
                    {t("notificationPrefs.saved")}
                  </p>
                ) : null}
              </div>
              <Toggle
                checked={prefs[key]}
                disabled={saving !== null}
                onChange={(v) => void change(key, v)}
                labelledBy={labelId}
                describedBy={descId}
              />
            </li>
          );
        })}
        <li className="flex items-start gap-3 bg-[var(--color-primary-tint)] p-4">
          <span className="mt-0.5 text-[var(--color-primary)]">
            <ShieldCheck className="h-5 w-5" aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <p className="font-medium text-[var(--color-text)]">{t("notificationPrefs.always.label")}</p>
            <p className="mt-1 text-sm leading-relaxed text-[var(--color-text-muted)]">
              {t("notificationPrefs.always.description")}
            </p>
          </div>
          <span className="shrink-0 rounded-full bg-white px-3 py-1 text-xs font-medium text-[var(--color-primary)]">
            {t("notificationPrefs.always.badge")}
          </span>
        </li>
      </ul>

      {saveError ? (
        <p className="text-sm text-red-600" role="alert">
          {saveError}
        </p>
      ) : null}
    </div>
  );
}

/** Signed-in view, inside the app layout. */
export function NotificationSettingsPage() {
  const { t } = useTranslation();
  return (
    <PageShell
      helpScreen="notification-settings"
      title={t("notificationPrefs.title")}
      backTo={{ to: "/profile", label: t("notificationPrefs.backToProfile") }}
    >
      <PageCard>
        <PreferencesForm token={null} />
      </PageCard>
    </PageShell>
  );
}

/** Opened from an email link: no sign-in needed. */
function TokenNotificationSettings({ token }: { token: string }) {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-screen items-start justify-center bg-[var(--color-bg)] px-4 py-10">
      <div
        className="relative w-full max-w-xl rounded-2xl bg-[var(--color-surface)] p-6 shadow-md sm:p-8"
        style={{ fontFamily: "var(--font-ui)" }}
      >
        <div className="absolute end-4 top-4">
          <LanguageSwitcher compact />
        </div>
        <AuthBrandHeader subtitle={t("notificationPrefs.title")} subtitleClassName="mt-4" />
        <div className="mt-6">
          <PreferencesForm token={token} />
        </div>
        <p className="mt-6 text-center text-sm">
          <Link to="/login" className="text-[var(--color-primary)] underline-offset-2 hover:underline">
            {t("notificationPrefs.openAfifa")}
          </Link>
        </p>
      </div>
    </div>
  );
}

/**
 * Route element for `/settings/notifications`: with `?token=` it shows the standalone
 * page; otherwise the signed-in page inside the app layout (child route via Outlet).
 */
export function NotificationSettingsEntry() {
  const [params] = useSearchParams();
  const token = params.get("token");
  if (token) return <TokenNotificationSettings token={token} />;
  return (
    <ProtectedRoute>
      <AppLayout />
    </ProtectedRoute>
  );
}

