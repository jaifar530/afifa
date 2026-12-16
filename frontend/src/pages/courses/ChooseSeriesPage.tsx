// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase C: «اختاري حلقتك» (study R11, R15-R17, R20, D12-D16, D22, D23).
// Every confirmed series of the current مقرر, for every signed-in student:
// the أميرة, weekday and time (with the zone's city, and her own time when her
// zone differs), online or the place and institution, seats left. Filters run
// on the server. Her series is pinned at the top; while registration is open
// the other rows offer «الانتقال إلى هذه السلسلة» (or «تأكيد الاشتراك» when she
// has none), each behind a confirmation. Before the window the list is
// read-only with the opening date; after it only her series is shown. A full
// series is greyed «مكتملة» (D14). Built for 390 px, RTL first.

import { useEffect, useMemo, useState } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { CalendarClock, MapPin, Monitor, Search, Users } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/EmptyState";
import { Modal } from "../../components/ui/Modal";
import { WEEKDAY_KEYS, WEEKDAY_ORDER } from "../../data/courses";
import {
  EMPTY_FILTERS,
  hasFilters,
  seatErrorKey,
  useLeaveSeries,
  useSeriesChoice,
  useSubscribeSeries,
  useSwitchSeries,
  type ChoiceFilters,
  type ChoiceSeries,
  type SeriesChoice,
  type TimeBand,
} from "../../data/seriesChoice";
import { formatSessionTime } from "../../lib/sessionTime";
import { seriesSlotText } from "../../lib/seriesSlot";
import { useAuthStore } from "../../stores/authStore";
import { CopyJoinLinkButton } from "../../components/join/JoinLinkCard";
import { joinUrl } from "../../lib/joinLink";

type Pending = { kind: "subscribe" | "switch" | "leave"; row: ChoiceSeries };

function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const id = window.setTimeout(() => setV(value), ms);
    return () => window.clearTimeout(id);
  }, [value, ms]);
  return v;
}

export function ChooseSeriesPage() {
  const { t, i18n } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const locale = i18n.language || "ar";
  const [filters, setFilters] = useState<ChoiceFilters>(EMPTY_FILTERS);
  const [timeMode, setTimeMode] = useState<"" | TimeBand | "range">("");
  const debouncedQ = useDebounced(filters.q, 300);
  const sent = useMemo(() => ({ ...filters, q: debouncedQ }), [filters, debouncedQ]);
  const choice = useSeriesChoice(sent);
  const data = choice.data;
  const [pending, setPending] = useState<Pending | null>(null);
  const [notice, setNotice] = useState<{ ok: boolean; text: string } | null>(null);

  const onError = (message: string, err: unknown) => {
    const key = seatErrorKey(err);
    setNotice({ ok: false, text: key ? t(key) : message });
    setPending(null);
  };
  const done = (key: string) => () => {
    setNotice({ ok: true, text: t(key) });
    setPending(null);
  };
  const subscribe = useSubscribeSeries(done("courses.choose.done.subscribed"), onError);
  const switchTo = useSwitchSeries(done("courses.choose.done.switched"), onError);
  const leave = useLeaveSeries(done("courses.choose.done.left"), onError);
  const busy = subscribe.isPending || switchTo.isPending || leave.isPending;

  const confirm = () => {
    if (!pending) return;
    setNotice(null);
    if (pending.kind === "subscribe") subscribe.mutate(pending.row.id);
    else if (pending.kind === "switch") switchTo.mutate(pending.row.id);
    else leave.mutate(pending.row.id);
  };

  const setTime = (v: string) => {
    const mode = v as "" | TimeBand | "range";
    setTimeMode(mode);
    setFilters((f) => ({
      ...f,
      band: mode === "morning" || mode === "afternoon" || mode === "evening" ? mode : "",
      from: mode === "range" ? f.from : "",
      to: mode === "range" ? f.to : "",
    }));
  };

  const toggleDay = (d: number) =>
    setFilters((f) => ({ ...f, days: f.days.includes(d) ? f.days.filter((x) => x !== d) : [...f.days, d] }));

  return (
    <PageShell
      helpScreen="choose-series" title={t("courses.choose.title")} description={t("courses.choose.description")}>
      {choice.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : choice.isError || !data ? (
        <p className="text-sm text-red-600" role="alert">
          {t("courses.loadError")}
        </p>
      ) : !data.course ? (
        <EmptyState title={t("courses.choose.noCourse")} description={t("courses.choose.noCourseHint")} />
      ) : (
        <>
          <WindowCard data={data} userTz={user?.timezone} locale={locale} />

          {notice ? (
            <p
              role={notice.ok ? "status" : "alert"}
              data-testid="choose-notice"
              className={`rounded-xl p-3 text-sm ${notice.ok ? "bg-emerald-50 text-emerald-900" : "bg-red-50 text-red-800"}`}
            >
              {notice.text}
            </p>
          ) : null}

          {data.university_email_required ? (
            <p className="rounded-xl bg-amber-50 p-3 text-sm text-amber-900" role="note" data-testid="email-required">
              {t("courses.choose.emailRequired")}{" "}
              <Link to="/profile/university-email" className="font-semibold underline">
                {t("courses.choose.emailRequiredLink")}
              </Link>
            </p>
          ) : null}

          {data.institution_required ? (
            <p className="rounded-xl bg-amber-50 p-3 text-sm text-amber-900" role="note" data-testid="institution-required">
              {t("courses.choose.institutionRequired")}{" "}
              <Link to="/profile" className="font-semibold underline">
                {t("courses.choose.institutionRequiredLink")}
              </Link>
            </p>
          ) : null}

          {data.mine ? (
            <section aria-labelledby="my-series-title" data-testid="my-series">
              <h2 id="my-series-title" className="mb-2 text-base font-semibold text-[var(--color-text)]">
                {t("courses.choose.mine")}
              </h2>
              <SeriesRow
                row={data.mine}
                mine
                status={data.my_status}
                userTz={user?.timezone}
                locale={locale}
                action={
                  <div className="flex flex-wrap gap-2">
                    <Button asChild variant="secondary" size="sm">
                      <Link to={`/rooms/${data.mine.id}`}>{t("courses.choose.open")}</Link>
                    </Button>
                    {/* AF-030 (D6): her series' join link, once her seat is approved. */}
                    {data.mine.join_code && data.my_status === "approved" ? (
                      <CopyJoinLinkButton
                        url={joinUrl(data.mine.join_code)}
                        label={t("joinLink.copyStudent")}
                      />
                    ) : null}
                    {data.can_leave ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        disabled={busy}
                        onClick={() => data.mine && setPending({ kind: "leave", row: data.mine })}
                      >
                        {t("courses.choose.leave")}
                      </Button>
                    ) : null}
                  </div>
                }
              />
            </section>
          ) : null}

          {data.window === "closed" ? (
            data.mine ? null : (
              <EmptyState
                title={t("courses.choose.closedNoSeries")}
                description={t("courses.choose.closedNoSeriesHint")}
              />
            )
          ) : (
            <section aria-labelledby="all-series-title" className="space-y-3">
              <h2 id="all-series-title" className="text-base font-semibold text-[var(--color-text)]">
                {data.mine ? t("courses.choose.others") : t("courses.choose.all")}
              </h2>

              <PageCard className="space-y-3" data-testid="choose-filters">
                <fieldset className="min-w-0">
                  <legend className="mb-1 text-sm font-medium text-[var(--color-text)]">
                    {t("courses.choose.filters.days")}
                  </legend>
                  <div className="flex flex-wrap gap-1.5">
                    {WEEKDAY_ORDER.map((d) => {
                      const on = filters.days.includes(d);
                      return (
                        <button
                          key={d}
                          type="button"
                          aria-pressed={on}
                          onClick={() => toggleDay(d)}
                          className={`rounded-full border px-3 py-1 text-sm ${
                            on
                              ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
                              : "border-gray-200 bg-white text-[var(--color-text)]"
                          }`}
                        >
                          {t(WEEKDAY_KEYS[d])}
                        </button>
                      );
                    })}
                  </div>
                </fieldset>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <label className="block min-w-0 text-sm">
                    <span className="mb-1 block font-medium">{t("courses.choose.filters.time")}</span>
                    <select
                      className="w-full rounded-lg border border-gray-200 bg-white px-3 py-2"
                      value={timeMode}
                      onChange={(e) => setTime(e.target.value)}
                      data-testid="filter-time"
                    >
                      <option value="">{t("courses.choose.filters.any")}</option>
                      <option value="morning">{t("courses.choose.filters.morning")}</option>
                      <option value="afternoon">{t("courses.choose.filters.afternoon")}</option>
                      <option value="evening">{t("courses.choose.filters.evening")}</option>
                      <option value="range">{t("courses.choose.filters.range")}</option>
                    </select>
                  </label>
                  {timeMode === "range" ? (
                    <div className="grid min-w-0 grid-cols-2 gap-2">
                      <label className="block min-w-0 text-sm">
                        <span className="mb-1 block font-medium">{t("courses.choose.filters.from")}</span>
                        <input
                          type="time"
                          dir="ltr"
                          className="w-full min-w-0 rounded-lg border border-gray-200 bg-white px-2 py-2"
                          value={filters.from}
                          onChange={(e) => setFilters((f) => ({ ...f, from: e.target.value }))}
                          data-testid="filter-from"
                        />
                      </label>
                      <label className="block min-w-0 text-sm">
                        <span className="mb-1 block font-medium">{t("courses.choose.filters.to")}</span>
                        <input
                          type="time"
                          dir="ltr"
                          className="w-full min-w-0 rounded-lg border border-gray-200 bg-white px-2 py-2"
                          value={filters.to}
                          onChange={(e) => setFilters((f) => ({ ...f, to: e.target.value }))}
                          data-testid="filter-to"
                        />
                      </label>
                    </div>
                  ) : null}
                  <label className="block min-w-0 text-sm">
                    <span className="mb-1 block font-medium">{t("courses.choose.filters.mode")}</span>
                    <select
                      className="w-full rounded-lg border border-gray-200 bg-white px-3 py-2"
                      value={filters.mode}
                      onChange={(e) => setFilters((f) => ({ ...f, mode: e.target.value as ChoiceFilters["mode"] }))}
                      data-testid="filter-mode"
                    >
                      <option value="">{t("courses.choose.filters.any")}</option>
                      <option value="online">{t("courses.choose.online")}</option>
                      <option value="in_person">{t("courses.choose.inPerson")}</option>
                    </select>
                  </label>
                  {data.institutions.length > 0 ? (
                    <label className="block min-w-0 text-sm">
                      <span className="mb-1 block font-medium">{t("courses.choose.filters.institution")}</span>
                      <select
                        className="w-full rounded-lg border border-gray-200 bg-white px-3 py-2"
                        value={filters.institution}
                        onChange={(e) => setFilters((f) => ({ ...f, institution: e.target.value }))}
                        data-testid="filter-institution"
                      >
                        <option value="">{t("courses.choose.filters.any")}</option>
                        {data.institutions.map((i) => (
                          <option key={i.code} value={i.code}>
                            {locale.startsWith("ar") ? i.name_ar : i.name_en || i.name_ar}
                          </option>
                        ))}
                      </select>
                    </label>
                  ) : null}
                  <label className="block min-w-0 text-sm">
                    <span className="mb-1 block font-medium">{t("courses.choose.filters.teacher")}</span>
                    <span className="relative block">
                      <Search
                        className="pointer-events-none absolute start-2 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-text-muted)]"
                        aria-hidden
                      />
                      <input
                        type="search"
                        className="w-full rounded-lg border border-gray-200 bg-white py-2 ps-8 pe-3"
                        value={filters.q}
                        placeholder={t("courses.choose.filters.teacherPlaceholder")}
                        onChange={(e) => setFilters((f) => ({ ...f, q: e.target.value }))}
                        data-testid="filter-q"
                      />
                    </span>
                  </label>
                </div>
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <label className="inline-flex items-center gap-2 text-sm">
                    <input
                      type="checkbox"
                      checked={filters.hideFull}
                      onChange={(e) => setFilters((f) => ({ ...f, hideFull: e.target.checked }))}
                      data-testid="filter-hide-full"
                    />
                    {t("courses.choose.filters.hideFull")}
                  </label>
                  {hasFilters(filters) ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      onClick={() => {
                        setFilters(EMPTY_FILTERS);
                        setTimeMode("");
                      }}
                    >
                      {t("courses.choose.filters.clear")}
                    </Button>
                  ) : null}
                </div>
              </PageCard>

              <p className="text-sm text-[var(--color-text-muted)]" aria-live="polite" data-testid="choose-count">
                {t("courses.choose.count", { shown: data.series.length, total: data.total })}
              </p>

              {data.series.length === 0 ? (
                <EmptyState
                  title={data.total === 0 ? t("courses.choose.noSeries") : t("courses.choose.noMatch")}
                  description={data.total === 0 ? t("courses.choose.noSeriesHint") : t("courses.choose.noMatchHint")}
                />
              ) : (
                <ul className="grid grid-cols-1 gap-3 lg:grid-cols-2" data-testid="choose-list">
                  {data.series.map((row) => (
                    <li key={row.id} className="min-w-0">
                      <SeriesRow
                        row={row}
                        userTz={user?.timezone}
                        locale={locale}
                        action={
                          row.full ? null : data.can_subscribe ? (
                            <Button
                              type="button"
                              size="sm"
                              disabled={busy}
                              onClick={() => setPending({ kind: "subscribe", row })}
                            >
                              {t("courses.choose.subscribe")}
                            </Button>
                          ) : data.can_switch ? (
                            <Button
                              type="button"
                              size="sm"
                              variant="secondary"
                              disabled={busy}
                              onClick={() => setPending({ kind: "switch", row })}
                            >
                              {t("courses.choose.switch")}
                            </Button>
                          ) : null
                        }
                      />
                    </li>
                  ))}
                </ul>
              )}
            </section>
          )}

          <Modal
            open={!!pending}
            title={
              pending?.kind === "subscribe"
                ? t("courses.choose.confirm.subscribeTitle")
                : pending?.kind === "switch"
                  ? t("courses.choose.confirm.switchTitle")
                  : t("courses.choose.confirm.leaveTitle")
            }
            onClose={() => (busy ? undefined : setPending(null))}
          >
            {pending ? (
              <div className="space-y-4" data-testid="choose-confirm">
                <p className="text-sm text-[var(--color-text)]">
                  {pending.kind === "subscribe"
                    ? t("courses.choose.confirm.subscribeBody", {
                        series: pending.row.name,
                        teacher: pending.row.teacher_name,
                      })
                    : pending.kind === "switch"
                      ? t("courses.choose.confirm.switchBody", {
                          from: data.mine?.name ?? "",
                          series: pending.row.name,
                          teacher: pending.row.teacher_name,
                        })
                      : t("courses.choose.confirm.leaveBody", { series: pending.row.name })}
                </p>
                <div className="flex flex-wrap justify-end gap-2">
                  <Button type="button" variant="ghost" disabled={busy} onClick={() => setPending(null)}>
                    {t("common.cancel")}
                  </Button>
                  <Button
                    type="button"
                    variant={pending.kind === "leave" ? "danger" : "primary"}
                    disabled={busy}
                    onClick={confirm}
                    data-testid="choose-confirm-yes"
                  >
                    {pending.kind === "subscribe"
                      ? t("courses.choose.subscribe")
                      : pending.kind === "switch"
                        ? t("courses.choose.confirm.switchYes")
                        : t("courses.choose.leave")}
                  </Button>
                </div>
              </div>
            ) : null}
          </Modal>
        </>
      )}
    </PageShell>
  );
}

/** The course and where registration stands (before: the opening date, read-only). */
function WindowCard({ data, userTz, locale }: { data: SeriesChoice; userTz?: string | null; locale: string }) {
  const { t } = useTranslation();
  const course = data.course;
  if (!course) return null;
  const when = (iso: string) => {
    const f = formatSessionTime(iso, course.timezone, userTz, locale);
    return `${f.primary} (${f.city})`;
  };
  return (
    <PageCard data-testid="choose-window">
      <h2 className="text-lg font-semibold text-[var(--color-text)]">{course.name_ar}</h2>
      <p className="mt-1 flex items-start gap-2 text-sm text-[var(--color-text)]">
        <CalendarClock className="mt-0.5 h-4 w-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
        <span>
          {data.window === "not_open"
            ? t("courses.choose.window.notOpen", { date: when(course.registration_opens_at) })
            : data.window === "open"
              ? t("courses.choose.window.open", { date: when(course.registration_closes_at) })
              : t("courses.choose.window.closed")}
        </span>
      </p>
      <p className="mt-2 text-sm text-[var(--color-text-muted)]">{t("courses.choose.oneSeries")}</p>
    </PageCard>
  );
}

function SeriesRow({
  row,
  mine = false,
  status,
  userTz,
  locale,
  action,
}: {
  row: ChoiceSeries;
  mine?: boolean;
  status?: SeriesChoice["my_status"];
  userTz?: string | null;
  locale: string;
  action: React.ReactNode;
}) {
  const { t } = useTranslation();
  const slot = seriesSlotText(row, userTz, locale);
  const greyed = row.full && !mine;
  return (
    <article
      className={`flex h-full min-w-0 flex-col gap-2 rounded-2xl border p-4 ${
        mine
          ? "border-[var(--color-primary)] bg-[var(--color-primary)]/5"
          : greyed
            ? "border-gray-200 bg-gray-50 opacity-70"
            : "border-gray-100 bg-white"
      }`}
      aria-disabled={greyed || undefined}
      data-testid={mine ? "series-mine" : "series-row"}
      data-full={row.full ? "true" : "false"}
    >
      <div className="flex min-w-0 flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="break-words font-semibold text-[var(--color-text)]">{row.teacher_name}</p>
          <p className="break-words text-sm text-[var(--color-text-muted)]">{row.name}</p>
        </div>
        {greyed ? (
          <span className="shrink-0 rounded-full bg-gray-200 px-2.5 py-0.5 text-xs font-semibold text-gray-700">
            {t("courses.choose.full")}
          </span>
        ) : mine && status ? (
          <span className="shrink-0 rounded-full bg-emerald-100 px-2.5 py-0.5 text-xs font-semibold text-emerald-900">
            {status === "pending" ? t("courses.choose.statusPending") : t("courses.choose.statusApproved")}
          </span>
        ) : null}
      </div>
      <p className="flex items-start gap-2 text-sm text-[var(--color-text)]">
        <CalendarClock className="mt-0.5 h-4 w-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
        <span className="min-w-0 break-words">
          {t("courses.choose.slot", { day: t(WEEKDAY_KEYS[row.weekday] ?? WEEKDAY_KEYS[0]), time: slot.time, city: slot.city })}
          {slot.yours ? (
            <span className="block text-xs text-[var(--color-text-muted)]">
              {t("courses.choose.yourTime", { time: slot.yours })}
            </span>
          ) : null}
        </span>
      </p>
      <p className="flex items-start gap-2 text-sm text-[var(--color-text)]">
        {row.delivery_mode === "in_person" ? (
          <MapPin className="mt-0.5 h-4 w-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
        ) : (
          <Monitor className="mt-0.5 h-4 w-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
        )}
        <span className="min-w-0 break-words">
          {row.delivery_mode !== "in_person"
            ? t("courses.choose.online")
            : row.institution_name
              ? t("courses.choose.inPersonAt", { place: row.place_name ?? "—", institution: row.institution_name })
              : t("courses.choose.inPersonPlace", { place: row.place_name ?? "—" })}
        </span>
      </p>
      <p className="flex items-center gap-2 text-sm text-[var(--color-text)]">
        <Users className="h-4 w-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
        <span>
          {row.full
            ? t("courses.choose.full")
            : t("courses.choose.seatsLeft", { left: row.seats_left, max: row.max_students })}
        </span>
      </p>
      {action ? <div className="mt-auto pt-1">{action}</div> : null}
    </article>
  );
}
