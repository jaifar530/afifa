// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-066: «من شاهدت ماذا» on «إدارة فيديوهات الشرح». One row per person who
// teaches, supervises or runs the platform (the server never sends a طالبة):
// name, role, watched per set, "x من y", the date of her last video. A row
// opens her list. Fetched when the tab opens (Radix mounts a tab's content
// only while it is shown). On a phone each row stacks, so the page never
// scrolls sideways.

import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronLeft, ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "../../components/ui/Button";
import { Modal } from "../../components/ui/Modal";
import { useHelpVideoWatchers, videoTitle, type Watcher, type WatchVideo } from "../../data/helpVideos";
import { roleTranslationKey } from "../../lib/roleLabels";
import { summarizeWatcher, watchSets, type WatcherSummary } from "./helpWatchers";

function useDate() {
  const { i18n } = useTranslation();
  const locale = i18n.language.toLowerCase().startsWith("ar") ? "ar-OM" : "en-GB";
  return (iso: string) => new Date(iso).toLocaleDateString(locale, { day: "numeric", month: "short", year: "numeric" });
}

function PersonList({ person, summary, videos }: { person: Watcher; summary: WatcherSummary; videos: WatchVideo[] }) {
  const { t, i18n } = useTranslation();
  const date = useDate();
  const lang = i18n.language;
  const sets = watchSets(videos).filter((a) => summary.sets.some((s) => s.audience === a && s.hers && s.total > 0));
  return (
    <div className="space-y-4" data-testid="help-watcher-list">
      <p className="text-sm text-[var(--color-text-muted)]">
        {t(roleTranslationKey(person.role))} · {t("help.admin.watchers.totalOf", { watched: summary.watched, total: summary.total })}
      </p>
      {sets.map((audience) => (
        <section key={audience} className="space-y-1">
          <h3 className="text-sm font-semibold text-[var(--color-text)]">{t(`help.audience.${audience}`)}</h3>
          <ul className="divide-y divide-[var(--border)] rounded-lg border border-[var(--border)]">
            {summary.items
              .filter((i) => i.video.audience === audience)
              .map((i) => (
                <li key={i.video.id} className="flex flex-wrap items-center gap-x-3 gap-y-0.5 px-3 py-2 text-sm">
                  <code className="w-12 shrink-0 text-xs font-semibold" dir="ltr">
                    {i.video.code}
                  </code>
                  <span className="min-w-0 flex-1 basis-40">{videoTitle(i.video, lang)}</span>
                  {i.watchedAt ? (
                    <span className="inline-flex shrink-0 items-center gap-1 text-xs text-[#1B5E20]">
                      <Check className="h-3.5 w-3.5" aria-hidden />
                      {t("help.admin.watchers.watchedOn", { date: date(i.watchedAt) })}
                    </span>
                  ) : (
                    <span className="shrink-0 text-xs text-[var(--color-text-muted)]">{t("help.admin.watchers.notYet")}</span>
                  )}
                </li>
              ))}
          </ul>
        </section>
      ))}
      {summary.total === 0 ? <p className="text-sm text-[var(--color-text-muted)]">{t("help.admin.watchers.noVideos")}</p> : null}
    </div>
  );
}

export function WhoWatchedTab() {
  const { t, i18n } = useTranslation();
  const date = useDate();
  const { data, isLoading, isError, refetch, isFetching } = useHelpVideoWatchers();
  const [openId, setOpenId] = useState<string | null>(null);
  const videos = useMemo(() => data?.videos ?? [], [data]);
  const sets = useMemo(() => watchSets(videos), [videos]);
  const rows = useMemo(
    () => (data?.people ?? []).map((person) => ({ person, summary: summarizeWatcher(videos, person, sets) })),
    [data, videos, sets],
  );
  const opened = rows.find((r) => r.person.id === openId) ?? null;
  const Chevron = i18n.language.toLowerCase().startsWith("ar") ? ChevronLeft : ChevronRight;

  return (
    <div className="space-y-3">
      <p className="text-sm text-[var(--color-text-muted)]">{t("help.admin.watchers.hint")}</p>
      {isLoading ? (
        <p className="text-sm text-[var(--color-text-muted)]" role="status">
          {t("common.loading")}
        </p>
      ) : isError ? (
        <div role="alert" className="space-y-2 text-sm">
          <p className="text-red-700">{t("help.admin.watchers.loadError")}</p>
          <Button type="button" size="sm" variant="outline" onClick={() => void refetch()} disabled={isFetching}>
            {t("help.player.retry")}
          </Button>
        </div>
      ) : rows.length === 0 ? (
        <p className="text-sm text-[var(--color-text-muted)]" data-testid="help-watchers-empty">
          {t("help.admin.watchers.empty")}
        </p>
      ) : (
        <div className="rounded-xl border border-[var(--border)] bg-[var(--color-surface)]" data-testid="help-watchers">
          {/* Column heads: a computer only; on a phone each row says what it shows. */}
          <div
            className="hidden items-center gap-3 border-b border-[var(--border)] px-3 py-2 text-xs font-semibold text-[var(--color-text-muted)] md:grid"
            style={{ gridTemplateColumns: `minmax(10rem,2fr) 8rem repeat(${sets.length}, minmax(4.5rem,1fr)) 5.5rem 7rem 1rem` }}
            aria-hidden
          >
            <span>{t("help.admin.watchers.name")}</span>
            <span>{t("help.admin.watchers.role")}</span>
            {sets.map((a) => (
              <span key={a} className="text-center">
                {t(`help.audience.${a}`)}
              </span>
            ))}
            <span className="text-center">{t("help.admin.watchers.total")}</span>
            <span>{t("help.admin.watchers.last")}</span>
            <span />
          </div>
          <ul className="divide-y divide-[var(--border)]">
            {rows.map(({ person, summary }) => (
              <li key={person.id}>
                <button
                  type="button"
                  onClick={() => setOpenId(person.id)}
                  className="flex w-full flex-wrap items-center gap-x-3 gap-y-1.5 px-3 py-2.5 text-start text-sm hover:bg-[var(--color-primary-tint)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-[var(--ring)] md:grid"
                  style={{ gridTemplateColumns: `minmax(10rem,2fr) 8rem repeat(${sets.length}, minmax(4.5rem,1fr)) 5.5rem 7rem 1rem` }}
                  data-testid={`help-watcher-${person.id}`}
                >
                  <span className="min-w-0 flex-1 basis-40 truncate font-medium text-[var(--color-text)]">{person.name}</span>
                  <span className="shrink-0 text-xs text-[var(--color-text-muted)] md:text-sm">{t(roleTranslationKey(person.role))}</span>
                  <span className="flex basis-full flex-wrap gap-1.5 md:contents">
                    {summary.sets.map((s) => (
                      <span
                        key={s.audience}
                        className={cn(
                          "inline-flex items-center gap-1 rounded-full bg-[var(--color-bg)] px-2 py-0.5 text-xs tabular-nums md:justify-center md:bg-transparent md:px-0 md:text-sm",
                          !s.hers && "text-[var(--color-text-muted)]",
                          !s.hers && "max-md:hidden",
                        )}
                        title={s.hers ? undefined : t("help.admin.watchers.notHers")}
                      >
                        <span className="md:sr-only">{t(`help.audience.${s.audience}`)}</span>
                        {s.hers ? (
                          <span dir="ltr">
                            {s.watched}/{s.total}
                          </span>
                        ) : (
                          <span aria-label={t("help.admin.watchers.notHers")}>—</span>
                        )}
                      </span>
                    ))}
                  </span>
                  <span className="shrink-0 font-semibold tabular-nums md:text-center">
                    {t("help.admin.watchers.totalOf", { watched: summary.watched, total: summary.total })}
                  </span>
                  <span className="shrink-0 text-xs text-[var(--color-text-muted)] md:text-sm">
                    <span className="md:sr-only">{t("help.admin.watchers.last")}: </span>
                    {summary.last ? date(summary.last) : t("help.admin.watchers.never")}
                  </span>
                  <Chevron className="ms-auto h-4 w-4 shrink-0 text-[var(--color-text-muted)] md:ms-0" aria-hidden />
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      <Modal
        open={opened !== null}
        title={opened ? t("help.admin.watchers.personTitle", { name: opened.person.name }) : ""}
        onClose={() => setOpenId(null)}
        contentClassName="max-w-2xl sm:max-w-2xl"
      >
        {opened ? <PersonList person={opened.person} summary={opened.summary} videos={videos} /> : null}
      </Modal>
    </div>
  );
}
