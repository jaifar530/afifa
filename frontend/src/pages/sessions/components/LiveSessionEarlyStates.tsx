// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { MapPin } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { Button } from "../../../components/ui/Button";

export function LiveSessionLoading() {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)]">
      <div
        className="h-10 w-10 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent"
        role="status"
        aria-label={t("common.loading")}
      />
    </div>
  );
}

export function LiveSessionLoadError({
  message,
  onBack,
}: {
  message: string | null;
  onBack: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-screen flex-col items-center justify-center gap-4 bg-[var(--color-bg)] p-6">
      <p className="text-center text-[var(--color-text-muted)]">{message ?? t("errors.not_found")}</p>
      <Button type="button" variant="outline" onClick={onBack}>
        {t("common.back")}
      </Button>
    </div>
  );
}

export function LiveSessionAnotherTab() {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-screen flex-col items-center justify-center gap-6 bg-[var(--color-bg)] p-6">
      <p className="max-w-md text-center text-[var(--color-text)]">
        {t("liveSession.connectedFromAnotherTab")}
      </p>
      <Button type="button" variant="primary" onClick={() => window.location.reload()}>
        {t("liveSession.refreshPage")}
      </Button>
    </div>
  );
}

export function LiveSessionAuthExpired({ sessionId }: { sessionId: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();

  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] p-6">
      <div className="w-full max-w-md rounded-xl bg-white p-8 text-center shadow-[0_4px_24px_rgba(26,26,26,0.08)]">
        <h1 className="mb-3 text-xl font-semibold text-[var(--color-text)]">
          {t("liveSession.authExpired.title")}
        </h1>
        <p className="mb-6 text-[var(--color-text-muted)]">{t("liveSession.authExpired.body")}</p>
        <Button type="button" variant="primary" onClick={() => navigate(`/sessions/${sessionId}`)}>
          {t("liveSession.authExpired.action")}
        </Button>
      </div>
    </div>
  );
}

/**
 * AF-019 phase 5: an observer the server dropped (her teacher is no longer
 * hers, or her role changed) and who may no longer listen. The way out loads
 * her home page afresh, so a changed role takes effect.
 */
export function LiveSessionObserveLost() {
  const { t } = useTranslation();

  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] p-6">
      <div
        role="alert"
        className="w-full max-w-md rounded-xl bg-white p-8 text-center shadow-[0_4px_24px_rgba(26,26,26,0.08)]"
      >
        <h1 className="mb-3 text-xl font-semibold text-[var(--color-text)]">
          {t("liveSession.observeLost.title")}
        </h1>
        <p className="mb-6 text-[var(--color-text-muted)]">{t("liveSession.observeLost.body")}</p>
        <Button asChild variant="primary">
          <a href="/">{t("liveSession.observeLost.action")}</a>
        </Button>
      </div>
    </div>
  );
}

export function LiveSessionAccessBlocked({
  messageKey,
  sessionId,
}: {
  messageKey: string;
  sessionId: string;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();

  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] p-6">
      <div className="w-full max-w-md rounded-xl bg-white p-8 text-center shadow-[0_4px_24px_rgba(26,26,26,0.08)]">
        <p className="mb-6 text-[var(--color-text)]">{t(messageKey)}</p>
        <Button type="button" variant="primary" onClick={() => navigate(`/sessions/${sessionId}`)}>
          {t("live.goToSession")}
        </Button>
      </div>
    </div>
  );
}

/** Student opened /live before the teacher started — block until status flips to in_progress. */
export function LiveSessionNotStarted({
  scheduledAtLabel,
  ongoingSessionId,
  sessionId,
}: {
  scheduledAtLabel: string;
  ongoingSessionId: string | null;
  sessionId: string;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();

  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] p-6">
      <div className="w-full max-w-md rounded-xl bg-white p-8 text-center shadow-[0_4px_24px_rgba(26,26,26,0.08)]">
        <h1 className="mb-3 text-xl font-semibold text-[var(--color-text)]">
          {t("liveSession.notStarted.title")}
        </h1>
        <p className="mb-6 text-[var(--color-text-muted)]">
          {t("liveSession.notStarted.body", { time: scheduledAtLabel })}
        </p>
        <div className="flex flex-col items-stretch gap-3">
          {ongoingSessionId ? (
            <Button
              type="button"
              variant="primary"
              onClick={() => navigate(`/sessions/${ongoingSessionId}/live`, { replace: true })}
            >
              {t("liveSession.notStarted.joinOngoing")}
            </Button>
          ) : null}
          <Button type="button" variant="outline" onClick={() => navigate(`/sessions/${sessionId}`)}>
            {t("live.goToSession")}
          </Button>
        </div>
      </div>
    </div>
  );
}

/**
 * AF-024: the live page of a حضوري حلقة. It has no audio room (the server
 * answers `in_person_session`), so the page says where it is held instead of
 * a generic error.
 */
export function LiveSessionInPerson({
  sessionId,
  placeName,
  title,
}: {
  sessionId: string;
  placeName: string | null;
  title: string;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] p-4 sm:p-6">
      <div
        className="w-full max-w-md rounded-xl bg-white p-6 text-center shadow-[0_4px_24px_rgba(26,26,26,0.08)] sm:p-8"
        data-testid="live-in-person"
      >
        <MapPin className="mx-auto mb-3 h-10 w-10 text-[var(--color-primary)]" aria-hidden />
        <h1 className="mb-2 text-xl font-semibold text-[var(--color-text)]">{t("courses.inPerson.liveTitle")}</h1>
        <p className="mb-1 break-words font-medium text-[var(--color-text)]">{title}</p>
        <p className="mb-3 break-words text-[var(--color-text)]">
          {placeName ? t("courses.inPerson.at", { place: placeName }) : t("courses.inPerson.noPlace")}
        </p>
        <p className="mb-6 text-sm text-[var(--color-text-muted)]">{t("courses.inPerson.liveBody")}</p>
        <Button type="button" variant="primary" onClick={() => navigate(`/sessions/${sessionId}`)}>
          {t("courses.inPerson.toSession")}
        </Button>
      </div>
    </div>
  );
}
