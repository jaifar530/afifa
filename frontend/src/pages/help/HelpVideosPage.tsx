// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042 (plan 2.1-2.3): «فيديوهات الشرح» at `/help`, for everyone signed in.
// Phone first: search at the top (sticky on a phone), role tabs when she sees
// more than one audience («لكِ» first), «ابدئي من هنا», then task groups of
// one-row cards (title, length, a tick when watched). A card opens the player
// in place. No video is fetched until she presses play.
//
// AF-066: a direct link, `/help?v=P06` or `/help?v=P16-P17-P18` (codes, in
// that order), opens the player with the videos of the link she may see,
// once the list has loaded; then `v` leaves the address (replace), so a
// refresh or «رجوع» does not open it again. Several codes play as a batch
// (next in the list). A code she cannot open (unknown, hidden, above her
// role) is left out with one calm line, the same line for every case.

import { useEffect, useMemo, useRef, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Check, CirclePlay, Info, Search, Video, X } from "lucide-react";
import { cn } from "@/lib/utils";
import { PageShell } from "../../components/layout/PageShell";
import { EmptyState } from "../../components/ui/EmptyState";
import { useHelpPlayer } from "../../components/help/helpPlayerStore";
import {
  audienceTabs,
  compareVideos,
  formatDuration,
  groupVideos,
  linkedVideos,
  parseVideoLink,
  searchVideos,
  useHelpVideos,
  videoSummary,
  videoTitle,
  type HelpAudience,
  type HelpVideo,
} from "../../data/helpVideos";
import { audienceOfRole } from "../../data/helpScreens";
import { useAuthStore } from "../../stores/authStore";
import { can } from "../../lib/permissions";

function VideoCard({ video, showAudience }: { video: HelpVideo; showAudience?: boolean }) {
  const { t, i18n } = useTranslation();
  const open = useHelpPlayer((s) => s.open);
  const lang = i18n.language;
  const english = !lang.toLowerCase().startsWith("ar");
  return (
    <li>
      <button
        type="button"
        onClick={() => open([{ video, start: 0 }])}
        className="flex min-h-14 w-full items-center gap-3 rounded-xl border border-[var(--border)] bg-[var(--color-surface)] px-3 py-2.5 text-start shadow-sm transition-colors hover:border-[var(--color-primary-light)] hover:bg-[var(--color-primary-tint)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)]"
        data-testid={`help-card-${video.code}`}
      >
        <CirclePlay className="h-6 w-6 shrink-0 text-[var(--color-primary)]" aria-hidden />
        <span className="min-w-0 flex-1">
          <span className="line-clamp-2 text-sm font-semibold leading-snug text-[var(--color-text)]">{videoTitle(video, lang)}</span>
          {showAudience || english ? (
            <span className="mt-0.5 block text-xs text-[var(--color-text-muted)]">
              {showAudience ? t(`help.audience.${video.audience}`) : null}
              {showAudience && english ? " · " : null}
              {english ? t("help.arabicOnly") : null}
            </span>
          ) : null}
        </span>
        {video.watched ? (
          <span className="inline-flex shrink-0 items-center text-[#2E7D32]" title={t("help.watchedMark")}>
            <Check className="h-4 w-4" aria-hidden />
            <span className="sr-only">{t("help.watchedMark")}</span>
          </span>
        ) : null}
        <span className="shrink-0 text-xs tabular-nums text-[var(--color-text-muted)]">
          <span className="sr-only">{t("help.length")} </span>
          {formatDuration(video.duration_seconds, lang)}
        </span>
      </button>
    </li>
  );
}

function tabLabel(t: (k: string) => string, audience: HelpAudience, own: HelpAudience): string {
  return audience === own ? t("help.tabs.own") : t(`help.tabs.${audience}`);
}

export function HelpVideosPage() {
  const { t, i18n } = useTranslation();
  const role = useAuthStore((s) => s.user?.role ?? null);
  // AF-050 (plan 4.6): whoever keeps the catalogue gets a way to it from the empty page.
  const managesVideos = can(useAuthStore((s) => s.user), "operations_settings");
  const { data: videos = [], isLoading, isError, refetch } = useHelpVideos();
  const [query, setQuery] = useState("");
  const tabs = useMemo(() => audienceTabs(videos), [videos]);
  const own: HelpAudience = role ? audienceOfRole(role) : "student";
  const [chosen, setChosen] = useState<HelpAudience | null>(null);
  const tab = chosen && tabs.includes(chosen) ? chosen : (tabs[0] ?? own);
  const lang = i18n.language;
  const [searchParams, setSearchParams] = useSearchParams();
  const linkParam = searchParams.get("v");
  const [linkNotice, setLinkNotice] = useState<"some" | "none" | null>(null);
  const linkHandled = useRef(false);

  // AF-066: the direct link, once the list is here.
  useEffect(() => {
    if (linkParam === null) {
      linkHandled.current = false;
      return;
    }
    if (isLoading || isError || linkHandled.current) return;
    linkHandled.current = true;
    const raw = linkParam.trim();
    const codes = parseVideoLink(raw);
    const { found, missing } = linkedVideos(videos, codes);
    if (found.length > 0) {
      useHelpPlayer.getState().open(
        found.map((video) => ({ video, start: 0 })),
        { batch: codes.length > 1 },
      );
    }
    setLinkNotice(raw === "" ? null : found.length === 0 ? "none" : missing ? "some" : null);
    setSearchParams(
      (prev) => {
        const p = new URLSearchParams(prev);
        p.delete("v");
        return p;
      },
      { replace: true },
    );
  }, [linkParam, isLoading, isError, videos, setSearchParams]);

  const inTab = useMemo(() => videos.filter((v) => v.audience === tab), [videos, tab]);
  const startHere = useMemo(() => inTab.filter((v) => v.start_here).sort(compareVideos), [inTab]);
  const groups = useMemo(() => groupVideos(inTab), [inTab]);
  const results = useMemo(() => (query.trim() ? searchVideos(videos, query) : []), [videos, query]);
  const searching = query.trim().length > 0;

  return (
    <PageShell title={t("help.title")} description={t("help.description")} helpScreen="help">
      <div className="sticky top-0 z-20 -mx-4 bg-[var(--color-bg)] px-4 pb-2 pt-1 sm:static sm:mx-0 sm:bg-transparent sm:px-0 sm:pt-0">
        <label className="relative block">
          <span className="sr-only">{t("help.search")}</span>
          <Search className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-text-muted)]" aria-hidden />
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("help.searchPlaceholder")}
            className="h-11 w-full rounded-xl border border-[var(--input)] bg-[var(--color-surface)] pe-3 ps-9 text-base outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)] sm:text-sm"
            data-testid="help-search"
          />
        </label>
      </div>

      {linkNotice ? (
        <p
          role="status"
          className="flex items-start gap-2 rounded-xl border border-[var(--border)] bg-[var(--color-primary-tint)] px-3 py-2 text-sm text-[var(--color-text)]"
          data-testid="help-link-notice"
        >
          <Info className="mt-0.5 h-4 w-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
          <span className="min-w-0 flex-1">{linkNotice === "none" ? t("help.link.none") : t("help.link.some")}</span>
          <button
            type="button"
            onClick={() => setLinkNotice(null)}
            className="-m-1 shrink-0 rounded p-1 text-[var(--color-text-muted)] hover:text-[var(--color-text)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)]"
            aria-label={t("common.close")}
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
        </p>
      ) : null}

      {isLoading ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : isError ? (
        <div role="alert" className="space-y-2 text-sm">
          <p className="text-red-700">{t("help.loadError")}</p>
          <button type="button" onClick={() => void refetch()} className="font-medium text-[var(--color-primary)] hover:underline">
            {t("help.player.retry")}
          </button>
        </div>
      ) : videos.length === 0 ? (
        <EmptyState
          icon={<Video className="h-10 w-10" aria-hidden />}
          title={t("help.empty")}
          description={t("help.emptyHint")}
          primaryAction={managesVideos ? { label: t("guidance.empty.helpManage"), to: "/admin/help-videos" } : undefined}
        />
      ) : searching ? (
        <section aria-live="polite" className="space-y-2">
          <h2 className="text-sm font-semibold text-[var(--color-text-muted)]">
            {t("help.results", { count: results.length })}
          </h2>
          {results.length === 0 ? (
            <p className="text-sm text-[var(--color-text-muted)]">{t("help.noResults")}</p>
          ) : (
            <ul className="space-y-2">
              {results.map((v) => (
                <VideoCard key={v.id} video={v} showAudience={tabs.length > 1} />
              ))}
            </ul>
          )}
        </section>
      ) : (
        <>
          {tabs.length > 1 ? (
            <div role="tablist" aria-label={t("help.tabsLabel")} className="-mx-4 flex gap-2 overflow-x-auto px-4 pb-1 sm:mx-0 sm:flex-wrap sm:px-0">
              {tabs.map((a) => (
                <button
                  key={a}
                  type="button"
                  role="tab"
                  aria-selected={a === tab}
                  onClick={() => setChosen(a)}
                  className={cn(
                    "min-h-11 shrink-0 rounded-full border px-4 text-sm font-medium",
                    a === tab
                      ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
                      : "border-[var(--border)] bg-[var(--color-surface)] text-[var(--color-text)] hover:bg-[var(--color-primary-tint)]",
                  )}
                  data-testid={`help-tab-${a}`}
                >
                  {tabLabel(t, a, own)}
                </button>
              ))}
            </div>
          ) : null}

          {startHere.length > 0 ? (
            <section className="space-y-2" aria-labelledby="help-start-here">
              <h2 id="help-start-here" className="text-lg font-bold text-[var(--color-text)]">
                {t("help.startHere")}
              </h2>
              <ul className="grid gap-2 sm:grid-cols-2">
                {startHere.map((v) => (
                  <li key={v.id}>
                    <button
                      type="button"
                      onClick={() => useHelpPlayer.getState().open([{ video: v, start: 0 }])}
                      className="flex h-full min-h-14 w-full items-start gap-3 rounded-xl border border-[var(--color-primary-light)] bg-[var(--color-primary-tint)] p-3 text-start hover:border-[var(--color-primary)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)]"
                      data-testid={`help-start-${v.code}`}
                    >
                      <CirclePlay className="mt-0.5 h-6 w-6 shrink-0 text-[var(--color-primary)]" aria-hidden />
                      <span className="min-w-0 flex-1">
                        <span className="line-clamp-2 text-sm font-semibold text-[var(--accent-foreground)]">{videoTitle(v, lang)}</span>
                        <span className="mt-1 line-clamp-2 block text-xs text-[var(--color-text-muted)]">{videoSummary(v, lang)}</span>
                      </span>
                      {v.watched ? <Check className="h-4 w-4 shrink-0 text-[#2E7D32]" aria-label={t("help.watchedMark")} /> : null}
                      <span className="shrink-0 text-xs tabular-nums text-[var(--color-text-muted)]">{formatDuration(v.duration_seconds, lang)}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          ) : null}

          {groups.map((g) => (
            <section key={g.group} className="space-y-2" aria-labelledby={`help-group-${g.group}`}>
              <h2 id={`help-group-${g.group}`} className="text-base font-bold text-[var(--color-text)]">
                {i18n.exists(`help.groups.${g.group}`) ? t(`help.groups.${g.group}`) : t("help.groups.other")}
              </h2>
              <ul className="grid gap-2 lg:grid-cols-2">
                {g.items.map((v) => (
                  <VideoCard key={v.id} video={v} />
                ))}
              </ul>
            </section>
          ))}
        </>
      )}
    </PageShell>
  );
}
