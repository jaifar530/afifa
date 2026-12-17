// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: «الإشعارات», the in-app list (study section 7, decision 5).
// Title reminders, attendance not yet confirmed, and the مشرفة's notices.
// Opening an entry marks it read and goes where it points.
// AF-049 WZ4: «حان وقت إعداد مقرر العام القادم» opens the set-up wizard.

import { useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  AlarmClock,
  Award,
  BadgeCheck,
  BellOff,
  BookOpenCheck,
  CalendarClock,
  ClipboardCheck,
  ClipboardList,
  Mail,
  MapPin,
  PenLine,
  RefreshCw,
  ShieldAlert,
  UserRoundSearch,
  UserRoundX,
  UsersRound,
} from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { EmptyState } from "../../components/ui/EmptyState";
import { Button } from "../../components/ui/Button";
import { cn } from "@/lib/utils";
import { entryActions, entryLink, entrySessions, useInbox, useMarkAllRead, useMarkRead, type InboxEntry } from "../../data/inbox";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import { formatAgeSince, formatDayTime } from "../../components/attendance/format";
import { sheetLabel } from "../../components/attendance/AttendanceSheetPanel";
import { intlLocaleForAppLanguage } from "../../lib/intlLocale";
import { kindLabel } from "../../lib/certificateFormat";
import { courseDay, courseTitle } from "../../data/courses";
import { useLocaleDate } from "../../hooks/useLocaleDate";

const ICONS = {
  title_reminder: PenLine,
  attendance_due: ClipboardCheck,
  attendance_notice: UserRoundSearch,
  change_request: CalendarClock,
  change_request_decided: CalendarClock,
  series_seat: UsersRound,
  place_changed: MapPin,
  session_reminder_a: AlarmClock,
  session_reminder_b: AlarmClock,
  reminder_forecast: Mail,
  email_month_80: Mail,
  google_grants: ShieldAlert,
  meet_space_replaced: RefreshCw,
  meet_attendance_auto_confirmed: ClipboardCheck,
  meet_attendance_left: ClipboardList,
  meet_attendance_unregistered: UserRoundX,
  // AF-047: a certificate was handed over to her.
  certificate_released: Award,
  series_pending_approval: BadgeCheck,
  series_approval_decided: BadgeCheck,
  // AF-049 WZ4: time to set up next year's مقرر.
  course_next_year: BookOpenCheck,
} as const;

const num = (v: unknown): number => (typeof v === "number" ? v : 0);

/** AF-036: the time of a حلقة in its own zone, «الساعة 7:30 م». */
function timeIn(iso: string, tz: string | undefined, lang: string): string {
  try {
    return new Intl.DateTimeFormat(intlLocaleForAppLanguage(lang), {
      hour: "numeric",
      minute: "2-digit",
      ...(tz ? { timeZone: tz } : {}),
    }).format(new Date(iso));
  } catch {
    return "";
  }
}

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

/**
 * W3 (B2's `meet_space_replaced`): Google lost her room and Afifa made another
 * (the Afifa link is unchanged), or she is the series' new أميرة and a room was
 * made for her, or not (she connects Google first). Never a Meet address.
 */
function ReplacedEntry({ entry, lang }: { entry: InboxEntry; lang: string }) {
  const { t } = useTranslation();
  const p = entry.payload;
  const room = str(p.room_name);
  const head =
    p.reason === "teacher_changed"
      ? p.made === true
        ? "inbox.kinds.meet_space_teacher_made"
        : "inbox.kinds.meet_space_teacher_not_made"
      : p.reason === "no_permission"
        ? "inbox.kinds.meet_space_no_permission"
        : "inbox.kinds.meet_space_lost";
  const at = str(p.scheduled_at);
  return (
    <>
      <p className="font-medium">{t(head, { room })}</p>
      {p.scope === "session" && at ? (
        <p className="mt-1 text-sm text-[var(--color-text-muted)]">
          {t("inbox.kinds.meet_space_for_session", { when: formatDayTime(at, str(p.timezone) || "Asia/Muscat", lang) })}
        </p>
      ) : null}
    </>
  );
}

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
    // AF-036 (plan 13.3): the same title as the e-mail; the حلقة below it.
    case "session_reminder_a":
    case "session_reminder_b": {
      const p = entry.payload;
      const at = str(p.scheduled_at);
      const time = at ? timeIn(at, str(p.timezone) || undefined, lang) : "";
      const minutes = num(p.minutes);
      const head =
        entry.kind === "session_reminder_a"
          ? time
            ? t("inbox.kinds.session_reminder_a_time", { time })
            : t("inbox.kinds.session_reminder_a")
          : minutes > 0
            ? t("inbox.kinds.session_reminder_b_minutes", { count: minutes })
            : t("inbox.kinds.session_reminder_b");
      return (
        <>
          <p className="font-medium">{head}</p>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">
            <bdi>{str(p.room_name)}</bdi>
            {p.title || typeof p.sequence_no === "number" ? (
              <>
                {" "}
                · <bdi>{sheetLabel(t, (p.title as string | null) ?? null, (p.sequence_no as number | null) ?? null)}</bdi>
              </>
            ) : null}
          </p>
        </>
      );
    }
    case "reminder_forecast":
      return (
        <>
          <p className="font-medium">{t("inbox.kinds.reminder_forecast")}</p>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">
            {t("inbox.kinds.reminder_forecast_detail", { needed: num(entry.payload.total), budget: num(entry.payload.allowance) })}
          </p>
        </>
      );
    case "email_month_80":
      return (
        <>
          <p className="font-medium">{t("inbox.kinds.email_month_80")}</p>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">
            {t("inbox.kinds.email_month_80_detail", { sent: num(entry.payload.sent), budget: num(entry.payload.budget) })}
          </p>
        </>
      );
    case "google_grants": {
      const p = entry.payload;
      const n = num(p.count) || num(p.threshold);
      const cap = num(p.cap) || 100;
      return (
        <p className="font-medium">
          {t(p.guard === true ? "inbox.kinds.google_grants_guard" : "inbox.kinds.google_grants", { n, cap })}
        </p>
      );
    }
    case "meet_space_replaced":
      return <ReplacedEntry entry={entry} lang={lang} />;
    // W3 (B3): the payloads carry ids and counts only (no series name or time).
    case "meet_attendance_auto_confirmed":
      return (
        <p className="font-medium">
          {t("att.meet.autoConfirmedNote", { present: num(entry.payload.present), absent: num(entry.payload.absent) })}
        </p>
      );
    case "meet_attendance_left":
      return <p className="font-medium">{t("att.meet.reminderLeft", { count: num(entry.payload.left) })}</p>;
    case "meet_attendance_unregistered":
      return <p className="font-medium">{t("att.meet.notRegisteredNote")}</p>;
    // AF-047: `{certificate_id, kind, template_name}`; the title is the template's name, else the kind.
    case "certificate_released": {
      const p = entry.payload;
      const title =
        typeof p.template_name === "string" && p.template_name.trim()
          ? p.template_name
          : kindLabel(t, typeof p.kind === "string" ? p.kind : undefined);
      return <p className="font-medium">{t("inbox.kinds.certificate_released", { title })}</p>;
    }
    // AF-046: series waiting for her approval in a مقرر (one line per مقرر).
    case "series_pending_approval": {
      const p = entry.payload;
      return (
        <>
          <p className="font-medium break-words">{t("inbox.kinds.series_pending_approval", { course: str(p.course_name) })}</p>
          <p className="mt-1 break-words text-sm text-[var(--color-text-muted)]">
            {t("inbox.kinds.series_pending_approval_detail", {
              n: num(p.count),
              room: str(p.room_name),
              teacher: str(p.teacher_name),
            })}
          </p>
        </>
      );
    }
    // AF-046: her series approved or returned (with the reason).
    case "series_approval_decided": {
      const p = entry.payload;
      const returned = p.decision === "returned";
      return (
        <>
          <p className="font-medium break-words">
            {t(returned ? "inbox.kinds.series_approval_returned" : "inbox.kinds.series_approval_approved", {
              room: str(p.room_name),
              course: str(p.course_name),
            })}
          </p>
          {returned && str(p.note) ? (
            <p className="mt-1 break-words text-sm text-[var(--color-text-muted)]">
              {t("courses.approval.note", { note: str(p.note) })}
            </p>
          ) : null}
        </>
      );
    }
    case "course_next_year":
      return <CourseNextYearEntry entry={entry} lang={lang} />;
    default:
      return <p className="font-medium">{t("inbox.kinds.other")}</p>;
  }
}

/**
 * AF-049 WZ4: «حان وقت إعداد مقرر العام القادم», then «ينتهي مقرر سورة الملك
 * (1448) في 5 يوليو 2027.» from `{course_name, surah, academic_year,
 * teaching_ends_on}` (the detail only when all three are there).
 */
function CourseNextYearEntry({ entry, lang }: { entry: InboxEntry; lang: string }) {
  const { t } = useTranslation();
  const { medium } = useLocaleDate();
  const p = entry.payload;
  const name = str(p.course_name);
  const year = str(p.academic_year);
  const ends = /^\d{4}-\d{2}-\d{2}$/.test(str(p.teaching_ends_on)) ? str(p.teaching_ends_on) : "";
  const course = name ? courseTitle(t, { name_ar: name, surah: typeof p.surah === "number" ? p.surah : null }, lang) : "";
  return (
    <>
      <p className="font-medium">{t("inbox.kinds.course_next_year")}</p>
      {course && year && ends ? (
        <p className="mt-1 break-words text-sm text-[var(--color-text-muted)]">
          {t("inbox.kinds.course_next_year_detail", { course, year, date: medium(courseDay(ends)) })}
        </p>
      ) : null}
    </>
  );
}

export function NotificationsPage() {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const navigate = useNavigate();
  const inbox = useInbox();
  const markRead = useMarkRead();
  const markAll = useMarkAllRead();
  const user = useAuthStore((s) => s.user);
  const mayEditSeries = can(user, "room_edit");
  const items = inbox.data?.items ?? [];
  const unread = inbox.data?.unread ?? 0;

  const open = (e: InboxEntry, to: string = entryLink(e)) => {
    if (!e.read_at) markRead.mutate(e.id);
    void navigate(to);
  };

  return (
    <PageShell
      helpScreen="notifications"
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
              const actions = entryActions(e, mayEditSeries);
              return (
                <li key={e.id} className={cn(!e.read_at && "bg-primary/5")}>
                  <button
                    type="button"
                    onClick={() => open(e)}
                    data-testid={`inbox-entry-${e.id}`}
                    data-unread={e.read_at ? undefined : "true"}
                    className="flex w-full items-start gap-3 p-3 text-start hover:bg-muted/50"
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
                  {actions.length > 0 ? (
                    <div className="flex flex-wrap gap-2 px-3 pb-3 ps-11" data-testid={`inbox-actions-${e.id}`}>
                      {actions.map((a) => (
                        <Button
                          key={a.key}
                          type="button"
                          variant="outline"
                          size="sm"
                          className="min-h-10"
                          data-testid={`inbox-action-${a.key}-${e.id}`}
                          onClick={() => open(e, a.to)}
                        >
                          {t(a.label)}
                        </Button>
                      ))}
                    </div>
                  ) : null}
                </li>
              );
            })}
          </ul>
        )}
      </PageCard>
    </PageShell>
  );
}
