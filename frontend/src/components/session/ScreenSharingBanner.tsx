// SPDX-License-Identifier: AGPL-3.0-or-later

import { useTranslation } from "react-i18next";
import { MonitorUp, RefreshCw, ScreenShareOff, Volume2, VolumeX } from "lucide-react";
import { cn } from "@/lib/utils";

export interface ScreenSharingBannerProps {
  onChange: () => void;
  onStop: () => void;
  /** The share carries sound (the browser gave an audio track). */
  hasAudio?: boolean;
  /** Screen sound goes to the students. */
  audioEnabled?: boolean;
  onToggleAudio?: () => void;
  className?: string;
}

/** Teacher-only bar shown while their screen is shared. Never shows the screen itself. */
export function ScreenSharingBanner({
  onChange,
  onStop,
  hasAudio = false,
  audioEnabled = true,
  onToggleAudio,
  className,
}: ScreenSharingBannerProps) {
  const { t } = useTranslation();
  const audioOn = hasAudio && audioEnabled;
  const audioTip = !hasAudio
    ? t("liveSession.screenShare.noAudioHint")
    : audioEnabled
      ? t("liveSession.screenShare.audioOnTip")
      : t("liveSession.screenShare.audioOffTip");
  return (
    <div
      role="status"
      data-testid="screen-sharing-banner"
      className={cn(
        "flex flex-wrap items-center gap-2 rounded-xl bg-primary px-3 py-2 text-sm text-primary-foreground shadow-md",
        className,
      )}
    >
      <span className="inline-flex items-center gap-2 font-medium">
        <span className="size-2 animate-pulse rounded-full bg-[var(--color-gold)]" aria-hidden />
        <MonitorUp className="size-4" aria-hidden />
        {t("liveSession.screenShare.youAreSharing")}
      </span>
      <div className="ms-auto flex items-center gap-2">
        {onToggleAudio ? (
          <button
            type="button"
            onClick={onToggleAudio}
            disabled={!hasAudio}
            aria-pressed={audioOn}
            title={audioTip}
            data-testid="screen-audio-toggle"
            className={cn(
              "inline-flex min-h-8 items-center gap-1.5 rounded-lg px-3 font-medium focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-white disabled:cursor-not-allowed disabled:opacity-60",
              audioOn ? "bg-white/25 hover:bg-white/35" : "bg-white/10 hover:bg-white/20",
            )}
          >
            {audioOn ? (
              <Volume2 className="size-3.5" aria-hidden />
            ) : (
              <VolumeX className="size-3.5" aria-hidden />
            )}
            {t("liveSession.screenShare.audio")}
          </button>
        ) : null}
        <button
          type="button"
          onClick={onChange}
          className="inline-flex min-h-8 items-center gap-1.5 rounded-lg bg-white/15 px-3 font-medium hover:bg-white/25 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-white"
        >
          <RefreshCw className="size-3.5" aria-hidden />
          {t("liveSession.screenShare.change")}
        </button>
        <button
          type="button"
          onClick={onStop}
          className="inline-flex min-h-8 items-center gap-1.5 rounded-lg bg-white px-3 font-semibold text-primary hover:bg-white/90 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-white"
        >
          <ScreenShareOff className="size-3.5" aria-hidden />
          {t("liveSession.screenShare.stopShort")}
        </button>
      </div>
      {!hasAudio ? (
        <p className="basis-full text-xs text-white/85" data-testid="screen-audio-hint">
          {t("liveSession.screenShare.noAudioHint")}
        </p>
      ) : audioEnabled ? (
        <p className="basis-full text-xs text-white/85">{t("liveSession.screenShare.headphonesHint")}</p>
      ) : null}
    </div>
  );
}
