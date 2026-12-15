// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042 (plan 2.3, 2.4.4, 4.2-4.4): the help video player. Opens over the
// page (full screen on a phone, a dialog on a computer); the page underneath
// is not left, so a half-filled form stays as it is. The YouTube frame and
// the player API exist only once she pressed play. Arabic subtitles on; at
// the end our own card («التالي» / «إعادة») covers YouTube's end screen; a
// blocked or failed player shows a fallback with «فتح في يوتيوب».

import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Dialog as DialogPrimitive } from "radix-ui";
import { Check, ExternalLink, Play, RotateCcw, X } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/Button";
import {
  formatDuration,
  nextVideo,
  useHelpVideos,
  useSetWatched,
  videoSummary,
  videoTitle,
  type HelpVideo,
} from "../../data/helpVideos";
import { embedUrl, watchUrl } from "../../lib/youtubeId";
import { useAuthStore } from "../../stores/authStore";
import { useHelpPlayer } from "./helpPlayerStore";
import { attachPlayer, YT_ENDED, YT_UNAVAILABLE, type YtPlayer } from "./youtubeApi";

/** Seconds to wait for the player to report ready (plan 4.4). */
export const READY_TIMEOUT_MS = 8000;

export type PlayerPhase = "loading" | "ready" | "blocked" | "unavailable" | "ended";

/** One frame with its API wiring. Remounted for each video, start and retry. */
function Frame({
  video,
  start,
  onPhase,
}: {
  video: HelpVideo;
  start: number;
  onPhase: (p: PlayerPhase) => void;
}) {
  const { t, i18n } = useTranslation();
  const ref = useRef<HTMLIFrameElement>(null);
  const src = useMemo(
    () => embedUrl({ videoId: video.youtube_id, start, language: i18n.language, origin: window.location.origin }),
    [video.youtube_id, start, i18n.language],
  );

  useEffect(() => {
    let player: YtPlayer | null = null;
    let ready = false;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      if (!ready && !cancelled) onPhase("blocked");
    }, READY_TIMEOUT_MS);
    const frame = ref.current;
    if (frame) {
      attachPlayer(frame, {
        onReady: () => {
          ready = true;
          window.clearTimeout(timer);
          if (!cancelled) onPhase("ready");
        },
        onStateChange: (e) => {
          if (e.data === YT_ENDED && !cancelled) onPhase("ended");
        },
        onError: (e) => {
          window.clearTimeout(timer);
          if (!cancelled) onPhase(YT_UNAVAILABLE.has(e.data) ? "unavailable" : "blocked");
        },
      })
        .then((p) => {
          player = p;
        })
        .catch(() => {
          window.clearTimeout(timer);
          if (!cancelled) onPhase("blocked");
        });
    }
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      try {
        player?.destroy();
      } catch {
        /* the frame is gone already */
      }
    };
    // The frame is remounted by key for each video, start and retry.
  }, []);

  return (
    <iframe
      ref={ref}
      src={src}
      title={t("help.player.frameTitle", { title: videoTitle(video, i18n.language) })}
      allow="autoplay; encrypted-media; picture-in-picture; fullscreen"
      allowFullScreen
      referrerPolicy="strict-origin-when-cross-origin"
      className="absolute inset-0 h-full w-full border-0"
      data-testid="help-video-frame"
    />
  );
}

export function HelpVideoPlayerHost() {
  const { t, i18n } = useTranslation();
  const { queue, index, fromScreen, play, replace, close } = useHelpPlayer();
  const current = queue[index] ?? null;
  const { data: videos = [] } = useHelpVideos();
  const signedIn = useAuthStore((s) => Boolean(s.user));
  const canEdit = useAuthStore((s) => Boolean(s.user?.permissions?.includes("operations_settings")));
  const setWatched = useSetWatched();
  const [phase, setPhase] = useState<PlayerPhase>("loading");
  const [attempt, setAttempt] = useState(0);

  const video = current?.video ?? null;
  const start = current?.start ?? 0;
  // The freshest copy (watched mark) of the playing video.
  const live = video ? (videos.find((v) => v.id === video.id) ?? video) : null;
  const next = live ? nextVideo(videos, live) : null;

  useEffect(() => {
    setPhase("loading");
  }, [video?.id, start, attempt]);

  useEffect(() => {
    if (phase === "ended" && live && signedIn && !live.watched) {
      setWatched.mutate({ id: live.id, watched: true });
    }
    // Mark once per end.
  }, [phase]);

  const open = Boolean(video);
  const lang = i18n.language;
  const portrait = video?.orientation === "portrait";
  const title = video ? videoTitle(video, lang) : "";
  const summary = video ? videoSummary(video, lang) : "";

  return (
    <DialogPrimitive.Root open={open} onOpenChange={(o) => (o ? undefined : close())}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="fixed inset-0 z-[90] bg-black/60" />
        <DialogPrimitive.Content
          aria-describedby={undefined}
          className={cn(
            "fixed z-[90] flex flex-col bg-[var(--color-surface)] outline-none",
            // Phone: full screen. Computer: a centred dialog.
            "inset-0 overflow-y-auto sm:inset-auto sm:start-1/2 sm:top-1/2 sm:max-h-[94dvh] sm:-translate-y-1/2 sm:rounded-2xl sm:shadow-2xl ltr:sm:-translate-x-1/2 rtl:sm:translate-x-1/2",
            portrait ? "sm:w-[min(26rem,94vw)]" : "sm:w-[min(56rem,94vw)]",
          )}
          style={{ fontFamily: "var(--font-ui)" }}
          data-testid="help-video-player"
        >
          {video && live ? (
            <>
              <div className="flex items-start gap-2 px-4 pb-2 pt-[max(0.75rem,env(safe-area-inset-top))]">
                <DialogPrimitive.Title className="min-w-0 flex-1 text-base font-semibold leading-snug text-[var(--color-text)]">
                  {title}
                </DialogPrimitive.Title>
                <DialogPrimitive.Close asChild>
                  <Button type="button" variant="ghost" size="icon-sm" aria-label={t("common.close")} className="shrink-0">
                    <X className="h-5 w-5" aria-hidden />
                  </Button>
                </DialogPrimitive.Close>
              </div>

              <div className="px-0 sm:px-4">
                <div
                  className={cn("relative mx-auto overflow-hidden bg-black sm:rounded-lg", portrait ? "" : "aspect-video w-full")}
                  style={portrait ? { aspectRatio: "1080 / 2338", height: "min(70dvh, 46rem)" } : undefined}
                >
                  {phase === "blocked" || phase === "unavailable" ? (
                    <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-[var(--color-bg)] p-4 text-center" role="alert">
                      <p className="text-sm font-semibold text-[var(--color-text)]">
                        {phase === "unavailable" ? t("help.player.unavailable") : t("help.player.blocked")}
                      </p>
                      {phase === "unavailable" && canEdit ? (
                        <p className="text-xs text-[var(--color-text-muted)]">{t("help.player.fixInAdmin")}</p>
                      ) : null}
                      {summary ? <p className="text-xs text-[var(--color-text-muted)]">{summary}</p> : null}
                      <div className="flex flex-wrap justify-center gap-2">
                        {phase === "blocked" ? (
                          <Button type="button" size="sm" onClick={() => setAttempt((a) => a + 1)}>
                            <RotateCcw className="h-4 w-4" aria-hidden />
                            {t("help.player.retry")}
                          </Button>
                        ) : null}
                        <Button asChild type="button" size="sm" variant="outline">
                          <a href={watchUrl(live.youtube_id, start)} target="_blank" rel="noopener noreferrer">
                            <ExternalLink className="h-4 w-4" aria-hidden />
                            {t("help.player.openOnYoutube")}
                          </a>
                        </Button>
                      </div>
                    </div>
                  ) : (
                    <Frame key={`${live.id}:${start}:${attempt}`} video={live} start={start} onPhase={setPhase} />
                  )}
                  {phase === "ended" ? (
                    <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-[#0A1A3F]/95 p-4 text-center text-white">
                      {next ? (
                        <>
                          <p className="text-sm opacity-80">{t("help.player.next")}</p>
                          <p className="max-w-xs text-base font-semibold">{videoTitle(next, lang)}</p>
                          <Button type="button" onClick={() => replace(next, 0)} className="bg-white text-[var(--color-primary)] hover:bg-white/90">
                            <Play className="h-4 w-4" aria-hidden />
                            {t("help.player.playNext")}
                          </Button>
                        </>
                      ) : null}
                      <Button type="button" variant="outline" onClick={() => setAttempt((a) => a + 1)} className="border-white/60 bg-transparent text-white hover:bg-white/10">
                        <RotateCcw className="h-4 w-4" aria-hidden />
                        {t("help.player.replay")}
                      </Button>
                    </div>
                  ) : null}
                </div>
              </div>

              <div className="space-y-3 px-4 pb-[max(1rem,env(safe-area-inset-bottom))] pt-3">
                {start > 0 ? (
                  <p className="text-sm text-[var(--color-text-muted)]">
                    {t("help.player.startsAt", { time: formatDuration(start, lang) })}
                    {" · "}
                    <button type="button" className="font-medium text-[var(--color-primary)] underline-offset-2 hover:underline" onClick={() => replace(live, 0)}>
                      {t("help.player.fromStart")}
                    </button>
                  </p>
                ) : null}
                {summary ? <p className="text-sm leading-relaxed text-[var(--color-text)]">{summary}</p> : null}
                {!lang.toLowerCase().startsWith("ar") ? (
                  <p className="text-xs text-[var(--color-text-muted)]">{t("help.player.englishNote")}</p>
                ) : null}
                <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                  {signedIn ? (
                    <label className="inline-flex min-h-11 cursor-pointer items-center gap-2 text-sm">
                      <input
                        type="checkbox"
                        className="h-4 w-4 accent-[#2E7D32]"
                        checked={live.watched}
                        disabled={setWatched.isPending}
                        onChange={(e) => setWatched.mutate({ id: live.id, watched: e.target.checked })}
                      />
                      {t("help.player.watched")}
                    </label>
                  ) : null}
                  {fromScreen ? (
                    <a href="/help" target="_blank" rel="noopener" className="inline-flex min-h-11 items-center gap-1 text-sm font-medium text-[var(--color-primary)] hover:underline">
                      {t("help.player.allVideos")}
                      <ExternalLink className="h-3.5 w-3.5" aria-hidden />
                    </a>
                  ) : null}
                </div>

                {queue.length > 1 ? (
                  <div className="border-t border-[var(--border)] pt-3">
                    <p className="mb-2 text-sm font-semibold text-[var(--color-text)]">{t("help.player.moreForScreen")}</p>
                    <ul className="space-y-1">
                      {queue.map((m, i) => (
                        <li key={m.video.id}>
                          <button
                            type="button"
                            onClick={() => play(i)}
                            aria-current={i === index ? "true" : undefined}
                            className={cn(
                              "flex min-h-11 w-full items-center gap-2 rounded-md px-2 py-1.5 text-start text-sm hover:bg-[var(--color-primary-tint)]",
                              i === index && "bg-[var(--color-primary-tint)] font-semibold",
                            )}
                          >
                            <Play className="h-4 w-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
                            <span className="min-w-0 flex-1 line-clamp-2">{videoTitle(m.video, lang)}</span>
                            {videos.find((v) => v.id === m.video.id)?.watched ? (
                              <Check className="h-4 w-4 shrink-0 text-[#2E7D32]" aria-label={t("help.watchedMark")} />
                            ) : null}
                            <span className="shrink-0 tabular-nums text-[var(--color-text-muted)]">{formatDuration(m.video.duration_seconds, lang)}</span>
                          </button>
                        </li>
                      ))}
                    </ul>
                  </div>
                ) : null}
              </div>
            </>
          ) : null}
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}
