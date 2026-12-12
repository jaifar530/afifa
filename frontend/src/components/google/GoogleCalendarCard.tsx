// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-009: Profile → "تقويم Google". Connect (explanation first), status, disconnect.

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, CalendarDays, CheckCircle2 } from "lucide-react";
import { useQueryClient } from "@tanstack/react-query";
import i18n from "../../i18n";
import { userFacingApiError } from "../../lib/api";
import { CalendarCodeError, preloadCalendarPopup, requestCalendarCode } from "../../lib/googleAuth";
import { googleKeys } from "../../lib/queryKeys";
import { connectCalendar, googleErrorCode, useCalendarStatus, useDisconnectCalendar } from "../../data/google";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { PageCard } from "../layout/PageCard";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";

function connectErrorMessage(err: unknown): string {
  if (err instanceof CalendarCodeError) return i18n.t(`googleCalendar.errors.${err.reason}`);
  const code = googleErrorCode(err);
  if (code) {
    const key = `googleCalendar.errors.${code}`;
    if (i18n.exists(key)) return i18n.t(key);
  }
  return userFacingApiError(err);
}

export function GoogleCalendarCard({ email }: { email?: string | null }) {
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
            <span className="block">{t("googleCalendar.errorBanner")}</span>
            {/* The backend switches Meet rooms back to the audio room when the connection fails. */}
            {data.meet_enabled ? <span className="block">{t("googleCalendar.errorBannerMeet")}</span> : null}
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
          <Button
            type="button"
            variant="primary"
            disabled={connecting}
            onClick={() => setExplainOpen(true)}
          >
            {connecting
              ? t("googleCalendar.connecting")
              : inError
                ? t("googleCalendar.reconnect")
                : t("googleCalendar.connect")}
          </Button>
        ) : null}
        {data.connected ? (
          <Button
            type="button"
            variant="outline"
            disabled={disconnect.isPending}
            onClick={() => setConfirmOff(true)}
          >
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
          {data.meet_enabled ? (
            <>
              {" "}
              {t("googleCalendar.disconnectDialog.meet")}
            </>
          ) : null}
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setConfirmOff(false)}>
            {t("common.cancel")}
          </Button>
          <Button
            type="button"
            variant="danger"
            loading={disconnect.isPending}
            onClick={() => disconnect.mutate()}
          >
            {t("googleCalendar.disconnect")}
          </Button>
        </div>
      </Modal>
    </PageCard>
  );
}
