// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-035 (plan 5.7, build notes 1.2 and 1.4): the Google card of
// `/admin/settings`, for the super admin only (AF-031 keeps platform switches
// with her). Who sees row A of the picker (`meet_auto_mode`) and the Calendar
// connection (`calendar_sync_mode`), the test accounts both use, Google's
// verification, the lifetime grant counter (amber at 50, red at 80 while not
// verified) and the guard, the room between حلقات (`meet_rest_access`), the
// attendance reading and its two rules, and what the server counts.

import { useEffect, useMemo, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { Search, UserMinus, UserPlus } from "lucide-react";
import { cn } from "@/lib/utils";
import { PageCard } from "../layout/PageCard";
import { Button } from "../ui/Button";
import { Input } from "../ui/Input";
import { SwitchRow } from "./SettingSwitchRow";
import {
  GOOGLE_MODES,
  MEET_REST_ACCESS,
  parseRangedInt,
  useUpdateAdminSettings,
  type AdminSettings,
  type GoogleMode,
  type MeetRestAccess,
} from "../../data/adminSettings";
import { useAdminGoogle, useSetGoogleTesters, testersErrorKey, type AdminGoogleGrants, type GoogleTester } from "../../data/google";
import { useUsersList } from "../../data/users";

/** Plan 5.7: amber from `warn_at`, red from `guard_at`, only while Google has not verified the app. */
export function grantsTone(grants: AdminGoogleGrants, verified: boolean): "normal" | "amber" | "red" {
  if (verified) return "normal";
  if (grants.count >= grants.guard_at) return "red";
  if (grants.count >= grants.warn_at) return "amber";
  return "normal";
}

function ModeChoice({
  id,
  label,
  help,
  value,
  disabled,
  onChange,
  testId,
}: {
  id: string;
  label: string;
  help: string;
  value: GoogleMode;
  disabled: boolean;
  onChange: (mode: GoogleMode) => void;
  testId: string;
}) {
  const { t } = useTranslation();
  return (
    <div className="min-w-0">
      <h3 id={id} className="text-base font-semibold text-[var(--color-text)]">
        {label}
      </h3>
      <p className="mt-1 text-sm text-[var(--color-text-muted)]">{help}</p>
      <div role="radiogroup" aria-labelledby={id} className="mt-3 flex flex-wrap gap-2" data-testid={testId}>
        {GOOGLE_MODES.map((mode) => (
          <button
            key={mode}
            type="button"
            role="radio"
            aria-checked={value === mode}
            disabled={disabled}
            onClick={() => value !== mode && onChange(mode)}
            data-testid={`${testId}-${mode}`}
            className={cn(
              "rounded-full border px-4 py-2 text-sm font-medium transition disabled:opacity-60",
              value === mode
                ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
                : "border-gray-200 bg-white text-[var(--color-text)]",
            )}
          >
            {t(`adminGoogleSettings.mode.${mode}`)}
          </button>
        ))}
      </div>
    </div>
  );
}

export function AdminGoogleSettingsCard({ settings, showCounts }: { settings: AdminSettings; showCounts: boolean }) {
  const { t } = useTranslation();
  const google = useAdminGoogle(showCounts);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const update = useUpdateAdminSettings(
    () => setMessage({ kind: "ok", text: t("adminSettings.saved") }),
    (text, code) =>
      setMessage({
        kind: "error",
        text: code === "invalid_setting" ? t("adminGoogleSettings.invalidSetting") : text || t("adminSettings.saveError"),
      }),
  );
  const busy = update.isPending;

  const meetMode = settings.meet_auto_mode ?? "off";
  const calendarMode = settings.calendar_sync_mode ?? "testers";
  const verified = settings.google_verified ?? false;
  const guardLifted = settings.google_cap_guard_lifted ?? false;
  const restAccess: MeetRestAccess = settings.meet_rest_access ?? "TRUSTED";
  const attendanceOn = settings.meet_attendance_enabled ?? true;
  const selfConfirm = settings.meet_self_confirm_absent ?? true;
  const storedHours = settings.meet_attendance_auto_close_hours ?? 48;

  const [hours, setHours] = useState(String(storedHours));
  const [hoursError, setHoursError] = useState<string | null>(null);
  useEffect(() => setHours(String(storedHours)), [storedHours]);

  function patch(p: Partial<AdminSettings>) {
    if (busy) return;
    setMessage(null);
    update.mutate(p);
  }

  function saveHours(e: FormEvent) {
    e.preventDefault();
    const n = parseRangedInt(hours, "meet_attendance_auto_close_hours");
    if (n === null) {
      setHoursError(t("adminGoogleSettings.autoCloseInvalid"));
      return;
    }
    setHoursError(null);
    patch({ meet_attendance_auto_close_hours: n });
  }

  const data = google.data;
  const grants = data?.grants;
  const tone = grants ? grantsTone(grants, verified) : "normal";

  return (
    <PageCard className="mt-4">
      <section aria-labelledby="admin-google-settings-title" className="space-y-6" data-testid="admin-google-settings">
        <div>
          <h2 id="admin-google-settings-title" className="text-lg font-semibold text-[var(--color-text)]">
            {t("adminGoogleSettings.title")}
          </h2>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("adminGoogleSettings.intro")}</p>
        </div>

        <ModeChoice
          id="meet-auto-mode-label"
          label={t("adminGoogleSettings.meetAutoMode")}
          help={t("adminGoogleSettings.meetAutoModeHint")}
          value={meetMode}
          disabled={busy}
          onChange={(mode) => patch({ meet_auto_mode: mode })}
          testId="meet-auto-mode"
        />
        <div className="border-t border-gray-100 pt-6">
          <ModeChoice
            id="calendar-sync-mode-label"
            label={t("adminGoogleSettings.calendarSyncMode")}
            help={t("adminGoogleSettings.calendarSyncModeHint")}
            value={calendarMode}
            disabled={busy}
            onChange={(mode) => patch({ calendar_sync_mode: mode })}
            testId="calendar-sync-mode"
          />
        </div>

        {showCounts ? (
          <div className="border-t border-gray-100 pt-6">
            <TestersEditor testers={data?.testers ?? []} loading={google.isPending} />
          </div>
        ) : null}

        <div className="border-t border-gray-100 pt-6">
          <SwitchRow
            id="google-verified-label"
            label={t("adminGoogleSettings.verified")}
            help={t("adminGoogleSettings.verifiedHint")}
            on={verified}
            disabled={busy}
            onToggle={() => patch({ google_verified: !verified })}
            testId="google-verified-switch"
          />
        </div>

        {grants ? (
          <div
            className={cn(
              "rounded-xl border px-4 py-3 text-sm",
              tone === "red"
                ? "border-red-200 bg-red-50 text-red-800"
                : tone === "amber"
                  ? "border-amber-200 bg-amber-50 text-amber-900"
                  : "border-gray-100 text-[var(--color-text)]",
            )}
            data-testid="google-grants"
            data-tone={tone}
          >
            <p className="font-medium">{t("admin.google.grants", { n: grants.count })}</p>
            {tone === "red" ? <p className="mt-1">{t("adminGoogleSettings.grantsGuard")}</p> : null}
            {tone === "amber" ? <p className="mt-1">{t("adminGoogleSettings.grantsWarn")}</p> : null}
          </div>
        ) : null}

        <SwitchRow
          id="google-guard-lifted-label"
          label={t("adminGoogleSettings.guardLifted")}
          help={t("adminGoogleSettings.guardLiftedHint")}
          on={guardLifted}
          disabled={busy}
          onToggle={() => patch({ google_cap_guard_lifted: !guardLifted })}
          testId="google-guard-lifted-switch"
        />

        <div className="border-t border-gray-100 pt-6">
          <h3 id="meet-rest-access-label" className="text-base font-semibold text-[var(--color-text)]">
            {t("adminGoogleSettings.restAccess")}
          </h3>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("adminGoogleSettings.restAccessHint")}</p>
          <div role="radiogroup" aria-labelledby="meet-rest-access-label" className="mt-3 space-y-2" data-testid="meet-rest-access">
            {MEET_REST_ACCESS.map((value) => (
              <button
                key={value}
                type="button"
                role="radio"
                aria-checked={restAccess === value}
                disabled={busy}
                onClick={() => restAccess !== value && patch({ meet_rest_access: value })}
                data-testid={`meet-rest-access-${value}`}
                className={cn(
                  "flex w-full min-w-0 flex-col gap-0.5 rounded-xl border px-4 py-3 text-start transition-colors disabled:opacity-60",
                  restAccess === value
                    ? "border-[var(--color-primary)] bg-[var(--color-primary-tint)]"
                    : "border-gray-200 hover:border-[var(--color-primary-light)]",
                )}
              >
                <span className="text-sm font-semibold text-[var(--color-text)]">{t(`adminGoogleSettings.rest.${value}`)}</span>
                <span className="text-xs text-[var(--color-text-muted)]">{t(`adminGoogleSettings.rest.${value}Hint`)}</span>
              </button>
            ))}
          </div>
        </div>

        <div className="border-t border-gray-100 pt-6">
          <SwitchRow
            id="meet-attendance-label"
            label={t("adminGoogleSettings.attendanceEnabled")}
            help={t("adminGoogleSettings.attendanceEnabledHint")}
            on={attendanceOn}
            disabled={busy}
            onToggle={() => patch({ meet_attendance_enabled: !attendanceOn })}
            testId="meet-attendance-switch"
          />
        </div>

        <form onSubmit={saveHours} noValidate className="flex flex-wrap items-end gap-3">
          <div className="min-w-0 flex-1 sm:max-w-xs">
            <Input
              id="meet-auto-close-hours"
              name="meet_attendance_auto_close_hours"
              label={t("adminGoogleSettings.autoCloseHours")}
              type="number"
              inputMode="numeric"
              min={0}
              max={720}
              dir="ltr"
              value={hours}
              onChange={(e) => setHours(e.target.value)}
              error={hoursError ?? undefined}
            />
            <p className="mt-1 text-xs text-[var(--color-text-muted)]">{t("adminGoogleSettings.autoCloseHoursHint")}</p>
          </div>
          <Button type="submit" variant="outline" disabled={busy} data-testid="meet-auto-close-save">
            {t("adminGoogleSettings.save")}
          </Button>
        </form>

        <SwitchRow
          id="meet-self-confirm-label"
          label={t("adminGoogleSettings.selfConfirm")}
          help={t("adminGoogleSettings.selfConfirmHint")}
          on={selfConfirm}
          disabled={busy}
          onToggle={() => patch({ meet_self_confirm_absent: !selfConfirm })}
          testId="meet-self-confirm-switch"
        />

        {data && (data.meet_spaces || typeof data.calendar_meet_cleared === "number") ? (
          <div className="space-y-3 border-t border-gray-100 pt-6" data-testid="google-counts">
            {data.meet_spaces ? (
              <div>
                <h3 className="text-sm font-semibold text-[var(--color-text)]">{t("adminGoogleSettings.spaces")}</h3>
                <dl className="mt-2 grid grid-cols-3 gap-2">
                  {(["active", "lost", "unmanaged"] as const).map((k) => (
                    <div key={k} className="min-w-0 rounded-xl border border-gray-100 px-3 py-2">
                      <dt className="truncate text-xs text-[var(--color-text-muted)]">
                        {t(`adminGoogleSettings.spaces${k[0].toUpperCase()}${k.slice(1)}`)}
                      </dt>
                      <dd className="text-xl font-bold tabular-nums text-[var(--color-text)]" dir="ltr" data-testid={`google-spaces-${k}`}>
                        {data.meet_spaces?.[k] ?? 0}
                      </dd>
                    </div>
                  ))}
                </dl>
              </div>
            ) : null}
            {typeof data.calendar_meet_cleared === "number" ? (
              <p className="text-sm text-[var(--color-text-muted)]" data-testid="google-calendar-meet-cleared">
                {t("adminGoogleSettings.calendarMeetCleared", { n: data.calendar_meet_cleared })}
              </p>
            ) : null}
          </div>
        ) : null}

        {message ? (
          <p
            className={cn("text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
            role={message.kind === "ok" ? "status" : "alert"}
            data-testid="admin-google-settings-message"
          >
            {message.text}
          </p>
        ) : null}
      </section>
    </PageCard>
  );
}

/** The test accounts: search users, add, remove (`PUT /api/admin/google/testers`). */
function TestersEditor({ testers, loading }: { testers: GoogleTester[]; loading: boolean }) {
  const { t } = useTranslation();
  const [search, setSearch] = useState("");
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const setTesters = useSetGoogleTesters(
    () => setMessage({ kind: "ok", text: t("adminGoogleSettings.testersSaved") }),
    (text, err) => {
      const key = testersErrorKey(err);
      setMessage({ kind: "error", text: key ? t(key) : text });
    },
  );
  const term = search.trim();
  const results = useUsersList({ search: term, role: "", limit: 6, enabled: term.length >= 2 });
  const ids = useMemo(() => new Set(testers.map((u) => u.id)), [testers]);
  const found = (results.data?.items ?? []).filter((u) => !ids.has(u.id));

  function save(next: string[]) {
    if (setTesters.isPending) return;
    setMessage(null);
    setTesters.mutate(next);
  }

  return (
    <div className="min-w-0" data-testid="google-testers">
      <h3 className="text-base font-semibold text-[var(--color-text)]">{t("adminGoogleSettings.testers")}</h3>
      <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("adminGoogleSettings.testersHint")}</p>
      {loading ? null : testers.length === 0 ? (
        <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("adminGoogleSettings.testersEmpty")}</p>
      ) : (
        <ul className="mt-3 divide-y divide-gray-100 rounded-xl border border-gray-100">
          {testers.map((u) => (
            <li key={u.id} className="flex min-w-0 items-center gap-3 px-4 py-2 text-sm" data-testid={`google-tester-${u.id}`}>
              <span className="min-w-0 flex-1">
                <span className="block truncate font-medium text-[var(--color-text)]">{u.name}</span>
                <bdi dir="ltr" className="block truncate text-xs text-[var(--color-text-muted)]">
                  {u.email}
                </bdi>
              </span>
              <Button
                type="button"
                variant="outline"
                size="xs"
                disabled={setTesters.isPending}
                onClick={() => save(testers.filter((x) => x.id !== u.id).map((x) => x.id))}
                data-testid={`google-tester-remove-${u.id}`}
              >
                <UserMinus aria-hidden />
                {t("adminGoogleSettings.testersRemove")}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="relative mt-3">
        <Search className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-[var(--color-text-muted)]" aria-hidden />
        <input
          type="search"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          placeholder={t("adminGoogleSettings.testersSearch")}
          aria-label={t("adminGoogleSettings.testersSearch")}
          className="block w-full min-w-0 rounded-xl border border-gray-200 bg-white py-2 ps-9 pe-3 text-base md:text-sm"
          data-testid="google-tester-search"
        />
      </div>
      {term.length >= 2 && results.data ? (
        found.length === 0 ? (
          <p className="mt-2 text-sm text-[var(--color-text-muted)]">{t("adminGoogleSettings.testersNoMatch")}</p>
        ) : (
          <ul className="mt-2 divide-y divide-gray-100 rounded-xl border border-gray-100">
            {found.map((u) => (
              <li key={u.id} className="flex min-w-0 items-center gap-3 px-4 py-2 text-sm">
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-medium text-[var(--color-text)]">{u.name}</span>
                  <bdi dir="ltr" className="block truncate text-xs text-[var(--color-text-muted)]">
                    {u.email}
                  </bdi>
                </span>
                <Button
                  type="button"
                  variant="outline"
                  size="xs"
                  disabled={setTesters.isPending}
                  onClick={() => {
                    save([...testers.map((x) => x.id), u.id]);
                    setSearch("");
                  }}
                  data-testid={`google-tester-add-${u.id}`}
                >
                  <UserPlus aria-hidden />
                  {t("adminGoogleSettings.testersAdd")}
                </Button>
              </li>
            ))}
          </ul>
        )
      ) : null}
      {message ? (
        <p
          className={cn("mt-2 text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
          role={message.kind === "ok" ? "status" : "alert"}
        >
          {message.text}
        </p>
      ) : null}
    </div>
  );
}
