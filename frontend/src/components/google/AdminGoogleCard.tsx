// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-009: admin dashboard card "Google": switches, sync queue, failed jobs, grants.
// W3 (AF-035): the grants tile reads the same count as «إعدادات Google»
// (`grants.count` of `GET /api/admin/google`: everyone who ever granted any
// Google permission, of Google's `cap`), with the same colour rule, and links
// to «الإعدادات» for whoever may open them. AF-009's `lifetime_grants` (the
// calendar-only table) is used only by an older server that has no `grants`.

import { useState } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { RotateCcw } from "lucide-react";
import { cn } from "@/lib/utils";
import { grantsTone, useAdminGoogle, useGoogleStatus, useRetryGoogleJob } from "../../data/google";
import { useAdminSettings } from "../../data/adminSettings";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { PageCard } from "../layout/PageCard";
import { Button } from "../ui/Button";
import { Skeleton } from "../ui/Skeleton";

/** Calendar app consent cap while the Google app is unverified. */
const UNVERIFIED_USER_CAP = 100;

function OnOff({ on }: { on: boolean }) {
  const { t } = useTranslation();
  return (
    <span
      className={cn(
        "inline-flex rounded-full px-2 py-0.5 text-xs font-semibold",
        on ? "bg-[var(--color-primary-tint)] text-[var(--color-primary)]" : "bg-gray-100 text-gray-600",
      )}
    >
      {on ? t("adminGoogle.on") : t("adminGoogle.off")}
    </span>
  );
}

function Stat({ label, value, tone, testId }: { label: string; value: number | string; tone?: "warn" | "danger"; testId?: string }) {
  return (
    <div className="rounded-xl border border-gray-100 px-3 py-2" data-testid={testId} data-tone={tone ?? "normal"}>
      <p className="text-xs text-[var(--color-text-muted)]">{label}</p>
      <p
        className={cn(
          "mt-0.5 text-xl font-bold tabular-nums",
          tone === "danger" ? "text-red-700" : tone === "warn" ? "text-[var(--color-warning)]" : "text-[var(--color-text)]",
        )}
        dir="ltr"
      >
        {value}
      </p>
    </div>
  );
}

export function AdminGoogleCard() {
  const { t } = useTranslation();
  const dates = useLocaleDate();
  const query = useAdminGoogle();
  // AF-030: Meet is the admin's switch now (a pasted link), not GOOGLE_MEET_ENABLED.
  const settings = useAdminSettings();
  const [error, setError] = useState<string | null>(null);
  const retry = useRetryGoogleJob((message) => setError(message));
  const user = useAuthStore((s) => s.user);
  const data = query.data;
  const grants = data?.grants;
  // W4: a google_admin holder without operations_settings is refused the
  // settings; Google's review is then read from her own status (any user).
  const status = useGoogleStatus(settings.isError);
  const verified = settings.data?.google_verified ?? status.data?.google_verified ?? false;
  const grantsLevel = grants ? grantsTone(grants, verified) : "normal";

  return (
    <section className="space-y-3">
      <h3 className="text-lg font-semibold text-[var(--color-text)]">{t("adminGoogle.title")}</h3>
      <PageCard>
        {query.isLoading ? (
          <Skeleton className="h-32 w-full" />
        ) : !data ? (
          <p className="text-sm text-red-600" role="alert">
            {t("adminGoogle.loadFailed")}
          </p>
        ) : (
          <div className="space-y-5">
            <div className="flex flex-wrap gap-x-6 gap-y-2 text-sm text-[var(--color-text)]">
              <span className="inline-flex items-center gap-2">
                {t("adminGoogle.signIn")} <OnOff on={data.sign_in_enabled} />
              </span>
              <span className="inline-flex items-center gap-2">
                {t("adminGoogle.calendar")} <OnOff on={data.calendar_enabled} />
              </span>
              <span className="inline-flex items-center gap-2" data-testid="admin-google-meet">
                {t("adminGoogle.meet")} <OnOff on={settings.data?.meet_delivery_enabled ?? data.meet_enabled} />
              </span>
            </div>
            <p className="text-xs text-[var(--color-text-muted)]">{t("adminGoogle.meetHint")}</p>

            {data.missing_settings.length > 0 ? (
              <p className="text-xs text-[var(--color-text-muted)]">
                {t("adminGoogle.missingSettings")}{" "}
                <bdi dir="ltr" className="font-mono">
                  {data.missing_settings.join(", ")}
                </bdi>
              </p>
            ) : null}

            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
              <Stat label={t("adminGoogle.queue")} value={data.queue_length} />
              <Stat label={t("adminGoogle.failed")} value={data.failed_jobs} tone={data.failed_jobs > 0 ? "warn" : undefined} />
              <Stat label={t("adminGoogle.connectedTeachers")} value={data.connected_teachers} />
              <Stat
                label={t("adminGoogle.inError")}
                value={data.credentials_in_error}
                tone={data.credentials_in_error > 0 ? "warn" : undefined}
              />
              <Stat label={t("adminGoogle.paused")} value={data.paused_teachers} />
              {grants ? (
                <Stat
                  testId="admin-google-grants"
                  label={t("adminGoogle.grantsLabel")}
                  value={`${grants.count} / ${grants.cap}`}
                  tone={grantsLevel === "red" ? "danger" : grantsLevel === "amber" ? "warn" : undefined}
                />
              ) : (
                <Stat
                  testId="admin-google-grants"
                  label={t("adminGoogle.lifetimeGrants")}
                  value={`${data.lifetime_grants} / ${UNVERIFIED_USER_CAP}`}
                  tone={data.lifetime_grants >= UNVERIFIED_USER_CAP * 0.8 ? "warn" : undefined}
                />
              )}
            </div>
            {grants ? (
              <p className="text-xs text-[var(--color-text-muted)]" data-testid="admin-google-grants-hint">
                {t("adminGoogle.grantsHint")}
                {can(user, "app_settings") ? (
                  <>
                    {" "}
                    <Link to="/admin/settings" className="font-medium text-[var(--color-primary)] underline" data-testid="admin-google-settings-link">
                      {t("adminGoogle.settingsLink")}
                    </Link>
                  </>
                ) : null}
              </p>
            ) : (
              <p className="text-xs text-[var(--color-text-muted)]">{t("adminGoogle.lifetimeHint")}</p>
            )}
            {data.last_quota_exceeded_at ? (
              <p className="text-xs text-[var(--color-warning)]">
                {t("adminGoogle.lastQuota", { time: dates.mediumTime(data.last_quota_exceeded_at) })}
              </p>
            ) : null}

            <div>
              <h4 className="mb-2 text-sm font-semibold text-[var(--color-text)]">{t("adminGoogle.recentFailed")}</h4>
              {data.recent_failed.length === 0 ? (
                <p className="text-sm text-[var(--color-text-muted)]">{t("adminGoogle.noFailed")}</p>
              ) : (
                <ul className="divide-y divide-gray-100 rounded-xl border border-gray-100">
                  {data.recent_failed.map((job) => (
                    <li key={job.id} className="flex flex-wrap items-center gap-3 px-4 py-3 text-sm">
                      <div className="min-w-0 flex-1">
                        <p className="font-medium text-[var(--color-text)]">
                          {job.organizer_name ?? "—"}{" "}
                          <bdi dir="ltr" className="font-mono text-xs text-[var(--color-text-muted)]">
                            {job.kind}
                          </bdi>
                        </p>
                        <p className="truncate text-xs text-[var(--color-text-muted)]">
                          {t("adminGoogle.attempts", { count: job.attempts })}
                          {job.last_error ? (
                            <>
                              {" · "}
                              <bdi dir="ltr">{job.last_error}</bdi>
                            </>
                          ) : null}
                          {job.finished_at ? ` · ${dates.mediumTime(job.finished_at)}` : null}
                        </p>
                      </div>
                      <Button
                        type="button"
                        variant="outline"
                        size="xs"
                        disabled={retry.isPending && retry.variables === job.id}
                        onClick={() => {
                          setError(null);
                          retry.mutate(job.id);
                        }}
                      >
                        <RotateCcw aria-hidden />
                        {t("adminGoogle.retry")}
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
              {error ? (
                <p className="mt-2 text-sm text-red-600" role="alert">
                  {error}
                </p>
              ) : null}
            </div>
          </div>
        )}
      </PageCard>
    </section>
  );
}
