// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { RemoteVideoTrack } from "livekit-client";
import { BookOpen, Maximize, Minimize, MonitorUp, Volume2, VolumeX, X } from "lucide-react";
import { cn } from "@/lib/utils";

type WebkitVideo = HTMLVideoElement & { webkitEnterFullscreen?: () => void };

export interface ScreenShareStageProps {
  track: RemoteVideoTrack;
  sharerName?: string | null;
  onShowMushaf: () => void;
  /** Hidden but mounted: adaptive stream pauses the video while hidden. */
  hidden?: boolean;
  /** The teacher's screen sound is being received. */
  hasAudio?: boolean;
  audioMuted?: boolean;
  onToggleAudioMuted?: () => void;
  className?: string;
}

function usePhonePortrait(): boolean {
  const query = "(max-width: 767px) and (orientation: portrait)";
  const [match, setMatch] = useState(
    () => typeof window !== "undefined" && !!window.matchMedia?.(query).matches,
  );
  useEffect(() => {
    const mq = window.matchMedia?.(query);
    if (!mq) return;
    const onChange = () => setMatch(mq.matches);
    onChange();
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);
  return match;
}

/** Student view of the teacher's shared screen. */
export function ScreenShareStage({
  track,
  sharerName,
  onShowMushaf,
  hidden = false,
  hasAudio = false,
  audioMuted = false,
  onToggleAudioMuted,
  className,
}: ScreenShareStageProps) {
  const { t } = useTranslation();
  const stageRef = useRef<HTMLDivElement | null>(null);
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [tipDismissed, setTipDismissed] = useState(false);
  const phonePortrait = usePhonePortrait();

  useEffect(() => {
    const el = videoRef.current;
    if (!el) return;
    setLoaded(false);
    const onData = () => setLoaded(true);
    el.addEventListener("loadeddata", onData);
    track.attach(el);
    if (el.readyState >= 2) setLoaded(true);
    return () => {
      el.removeEventListener("loadeddata", onData);
      track.detach(el);
    };
  }, [track]);

  useEffect(() => {
    const onChange = () => setIsFullscreen(document.fullscreenElement === stageRef.current);
    document.addEventListener("fullscreenchange", onChange);
    return () => document.removeEventListener("fullscreenchange", onChange);
  }, []);

  const toggleFullscreen = useCallback(() => {
    const stage = stageRef.current;
    if (!stage) return;
    if (document.fullscreenElement) {
      void document.exitFullscreen().catch(() => undefined);
      return;
    }
    if (typeof stage.requestFullscreen === "function") {
      void stage.requestFullscreen().catch(() => {
        (videoRef.current as WebkitVideo | null)?.webkitEnterFullscreen?.();
      });
      return;
    }
    // iOS Safari: only the video element can go full screen.
    (videoRef.current as WebkitVideo | null)?.webkitEnterFullscreen?.();
  }, []);

  return (
    <div
      ref={stageRef}
      hidden={hidden}
      data-testid="screen-share-stage"
      className={cn("flex h-full w-full flex-col bg-[#0A1A3F] text-white", className)}
      aria-label={t("liveSession.screenShare.teacherScreen")}
      role="region"
    >
      <div className="flex shrink-0 flex-wrap items-center justify-start gap-2 px-3 py-2">
        <span className="inline-flex items-center gap-2 rounded-full bg-white/10 px-3 py-1 text-sm font-medium">
          <span className="size-2 rounded-full bg-[var(--color-gold)]" aria-hidden />
          <MonitorUp className="size-4" aria-hidden />
          <span>{t("liveSession.screenShare.teacherScreen")}</span>
          {sharerName ? (
            <span className="hidden text-white/70 sm:inline">· {sharerName}</span>
          ) : null}
        </span>
        <div className="ms-auto flex items-center gap-2">
          {hasAudio && onToggleAudioMuted ? (
            <button
              type="button"
              onClick={onToggleAudioMuted}
              aria-pressed={audioMuted}
              data-testid="screen-audio-mute"
              aria-label={
                audioMuted
                  ? t("liveSession.screenShare.unmuteScreenAudio")
                  : t("liveSession.screenShare.muteScreenAudio")
              }
              title={
                audioMuted
                  ? t("liveSession.screenShare.unmuteScreenAudio")
                  : t("liveSession.screenShare.muteScreenAudio")
              }
              className="grid size-9 place-items-center rounded-lg bg-white/10 hover:bg-white/20 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--color-gold)]"
            >
              {audioMuted ? (
                <VolumeX className="size-4" aria-hidden />
              ) : (
                <Volume2 className="size-4" aria-hidden />
              )}
            </button>
          ) : null}
          <button
            type="button"
            onClick={onShowMushaf}
            className="inline-flex min-h-9 items-center gap-1.5 rounded-lg bg-white/10 px-3 text-sm font-medium hover:bg-white/20 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--color-gold)]"
          >
            <BookOpen className="size-4" aria-hidden />
            {t("liveSession.screenShare.showMushaf")}
          </button>
          <button
            type="button"
            onClick={toggleFullscreen}
            aria-label={
              isFullscreen
                ? t("liveSession.screenShare.exitFullscreen")
                : t("liveSession.screenShare.fullscreen")
            }
            title={
              isFullscreen
                ? t("liveSession.screenShare.exitFullscreen")
                : t("liveSession.screenShare.fullscreen")
            }
            className="grid size-9 place-items-center rounded-lg bg-white/10 hover:bg-white/20 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--color-gold)]"
          >
            {isFullscreen ? (
              <Minimize className="size-4" aria-hidden />
            ) : (
              <Maximize className="size-4" aria-hidden />
            )}
          </button>
        </div>
      </div>

      {phonePortrait && !tipDismissed ? (
        <div className="mx-3 mb-2 flex items-start gap-2 rounded-lg bg-white/10 px-3 py-2 text-xs leading-relaxed">
          <p className="flex-1">{t("liveSession.screenShare.rotateTip")}</p>
          <button
            type="button"
            onClick={() => setTipDismissed(true)}
            aria-label={t("liveSession.screenShare.dismiss")}
            className="grid size-6 shrink-0 place-items-center rounded hover:bg-white/20"
          >
            <X className="size-3.5" aria-hidden />
          </button>
        </div>
      ) : null}

      <div className="relative min-h-0 flex-1">
        <video
          ref={videoRef}
          className="absolute inset-0 h-full w-full object-contain"
          playsInline
          muted
          autoPlay
        />
        {!loaded ? (
          <div
            className="absolute inset-0 flex flex-col items-center justify-center gap-3 text-sm text-white/80"
            role="status"
          >
            <span className="size-8 animate-spin rounded-full border-2 border-white/25 border-t-[var(--color-gold)]" />
            {t("liveSession.screenShare.loading")}
          </div>
        ) : null}
      </div>
    </div>
  );
}
