// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useTranslation } from "react-i18next";
import { Circle, MonitorX, Volume2, X } from "lucide-react";
import { GradeToast } from "../../../components/session/GradeToast";
import type { ScreenShareError } from "@/hooks/useLivekitConnection";

const SCREEN_SHARE_ERROR_KEYS: Record<ScreenShareError, string> = {
  not_supported: "liveSession.screenShare.errors.notSupported",
  browser_denied: "liveSession.screenShare.errors.browserDenied",
  publish_denied: "liveSession.screenShare.errors.publishDenied",
  failed: "liveSession.screenShare.errors.failed",
};

function isMacOs(): boolean {
  if (typeof navigator === "undefined") return false;
  const nav = navigator as Navigator & { userAgentData?: { platform?: string } };
  const platform = nav.userAgentData?.platform ?? navigator.platform ?? "";
  return /mac/i.test(platform);
}

export interface LiveSessionToastsAndOverlaysProps {
  announce: string;
  audioPlaybackBlocked: boolean;
  onEnableAudio: () => void;
  browserSupported: boolean;
  reconnectedToast: boolean;
  gradeToast: { grade: string; notes?: string } | null;
  onDismissGradeToast: () => void;
  screenShareError?: ScreenShareError | null;
  onDismissScreenShareError?: () => void;
  screenShareInterrupted?: boolean;
  canShareAgain?: boolean;
  onShareAgain?: () => void;
  onDismissScreenShareInterrupted?: () => void;
  /** AF-007: the room's recording just started or stopped (everyone). */
  recordingNotice?: "started" | "stopped" | null;
  /** AF-007: the teacher's start or stop failed (localized message). */
  recordingError?: string | null;
  onDismissRecordingError?: () => void;
}

export function LiveSessionToastsAndOverlays({
  announce,
  audioPlaybackBlocked,
  onEnableAudio,
  browserSupported,
  reconnectedToast,
  gradeToast,
  onDismissGradeToast,
  screenShareError = null,
  onDismissScreenShareError,
  screenShareInterrupted = false,
  canShareAgain = false,
  onShareAgain,
  onDismissScreenShareInterrupted,
  recordingNotice = null,
  recordingError = null,
  onDismissRecordingError,
}: LiveSessionToastsAndOverlaysProps) {
  const { t } = useTranslation();
  return (
    <>
      <div className="sr-only" aria-live="polite" aria-atomic="true">
        {announce}
      </div>
      {audioPlaybackBlocked && (
        <button
          type="button"
          onClick={onEnableAudio}
          className="fixed inset-x-0 top-[max(0.5rem,env(safe-area-inset-top))] z-[70] flex items-center justify-center gap-2 bg-[#CD9303] px-4 py-2 text-sm text-white"
        >
          <Volume2 className="h-4 w-4" />
          {t("liveSession.tapToEnableAudio")}
        </button>
      )}
      {!browserSupported ? (
        <div
          className="fixed top-[max(0.5rem,env(safe-area-inset-top))] left-0 right-0 z-[60] border-b border-amber-200 bg-amber-50 px-4 py-2 text-center text-sm text-amber-900"
          role="alert"
        >
          {t("liveSession.browserNotSupported")}
        </div>
      ) : null}
      {reconnectedToast ? (
        <div
          className="fixed top-[max(3rem,env(safe-area-inset-top))] left-1/2 z-[60] -translate-x-1/2 rounded-full border border-green-200 bg-green-50 px-4 py-2 text-sm text-green-900 shadow-md"
          role="status"
        >
          {t("liveSession.reconnected")}
        </div>
      ) : null}
      {screenShareError ? (
        <div
          className="fixed bottom-24 start-1/2 z-[65] flex w-[min(32rem,calc(100%-1.5rem))] -translate-x-1/2 items-start gap-3 rounded-xl border border-red-200 bg-white px-4 py-3 text-sm text-[var(--color-text)] shadow-lg rtl:translate-x-1/2"
          role="alert"
          data-testid="screen-share-error"
        >
          <MonitorX className="mt-0.5 size-5 shrink-0 text-red-600" aria-hidden />
          <div className="flex-1 space-y-1">
            <p>{t(SCREEN_SHARE_ERROR_KEYS[screenShareError])}</p>
            {screenShareError === "browser_denied" && isMacOs() ? (
              <p className="text-[var(--color-text-muted)]">
                {t("liveSession.screenShare.errors.macHint")}
              </p>
            ) : null}
          </div>
          <button
            type="button"
            onClick={onDismissScreenShareError}
            aria-label={t("liveSession.screenShare.dismiss")}
            className="grid size-7 shrink-0 place-items-center rounded-md hover:bg-black/5"
          >
            <X className="size-4" aria-hidden />
          </button>
        </div>
      ) : null}
      {screenShareInterrupted ? (
        <div
          className="fixed bottom-24 start-1/2 z-[65] flex w-[min(32rem,calc(100%-1.5rem))] -translate-x-1/2 flex-wrap items-center gap-3 rounded-xl border border-[var(--color-gold)]/40 bg-white px-4 py-3 text-sm text-[var(--color-text)] shadow-lg rtl:translate-x-1/2"
          role="alert"
          data-testid="screen-share-interrupted"
        >
          <MonitorX className="size-5 shrink-0 text-[var(--color-gold-text)]" aria-hidden />
          <p className="flex-1">{t("liveSession.screenShare.interrupted")}</p>
          {canShareAgain && onShareAgain ? (
            <button
              type="button"
              onClick={onShareAgain}
              className="inline-flex min-h-8 items-center rounded-lg bg-primary px-3 font-semibold text-primary-foreground hover:bg-[var(--color-primary-hover)]"
            >
              {t("liveSession.screenShare.shareAgain")}
            </button>
          ) : null}
          <button
            type="button"
            onClick={onDismissScreenShareInterrupted}
            aria-label={t("liveSession.screenShare.dismiss")}
            className="grid size-7 shrink-0 place-items-center rounded-md hover:bg-black/5"
          >
            <X className="size-4" aria-hidden />
          </button>
        </div>
      ) : null}
      {recordingNotice ? (
        <div
          className="fixed top-[max(3rem,env(safe-area-inset-top))] left-1/2 z-[60] flex -translate-x-1/2 items-center gap-2 rounded-full border border-red-200 bg-white px-4 py-2 text-sm text-[var(--color-text)] shadow-md"
          role="status"
          data-testid="recording-notice"
        >
          <Circle
            className={recordingNotice === "started" ? "size-3 fill-[#C62828] text-[#C62828]" : "size-3 text-gray-400"}
            aria-hidden
          />
          {t(recordingNotice === "started" ? "recording.startedToast" : "recording.stoppedToast")}
        </div>
      ) : null}
      {recordingError ? (
        <div
          className="fixed bottom-24 start-1/2 z-[65] flex w-[min(32rem,calc(100%-1.5rem))] -translate-x-1/2 items-start gap-3 rounded-xl border border-red-200 bg-white px-4 py-3 text-sm text-[var(--color-text)] shadow-lg rtl:translate-x-1/2"
          role="alert"
          data-testid="recording-error"
        >
          <Circle className="mt-0.5 size-4 shrink-0 fill-red-600 text-red-600" aria-hidden />
          <p className="flex-1">{recordingError}</p>
          <button
            type="button"
            onClick={onDismissRecordingError}
            aria-label={t("recording.dismiss")}
            className="grid size-7 shrink-0 place-items-center rounded-md hover:bg-black/5"
          >
            <X className="size-4" aria-hidden />
          </button>
        </div>
      ) : null}
      {gradeToast ? (
        <GradeToast grade={gradeToast.grade} notes={gradeToast.notes} onDismiss={onDismissGradeToast} />
      ) : null}
    </>
  );
}
