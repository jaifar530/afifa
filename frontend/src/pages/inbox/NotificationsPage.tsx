// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: «الإشعارات», the in-app list (study section 7, decision 5).
// Title reminders, attendance not yet confirmed, and the مشرفة's notices.
// Opening an entry marks it read and goes where it points.

import { useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { BellOff, CalendarClock, ClipboardCheck, MapPin, PenLine, UserRoundSearch, UsersRound } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { EmptyState } from "../../components/ui/EmptyState";
import { Button } from "../../components/ui/Button";
import { cn } from "@/lib/utils";
import { entryLink, entrySessions, useInbox, useMarkAllRead, useMarkRead, type InboxEntry } from "../../data/inbox";
import { formatAgeSince, formatDayTime } from "../../components/attendance/format";
import { sheetLabel } from "../../components/attendance/AttendanceSheetPanel";

const ICONS = {
  title_reminder: PenLine,
  attendance_due: ClipboardCheck,
  attendance_notice: UserRoundSearch,
  change_request: CalendarClock,
  change_request_decided: CalendarClock,
  series_seat: UsersRound,
  place_changed: MapPin,
} as const;

/** AF-024 phase E: «تطلب … تغيير موعد / إلغاء …» and «قُبل / رُفض طلبك». */
function ChangeRequestEntry({ entry, lang }: { entry: InboxEntry; lang: string }) {
  const { t } = useTranslation();
  const p = entry.payload as {
    room_name?: string;
    teacher_name?: string;
    scope?: string;
    kind?: string;
    status?: string;
    title?: string | null;
    sequence_no?: number | null;
    original_at?: string | null;
    timezone?: string;
  };
  const what = p.scope === "series" ? "series" : p.kind === "cancel" ? "cancel" : "time";
  const head =
    entry.kind === "change_request"
      ? t(`inbox.kinds.change_request_${what}`, { teacher: p.teacher_name ?? "" })
      : p.status === "approved"
        ? t("inbox.kinds.change_request_approved")
        : p.status === "expired"
          ? t("inbox.kinds.change_request_expired")
          : t("inbox.kinds.change_request_rejected");
  return (
    <>
      <p className="font-medium">{head}</p>
      <p className="mt-1 text-sm text-[var(--color-text-muted)]">
        <bdi>{p.room_name ?? ""}</bdi>
        {p.scope === "series" ? null : (
          <>
            {" "}
            · <bdi>{sheetLabel(t, p.title ?? null, p.sequence_no ?? null)}</bdi>
            {p.original_at && p.timezone ? <> · {formatDayTime(p.original_at, p.timezone, lang)}</> : null}
          </>
        )}
      </p>
    </>
  );
}

const str = (v: unknown): string => (typeof v === "string" ? v : "");

function EntryText({ entry, lang }: { entry: InboxEntry; lang: string }) {
  const { t } = useTranslation();
  const sessions = entrySessions(entry);
  const first = sessions[0];
  switch (entry.kind) {
    case "change_request":
    case "change_request_decided":
      return <ChangeRequestEntry entry={entry} lang={lang} />;
    case "title_reminder":
      return (
        <>
          <p className="font-medium">{t("inbox.kinds.title_reminder", { count: sessions.length })}</p>
          <ul className="mt-1 space-y-0.5 text-sm text-[var(--color-text-muted)]">
            {sessions.map((s) => (
              <li key={s.session_id}>
                <bdi>{s.room_name}</bdi> · <bdi>{sheetLabel(t, null, s.sequence_no)}</bdi> ·{" "}
                {formatDayTime(s.scheduled_at, s.timezone, lang)}
              </li>
            ))}
          </ul>
        </>
      );
    case "attendance_due":
    case "attendance_notice":
      return first ? (
        <>
          <p className="font-medium">
            {entry.kind === "attendance_due"
              ? t("inbox.kinds.attendance_due")
              : t("inbox.kinds.attendance_notice", { teacher: first.teacher_name ?? "" })}
          </p>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">
            <bdi>{first.room_name}</bdi> · <bdi>{sheetLabel(t, first.title, first.sequence_no)}</bdi> ·{" "}
            {formatDayTime(first.scheduled_at, first.timezone, lang)}
          </p>
        </>
      ) : null;
    // Fix pass 1 (finding 2): the seat mail and the place mail are throttled;
    // this entry is always written and carries the latest change.
    case "series_seat": {
      const p = entry.payload;
      const change = p.change === "switched" ? "switched" : "subscribed";
      return (
        <>
          <p className="font-medium">{t(`inbox.kinds.series_seat_${change}`, { room: str(p.room_name) })}</p>
          {str(p.teacher_name) ? (
            <p className="mt-1 text-sm text-[var(--color-text-muted)]">
              <bdi>{str(p.teacher_name)}</bdi>
            </p>
          ) : null}
        </>
      );
    }
    case "place_changed": {
      const p = entry.payload;
      const one = p.scope === "one";
      return (
        <>
          <p className="font-medium">
            {t(one ? "inbox.kinds.place_changed_one" : "inbox.kinds.place_changed_all", {
              room: str(p.room_name),
              place: str(p.place_name),
            })}
          </p>
          {one && str(p.scheduled_at) ? (
            <p className="mt-1 text-sm text-[var(--color-text-muted)]">
              <bdi>{sheetLabel(t, str(p.title) || null, typeof p.sequence_no === "number" ? p.sequence_no : null)}</bdi> ·{" "}
              {formatDayTime(str(p.scheduled_at), str(p.timezone) || "Asia/Muscat", lang)}
            </p>
          ) : null}
        </>
      );
    }
    default:
      return <p className="font-medium">{t("inbox.kinds.other")}</p>;
  }
}

export function NotificationsPage() {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const navigate = useNavigate();
  const inbox = useInbox();
  const markRead = useMarkRead();
  const markAll = useMarkAllRead();
  const items = inbox.data?.items ?? [];
  const unread = inbox.data?.unread ?? 0;

  const open = (e: InboxEntry) => {
    if (!e.read_at) markRead.mutate(e.id);
    void navigate(entryLink(e));
  };

  return (
    <PageShell
      title={t("inbox.title")}
      description={t("inbox.subtitle")}
      actions={
        unread > 0 ? (
          <Button type="button" variant="outline" size="sm" disabled={markAll.isPending} onClick={() => markAll.mutate()}>
            {t("inbox.markAllRead")}
          </Button>
        ) : undefined
      }
    >
      <PageCard padding="sm">
        {inbox.isPending ? (
          <p className="p-3 text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
        ) : inbox.isError ? (
          <p role="alert" className="p-3 text-sm text-red-700">
            {t("inbox.loadError")}
          </p>
        ) : items.length === 0 ? (
          <EmptyState
            className="border-0 bg-transparent py-10"
            icon={<BellOff className="h-10 w-10" />}
            title={t("inbox.empty")}
          />
        ) : (
          <ul className="divide-y divide-border" data-testid="inbox-list">
            {items.map((e) => {
              const Icon = ICONS[e.kind as keyof typeof ICONS] ?? ClipboardCheck;
              return (
                <li key={e.id}>
                  <button
                    type="button"
                    onClick={() => open(e)}
                    data-testid={`inbox-entry-${e.id}`}
                    data-unread={e.read_at ? undefined : "true"}
                    className={cn(
                      "flex w-full items-start gap-3 p-3 text-start hover:bg-muted/50",
                      !e.read_at && "bg-primary/5",
                    )}
                  >
                    <Icon className="mt-1 size-5 shrink-0 text-[var(--color-text-muted)]" aria-hidden />
                    <span className="min-w-0 flex-1">
                      <EntryText entry={e} lang={lang} />
                      <span className="mt-1 block text-xs text-[var(--color-text-muted)]">
                        {formatAgeSince(e.created_at, lang)}
                        {!e.read_at ? <> · {t("inbox.unread")}</> : null}
                      </span>
                    </span>
                    {!e.read_at ? <span className="mt-2 size-2 shrink-0 rounded-full bg-primary" aria-hidden /> : null}
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </PageCard>
    </PageShell>
  );
}
