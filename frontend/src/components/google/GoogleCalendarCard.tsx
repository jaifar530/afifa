// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-009: Profile → "تقويم Google". Connect (explanation first), status, disconnect.
// AF-035 (plan 5.4, 5.6): «ربط Google» with both permissions, Calendar and
// Meet, each with its own connect button gated by `calendar_offered` /
// `meet_offered` (`GET /api/google/status`). Google revokes a permission for
// the whole app, so one disconnect covers both; the dialog says so and says
// what happens to her Meet rooms (closed, no longer opened by Afifa).
// An older server without `/api/google/status` keeps AF-009's calendar card.

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, CalendarDays, CheckCircle2, Link2, Video } from "lucide-react";
import { useQueryClient } from "@tanstack/react-query";
import { cn } from "@/lib/utils";
import i18n from "../../i18n";
import { userFacingApiError } from "../../lib/api";
import { CalendarCodeError, preloadCalendarPopup, requestCalendarCode } from "../../lib/googleAuth";
import { googleKeys } from "../../lib/queryKeys";
import {
  connectCalendar,
  googleErrorCode,
  grantGooglePermission,
  useCalendarStatus,
  useDisconnectCalendar,
  useDisconnectGoogle,
  useGoogleStatus,
  type CalendarStatus,
  type GooglePurpose,
} from "../../data/google";
import { meetLinkErrorMessage } from "../../data/venue";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { PageCard } from "../layout/PageCard";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { MeetConsentModals, type MeetConsentStep } from "./MeetConsentModals";

function connectErrorMessage(err: unknown): string {
  if (err instanceof CalendarCodeError) return i18n.t(`googleCalendar.errors.${err.reason}`);
  const code = googleErrorCode(err);
  if (code) {
    const key = `googleCalendar.errors.${code}`;
    if (i18n.exists(key)) return i18n.t(key);
  }
  return userFacingApiError(err);
}

/** AF-035: the card for whoever may connect Calendar or Meet. */
export function GoogleCalendarCard({ email }: { email?: string | null }) {
  const status = useGoogleStatus();
  if (status.isPending) return null;
  // An older server (404 → null) or an error: AF-009's calendar card.
  if (!status.data) return <LegacyCalendarCard email={email} />;
  return <GoogleConnectionCard email={email} />;
}

function GoogleConnectionCard({ email }: { email?: string | null }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const dates = useLocaleDate();
  const status = useGoogleStatus();
  const data = status.data;
  // One credential row per user: its `status` (`error` after `invalid_grant`)
  // is reported here for a Meet-only connection too.
  const calendar = useCalendarStatus(!!data?.connected);
  const [calendarExplain, setCalendarExplain] = useState(false);
  const [meetStep, setMeetStep] = useState<MeetConsentStep>(null);
  const [confirmOff, setConfirmOff] = useState(false);
  const [connecting, setConnecting] = useState<GooglePurpose | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const disconnect = useDisconnectGoogle(
    () => {
      setConfirmOff(false);
      setNotice(t("googleConnection.disconnected"));
    },
    (message) => {
      setConfirmOff(false);
      setError(message);
    },
  );

  const offered = !!data && (data.calendar_offered || data.meet_offered);
  useEffect(() => {
    if (offered) preloadCalendarPopup();
  }, [offered]);

  if (!data) return null;
  if (!data.connected && !data.calendar_offered && !data.meet_offered) return null;

  async function grant(purpose: GooglePurpose) {
    setCalendarExplain(false);
    setMeetStep(null);
    setError(null);
    setNotice(null);
    setConnecting(purpose);
    try {
      const result = await grantGooglePermission(purpose, email ?? undefined);
      if (result.kind !== "error" && result.status) qc.setQueryData(googleKeys.status(), result.status);
      if (result.kind === "granted") {
        void qc.invalidateQueries({ queryKey: googleKeys.all });
        setNotice(purpose === "meet" ? t("googleConnection.meetConnected") : t("googleCalendar.connected"));
      } else if (result.kind === "denied") {
        setError(purpose === "meet" ? t("meetLink.denied") : t("googleCalendar.errors.denied"));
      } else {
        setError(purpose === "meet" ? meetLinkErrorMessage(result.error) : connectErrorMessage(result.error));
      }
    } finally {
      setConnecting(null);
    }
  }

  const cal: CalendarStatus | undefined = calendar.data;
  // A dead connection still reads «ممنوح»: she reconnects through the same
  // permission (Meet first when she may, else Calendar).
  const inError = data.connected && cal?.status === "error";
  const reconnectPurpose: GooglePurpose | null =
    data.meet && data.meet_offered ? "meet" : data.calendar && data.calendar_offered ? "calendar" : null;
  const paused = cal?.paused_until && new Date(cal.paused_until).getTime() > Date.now();

  return (
    <PageCard>
      <div className="mb-4 flex items-center gap-2">
        <Link2 className="size-5 text-[var(--color-primary)]" aria-hidden />
        <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("googleConnection.title")}</h2>
      </div>
      <p className="mb-4 text-sm text-[var(--color-text-muted)]">{t("googleConnection.description")}</p>

      {inError ? (
        <div
          className="mb-4 flex flex-wrap items-start gap-3 rounded-xl border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-700"
          role="alert"
          data-testid="google-connection-error"
        >
          <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
          <span className="min-w-0 flex-1">{t("googleConnection.errorBanner")}</span>
          {reconnectPurpose ? (
            <Button
              type="button"
              size="sm"
              disabled={connecting !== null}
              loading={connecting !== null}
              onClick={() => (reconnectPurpose === "meet" ? setMeetStep("explain") : setCalendarExplain(true))}
              data-testid="google-reconnect"
            >
              {t("googleConnection.reconnect")}
            </Button>
          ) : null}
        </div>
      ) : null}

      {data.connected ? (
        <p className="mb-4 flex min-w-0 items-center gap-2 text-sm text-[var(--color-text)]" data-testid="google-connected-as">
          <CheckCircle2 className="size-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
          <span className="min-w-0 break-all">
            {t("googleConnection.connectedAs")}{" "}
            <bdi dir="ltr" className="font-medium">
              {data.google_email ?? "—"}
            </bdi>
          </span>
        </p>
      ) : (
        <p className="mb-4 text-sm text-[var(--color-text-muted)]">{t("googleConnection.notConnected")}</p>
      )}

      <ul className="space-y-3" data-testid="google-permissions">
        <PermissionRow
          testId="google-permission-calendar"
          icon={<CalendarDays className="size-5" aria-hidden />}
          label={t("googleConnection.calendar")}
          granted={data.calendar}
        >
          {data.calendar ? (
            <div className="space-y-1 text-xs text-[var(--color-text-muted)]">
              {cal?.last_sync_at ? <p>{t("googleCalendar.lastSync", { time: dates.mediumTime(cal.last_sync_at) })}</p> : null}
              {cal && cal.pending_jobs > 0 ? <p>{t("googleCalendar.pendingJobs", { count: cal.pending_jobs })}</p> : null}
              {cal && cal.failed_jobs > 0 ? (
                <p className="text-[var(--color-warning)]">{t("googleCalendar.failedJobs", { count: cal.failed_jobs })}</p>
              ) : null}
              {paused && cal?.paused_until ? (
                <p className="text-[var(--color-warning)]">{t("googleCalendar.paused", { time: dates.mediumTime(cal.paused_until) })}</p>
              ) : null}
            </div>
          ) : data.calendar_offered ? (
            <Button
              type="button"
              size="sm"
              disabled={connecting !== null}
              loading={connecting === "calendar"}
              onClick={() => setCalendarExplain(true)}
              data-testid="google-connect-calendar"
            >
              {t("googleConnection.connectCalendar")}
            </Button>
          ) : null}
        </PermissionRow>

        <PermissionRow
          testId="google-permission-meet"
          icon={<Video className="size-5" aria-hidden />}
          label={t("googleConnection.meet")}
          granted={data.meet}
        >
          {!data.meet && data.meet_offered ? (
            data.meet_paused ? (
              <p className="text-xs text-[var(--color-gold-text)]" data-testid="google-meet-paused">
                {t("meetLink.paused")}
              </p>
            ) : (
              <Button
                type="button"
                size="sm"
                disabled={connecting !== null}
                loading={connecting === "meet"}
                onClick={() => setMeetStep("explain")}
                data-testid="google-connect-meet"
              >
                {t("googleConnection.connectMeet")}
              </Button>
            )
          ) : null}
        </PermissionRow>
      </ul>

      {error ? (
        <p className="mt-3 text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      {notice ? (
        <p className="mt-3 text-sm text-[var(--color-primary)]" role="status">
          {notice}
        </p>
      ) : null}

      {data.connected ? (
        <div className="mt-4">
          <Button
            type="button"
            variant="outline"
            disabled={disconnect.isPending}
            onClick={() => setConfirmOff(true)}
            data-testid="google-disconnect"
          >
            {t("googleConnection.disconnect")}
          </Button>
        </div>
      ) : null}

      <Modal open={calendarExplain} title={t("googleCalendar.dialog.title")} onClose={() => setCalendarExplain(false)}>
        <ul className="mb-6 list-disc space-y-2 ps-5 text-sm leading-relaxed text-[var(--color-text)]">
          <li>{t("googleCalendar.dialog.writes")}</li>
          <li>{t("googleCalendar.dialog.neverReads")}</li>
          <li>{t("googleCalendar.dialog.studentsSee")}</li>
          <li>{t("googleCalendar.dialog.howToDisconnect")}</li>
        </ul>
        <div className="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setCalendarExplain(false)}>
            {t("common.cancel")}
          </Button>
          <Button type="button" variant="primary" onClick={() => void grant("calendar")} data-testid="google-calendar-continue">
            {t("googleCalendar.dialog.continue")}
          </Button>
        </div>
      </Modal>

      <MeetConsentModals
        step={meetStep}
        setStep={setMeetStep}
        verified={data.google_verified}
        onGoToGoogle={() => void grant("meet")}
      />

      <Modal open={confirmOff} title={t("googleConnection.disconnectTitle")} onClose={() => setConfirmOff(false)}>
        <div className="mb-6 space-y-3 text-sm leading-relaxed text-[var(--color-text)]" data-testid="google-disconnect-dialog">
          <p className="font-medium">{t("meetLink.disconnectNote")}</p>
          {data.meet ? <p>{t("meetLink.disconnectRooms")}</p> : null}
          {data.calendar ? <p>{t("googleCalendar.disconnectDialog.body")}</p> : null}
        </div>
        <div className="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setConfirmOff(false)}>
            {t("common.cancel")}
          </Button>
          <Button
            type="button"
            variant="danger"
            loading={disconnect.isPending}
            onClick={() => disconnect.mutate()}
            data-testid="google-disconnect-confirm"
          >
            {t("googleConnection.disconnect")}
          </Button>
        </div>
      </Modal>
    </PageCard>
  );
}

function PermissionRow({
  testId,
  icon,
  label,
  granted,
  children,
}: {
  testId: string;
  icon: React.ReactNode;
  label: string;
  granted: boolean;
  children?: React.ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <li className="min-w-0 rounded-xl border border-gray-100 px-4 py-3" data-testid={testId}>
      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
        <span className="shrink-0 text-[var(--color-primary)]">{icon}</span>
        <span className="min-w-0 flex-1 text-sm font-semibold text-[var(--color-text)]">{label}</span>
        <span
          className={cn(
            "inline-flex rounded-full px-2 py-0.5 text-xs font-semibold",
            granted ? "bg-[var(--color-primary-tint)] text-[var(--color-primary)]" : "bg-gray-100 text-gray-600",
          )}
          data-testid={`${testId}-state`}
        >
          {granted ? t("googleConnection.granted") : t("googleConnection.notGranted")}
        </span>
      </div>
      {children ? <div className="mt-2 min-w-0">{children}</div> : null}
    </li>
  );
}

/** AF-009's card, for a server without `/api/google/status`. */
function LegacyCalendarCard({ email }: { email?: string | null }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const dates = useLocaleDate();
  const status = useCalendarStatus();
  const [explainOpen, setExplainOpen] = useState(false);
  const [confirmOff, setConfirmOff] = useState(false);
  const [connecting, setConnecting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const disconnect = useDisconnectCalendar(
    () => {
      setConfirmOff(false);
      setNotice(t("googleCalendar.disconnected"));
    },
    (message) => {
      setConfirmOff(false);
      setError(message);
    },
  );

  const data = status.data;
  const enabled = data?.enabled === true;
  useEffect(() => {
    if (enabled) preloadCalendarPopup();
  }, [enabled]);

  // Hide the card entirely while the feature is off on the server.
  if (!data || !data.enabled) return null;

  const handleConnect = async () => {
    setExplainOpen(false);
    setError(null);
    setNotice(null);
    setConnecting(true);
    try {
      const code = await requestCalendarCode(email ?? undefined);
      const next = await connectCalendar(code);
      qc.setQueryData(googleKeys.calendarStatus(), next);
      setNotice(t("googleCalendar.connected"));
    } catch (err) {
      if (!(err instanceof CalendarCodeError && err.reason === "closed")) {
        setError(connectErrorMessage(err));
      }
    } finally {
      setConnecting(false);
    }
  };

  const inError = data.connected && data.status === "error";
  const paused = data.paused_until && new Date(data.paused_until).getTime() > Date.now();

  return (
    <PageCard>
      <div className="mb-4 flex items-center gap-2">
        <CalendarDays className="size-5 text-[var(--color-primary)]" aria-hidden />
        <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("googleCalendar.title")}</h2>
      </div>
      <p className="mb-4 text-sm text-[var(--color-text-muted)]">{t("googleCalendar.description")}</p>

      {inError ? (
        <div
          className="mb-4 flex items-start gap-2 rounded-xl border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-700"
          role="alert"
        >
          <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
          <span className="space-y-1">
            {/* AF-030: Meet series use a pasted link and keep their mode when the calendar goes. */}
            <span className="block">{t("googleCalendar.errorBanner")}</span>
          </span>
        </div>
      ) : null}

      {data.connected ? (
        <div className="space-y-2 text-sm text-[var(--color-text)]">
          {!inError ? (
            <p className="flex items-center gap-2">
              <CheckCircle2 className="size-4 text-[var(--color-primary)]" aria-hidden />
              <span>
                {t("googleCalendar.connectedAs")}{" "}
                <bdi dir="ltr" className="font-medium">
                  {data.google_email ?? "—"}
                </bdi>
              </span>
            </p>
          ) : null}
          {data.last_sync_at ? (
            <p className="text-[var(--color-text-muted)]">
              {t("googleCalendar.lastSync", { time: dates.mediumTime(data.last_sync_at) })}
            </p>
          ) : null}
          {data.pending_jobs > 0 ? (
            <p className="text-[var(--color-text-muted)]">
              {t("googleCalendar.pendingJobs", { count: data.pending_jobs })}
            </p>
          ) : null}
          {data.failed_jobs > 0 ? (
            <p className="text-[var(--color-warning)]">
              {t("googleCalendar.failedJobs", { count: data.failed_jobs })}
            </p>
          ) : null}
          {paused && data.paused_until ? (
            <p className="text-[var(--color-warning)]">
              {t("googleCalendar.paused", { time: dates.mediumTime(data.paused_until) })}
            </p>
          ) : null}
        </div>
      ) : (
        <p className="text-sm text-[var(--color-text-muted)]">{t("googleCalendar.notConnected")}</p>
      )}

      {error ? (
        <p className="mt-3 text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      {notice ? (
        <p className="mt-3 text-sm text-[var(--color-primary)]" role="status">
          {notice}
        </p>
      ) : null}

      <div className="mt-4 flex flex-wrap gap-2">
        {!data.connected || inError ? (
          <Button type="button" variant="primary" disabled={connecting} onClick={() => setExplainOpen(true)}>
            {connecting
              ? t("googleCalendar.connecting")
              : inError
                ? t("googleCalendar.reconnect")
                : t("googleCalendar.connect")}
          </Button>
        ) : null}
        {data.connected ? (
          <Button type="button" variant="outline" disabled={disconnect.isPending} onClick={() => setConfirmOff(true)}>
            {t("googleCalendar.disconnect")}
          </Button>
        ) : null}
      </div>

      <Modal open={explainOpen} title={t("googleCalendar.dialog.title")} onClose={() => setExplainOpen(false)}>
        <ul className="mb-6 list-disc space-y-2 ps-5 text-sm leading-relaxed text-[var(--color-text)]">
          <li>{t("googleCalendar.dialog.writes")}</li>
          <li>{t("googleCalendar.dialog.neverReads")}</li>
          <li>{t("googleCalendar.dialog.studentsSee")}</li>
          <li>{t("googleCalendar.dialog.howToDisconnect")}</li>
        </ul>
        <div className="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setExplainOpen(false)}>
            {t("common.cancel")}
          </Button>
          <Button type="button" variant="primary" onClick={() => void handleConnect()}>
            {t("googleCalendar.dialog.continue")}
          </Button>
        </div>
      </Modal>

      <Modal open={confirmOff} title={t("googleCalendar.disconnectDialog.title")} onClose={() => setConfirmOff(false)}>
        <p className="mb-6 text-sm leading-relaxed text-[var(--color-text)]">
          {t("googleCalendar.disconnectDialog.body")}
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setConfirmOff(false)}>
            {t("common.cancel")}
          </Button>
          <Button type="button" variant="danger" loading={disconnect.isPending} onClick={() => disconnect.mutate()}>
            {t("googleCalendar.disconnect")}
          </Button>
        </div>
      </Modal>
    </PageCard>
  );
}
