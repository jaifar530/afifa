// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042 (plan 2.3, 2.4.4, 4.2-4.4): the help video player. Opens over the
// page (full screen on a phone, a dialog on a computer); the page underneath
// is not left, so a half-filled form stays as it is. The videos are on our
// own server: when the player opens it asks for short-lived signed links
// (the video element cannot send the session header) and plays the file in
// a plain video element, with the Arabic subtitles on. Nothing is fetched
// before she presses play (`preload="none"`, no poster). At the end our own
// card («التالي» / «إعادة») covers the picture. If the browser refuses to
// start the sound by itself, a big «تشغيل» button does it on her tap.

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Dialog as DialogPrimitive } from "radix-ui";
import { Check, ExternalLink, Loader2, Play, RotateCcw, X } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/Button";
import {
  fetchMediaLinks,
  formatDuration,
  nextVideo,
  useHelpVideos,
  useSetWatched,
  videoSummary,
  videoTitle,
  type HelpVideo,
  type MediaLinks,
  type MediaSource,
} from "../../data/helpVideos";
import { useAuthStore } from "../../stores/authStore";
import { useHelpPlayer } from "./helpPlayerStore";

export type PlayerPhase = "loading" | "ready" | "failed" | "unavailable" | "ended";

/** `#t=` so the browser asks for the right part of the file first. */
function withStart(url: string, start: number): string {
  return start > 0 ? `${url}#t=${Math.floor(start)}` : url;
}

/** One video element with its links. Remounted for each video, start and retry. */
function VideoSurface({
  video,
  start,
  source,
  onPhase,
}: {
  video: HelpVideo;
  start: number;
  source: MediaSource;
  onPhase: (p: PlayerPhase) => void;
}) {
  const { t, i18n } = useTranslation();
  const ref = useRef<HTMLVideoElement>(null);
  const [links, setLinks] = useState<MediaLinks | null>(null);
  const [needsTap, setNeedsTap] = useState(false);
  /** Where to continue after the links were made again (expired, network). */
  const resumeAt = useRef(start);
  const renewed = useRef(false);
  const alive = useRef(true);

  useEffect(() => {
    alive.current = true;
    fetchMediaLinks(video.id, source)
      .then((l) => alive.current && setLinks(l))
      .catch(() => alive.current && onPhase("unavailable"));
    return () => {
      alive.current = false;
    };
    // Remounted by key for each video, start and retry.
  }, []);

  // New links: start (the press that opened the player is her gesture; a
  // browser that still refuses gets the big button).
  useEffect(() => {
    const el = ref.current;
    if (!el || !links) return;
    const p = el.play();
    if (p && typeof p.catch === "function") p.catch(() => alive.current && setNeedsTap(true));
  }, [links]);

  function showArabic(el: HTMLVideoElement) {
    const tracks = el.textTracks;
    if (!tracks) return;
    for (let i = 0; i < tracks.length; i++) {
      const tr = tracks[i];
      if (tr) tr.mode = tr.language === "ar" ? "showing" : "disabled";
    }
  }

  function onError() {
    const el = ref.current;
    if (!renewed.current) {
      // Links expire after two hours: make them again once, and go on from here.
      renewed.current = true;
      resumeAt.current = el && el.currentTime > 0 ? el.currentTime : start;
      fetchMediaLinks(video.id, source)
        .then((l) => alive.current && setLinks(l))
        .catch(() => alive.current && onPhase("unavailable"));
      return;
    }
    onPhase("failed");
  }

  return (
    <>
      {links ? (
        <video
          ref={ref}
          src={withStart(links.video, resumeAt.current)}
          preload="none"
          controls
          playsInline
          aria-label={t("help.player.frameTitle", { title: videoTitle(video, i18n.language) })}
          className="absolute inset-0 h-full w-full bg-black object-contain"
          data-testid="help-video-element"
          onLoadedMetadata={(e) => {
            const el = e.currentTarget;
            showArabic(el);
            if (resumeAt.current > 0 && el.currentTime < resumeAt.current - 0.5) el.currentTime = resumeAt.current;
          }}
          onPlaying={() => {
            setNeedsTap(false);
            onPhase("ready");
          }}
          onEnded={() => onPhase("ended")}
          onError={onError}
        >
          {links.captions ? <track kind="subtitles" srcLang="ar" label="العربية" src={links.captions} default /> : null}
        </video>
      ) : (
        <div className="absolute inset-0 flex items-center justify-center text-white/80" role="status" data-testid="help-video-loading">
          <Loader2 className="h-8 w-8 animate-spin" aria-hidden />
          <span className="sr-only">{t("help.player.loading")}</span>
        </div>
      )}
      {links && needsTap ? (
        <button
          type="button"
          className="absolute inset-0 flex items-center justify-center bg-black/40"
          onClick={() => {
            setNeedsTap(false);
            void ref.current?.play()?.catch(() => setNeedsTap(true));
          }}
          data-testid="help-video-tap"
        >
          <span className="inline-flex h-16 w-16 items-center justify-center rounded-full bg-white text-[var(--color-primary)] shadow-lg">
            <Play className="h-8 w-8 translate-x-0.5" aria-hidden />
          </span>
          <span className="sr-only">{t("help.player.tapToPlay")}</span>
        </button>
      ) : null}
    </>
  );
}

export function HelpVideoPlayerHost() {
  const { t, i18n } = useTranslation();
  const { queue, index, fromScreen, batch, play, replace, close } = useHelpPlayer();
  const current = queue[index] ?? null;
  const { data: videos = [] } = useHelpVideos();
  const signedIn = useAuthStore((s) => Boolean(s.user));
  const canEdit = useAuthStore((s) => Boolean(s.user?.permissions?.includes("operations_settings")));
  const setWatched = useSetWatched();
  const [phase, setPhase] = useState<PlayerPhase>("loading");
  const [attempt, setAttempt] = useState(0);

  const video = current?.video ?? null;
  const start = current?.start ?? 0;
  const preview = Boolean(current?.preview);
  const source: MediaSource = preview ? "admin" : signedIn ? "user" : "public";
  // The freshest copy (watched mark) of the playing video.
  const live = video ? (videos.find((v) => v.id === video.id) ?? video) : null;
  // AF-066: in a batch, the next one in its list (none after the last);
  // otherwise the catalogue's next.
  const batchNext = batch ? (queue[index + 1]?.video ?? null) : null;
  const next = !live || preview ? null : batch ? (batchNext ? (videos.find((v) => v.id === batchNext.id) ?? batchNext) : null) : nextVideo(videos, live);
  const playNext = (v: HelpVideo) => (batch ? play(index + 1) : replace(v, 0));

  useEffect(() => {
    setPhase("loading");
  }, [video?.id, start, attempt]);

  useEffect(() => {
    if (phase === "ended" && live && signedIn && !preview && !live.watched) {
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
                  className={cn("relative mx-auto max-w-full overflow-hidden bg-black sm:rounded-lg", portrait ? "" : "aspect-video w-full")}
                  style={portrait ? { aspectRatio: "1080 / 2338", height: "min(70dvh, 46rem)" } : undefined}
                  data-testid="help-video-box"
                >
                  {phase === "failed" || phase === "unavailable" ? (
                    <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-[var(--color-bg)] p-4 text-center" role="alert">
                      <p className="text-sm font-semibold text-[var(--color-text)]">
                        {phase === "unavailable" ? t("help.player.unavailable") : t("help.player.failed")}
                      </p>
                      {phase === "unavailable" && canEdit ? (
                        <p className="text-xs text-[var(--color-text-muted)]">{t("help.player.fixInAdmin")}</p>
                      ) : null}
                      {summary ? <p className="text-xs text-[var(--color-text-muted)]">{summary}</p> : null}
                      <Button type="button" size="sm" onClick={() => setAttempt((a) => a + 1)}>
                        <RotateCcw className="h-4 w-4" aria-hidden />
                        {t("help.player.retry")}
                      </Button>
                    </div>
                  ) : (
                    <VideoSurface key={`${live.id}:${start}:${attempt}`} video={live} start={start} source={source} onPhase={setPhase} />
                  )}
                  {phase === "ended" ? (
                    <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-[#0A1A3F]/95 p-4 text-center text-white">
                      {next ? (
                        <>
                          <p className="text-sm opacity-80">{t("help.player.next")}</p>
                          <p className="max-w-xs text-base font-semibold">{videoTitle(next, lang)}</p>
                          <Button type="button" onClick={() => playNext(next)} className="bg-white text-[var(--color-primary)] hover:bg-white/90">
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
                  {signedIn && !preview ? (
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
                    <p className="mb-2 text-sm font-semibold text-[var(--color-text)]">{batch ? t("help.player.batchList") : t("help.player.moreForScreen")}</p>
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
