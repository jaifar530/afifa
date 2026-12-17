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
//
// AF-046 (build notes 1.8 W1): with more than one open مقرر the page has two
// steps. Step one: a card per open مقرر (`?course=` absent), hers first marked
// «مقرركِ», the others saying where she is registered this year. Step two
// (`?course=<id>`): the list above for that مقرر, with a back row «‹ المقررات ·
// <name>»; a series of another مقرر while she holds a seat this year offers
// «الانتقال إلى هذا المقرر» (both windows open, `can_move_here`) behind a
// confirmation naming both, else a line that her مشرفة moves her. With one open
// مقرر (or an answer without a list) the page is today's, unchanged.
// AF-049 W2 (SM3: M2, M3, M6; ST3): plainer texts for one مقرر a year; under
// one مقرر a year (`isOneCourseMode` on the open list) the one-مقرر card reads
// «مقرر سورة الملك · عدد آياتها ٣٠» with the description from the open list
// (the series-choice answer carries none).
// AF-049 W5 (SM5, plan 4.2, M4): under one مقرر a year with two open (next
// year's published while this year's still teaches) there is no «اختاري
// المقرر» step: she lands on the مقرر the server picks (B2: her seat's, else
// the one in registration, else the next to open), the card names its year,
// and one line links to the other year while she may still register there.
// `?course=` of an open مقرر shows that one the same way. Under several the
// AF-046 step is unchanged.

import { useEffect, useMemo, useState } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { CalendarClock, ChevronLeft, MapPin, Monitor, Search, Users } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/EmptyState";
import { Modal } from "../../components/ui/Modal";
import { BackLink } from "../../components/navigation/BackLink";
import { OneCourseTitle } from "../../components/courses/OneCourseTitle";
import {
  WEEKDAY_KEYS,
  WEEKDAY_ORDER,
  chooseSeriesHref,
  courseDay,
  courseDescription,
  courseName,
  courseTitle,
  isOneCourseMode,
  severalOpen,
  useOpenCourses,
  type OpenCourse,
} from "../../data/courses";
import {
  EMPTY_FILTERS,
  hasFilters,
  seatErrorText,
  useLeaveSeries,
  useSeriesChoice,
  useSubscribeSeries,
  useSwitchSeries,
  type ChoiceFilters,
  type ChoiceSeries,
  type SeriesChoice,
  type TimeBand,
} from "../../data/seriesChoice";
import { DEFAULT_TIMEZONE, formatSessionTime } from "../../lib/sessionTime";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { seriesSlotText } from "../../lib/seriesSlot";
import { useAuthStore } from "../../stores/authStore";
import { CopyJoinLinkButton } from "../../components/join/JoinLinkCard";
import { joinUrl } from "../../lib/joinLink";
import { otherYearCourse } from "../../lib/twoYearsOpen";

type Pending = { kind: "subscribe" | "switch" | "leave" | "move"; row: ChoiceSeries };

function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const id = window.setTimeout(() => setV(value), ms);
    return () => window.clearTimeout(id);
  }, [value, ms]);
  return v;
}

export function ChooseSeriesPage() {
  const { t } = useTranslation();
  const open = useOpenCourses();
  const [params] = useSearchParams();
  const several = severalOpen(open);
  const wanted = params.get("course");

  if (open.isPending) {
    return (
      <PageShell helpScreen="choose-series" title={t("courses.choose.title")} description={t("courses.choose.description")}>
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      </PageShell>
    );
  }
  const one = isOneCourseMode(open.data?.parallel_courses, open.data?.courses ?? []);
  // One open مقرر (or no list): today's page, from `courses/current/series-choice`.
  // AF-049 (D18): under one مقرر a year its card names the سورة.
  if (!several) return <ChoiceList courseId={null} one={one} openCourses={open.data?.courses ?? []} />;
  // AF-049 SM5: two years open under one مقرر a year: no step.
  if (one) {
    const shown = wanted ? several.find((c) => c.id === wanted) : undefined;
    return <ChoiceList key={shown?.id ?? "landing"} courseId={shown?.id ?? null} one twoYears openCourses={several} />;
  }
  const picked = wanted ? several.find((c) => c.id === wanted) : undefined;
  if (picked) return <ChoiceList key={picked.id} courseId={picked.id} picked={picked} />;
  return (
    <PageShell helpScreen="choose-series" title={t("courses.choose.title")} description={t("courses.choose.description")}>
      {wanted ? (
        <p className="rounded-xl bg-amber-50 p-3 text-sm text-amber-900" role="note" data-testid="course-not-open">
          {t("courses.choose.courseNotOpen")}
        </p>
      ) : null}
      <CoursePicker courses={several} />
    </PageShell>
  );
}

/** Step one: a card per open مقرر; hers first, marked «مقرركِ». */
function CoursePicker({ courses }: { courses: OpenCourse[] }) {
  const { t, i18n } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const { medium } = useLocaleDate();
  const locale = i18n.language || "ar";
  const ordered = useMemo(
    () => [...courses.filter((c) => c.my_seat), ...courses.filter((c) => !c.my_seat)],
    [courses],
  );
  const when = (iso: string) => formatSessionTime(iso, DEFAULT_TIMEZONE, user?.timezone, locale).primary;
  const stateLine = (c: OpenCourse) =>
    c.state === "registration"
      ? t("courses.choose.state.registration", { date: when(c.registration_closes_at) })
      : c.state === "preparing"
        ? t("courses.choose.state.preparing", { date: when(c.registration_opens_at) })
        : t("courses.choose.state.closed");
  return (
    <section aria-labelledby="pick-course-title" className="space-y-3" data-testid="course-picker">
      <div>
        <h2 id="pick-course-title" className="text-base font-semibold text-[var(--color-text)]">
          {t("courses.choose.pickCourse")}
        </h2>
        <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("courses.choose.pickCourseHint")}</p>
      </div>
      <ul className="grid grid-cols-1 gap-3 lg:grid-cols-2">
        {ordered.map((c) => {
          const description = courseDescription(c, locale);
          const open = c.state === "registration";
          return (
            <li key={c.id} className="min-w-0">
              <Link
                to={chooseSeriesHref(c.id, true)}
                className={`flex h-full min-w-0 flex-col gap-2 rounded-2xl border p-4 hover:border-[var(--color-primary)]/60 ${
                  c.my_seat ? "border-[var(--color-primary)] bg-[var(--color-primary)]/5" : "border-gray-100 bg-white"
                }`}
                data-testid="course-card"
                data-mine={c.my_seat ? "true" : "false"}
              >
                <div className="flex min-w-0 flex-wrap items-start justify-between gap-2">
                  <p className="min-w-0 break-words font-semibold text-[var(--color-text)]">{courseName(c, locale)}</p>
                  {c.my_seat ? (
                    <span className="shrink-0 rounded-full bg-emerald-100 px-2.5 py-0.5 text-xs font-semibold text-emerald-900">
                      {t("courses.choose.yourCourse")}
                    </span>
                  ) : null}
                </div>
                {description ? <p className="break-words text-sm text-[var(--color-text-muted)]">{description}</p> : null}
                <p className="flex items-start gap-2 text-sm text-[var(--color-text)]">
                  <CalendarClock className="mt-0.5 h-4 w-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
                  <span className="min-w-0 break-words">
                    {t("courses.choose.courseTeaching", {
                      from: medium(courseDay(c.teaching_starts_on)),
                      to: medium(courseDay(c.teaching_ends_on)),
                    })}
                  </span>
                </p>
                <p>
                  <span
                    className={`inline-block rounded-full px-2.5 py-0.5 text-xs font-semibold ${
                      open ? "bg-[var(--color-primary)]/10 text-[var(--color-primary)]" : "bg-gray-100 text-gray-700"
                    }`}
                    data-testid="course-state"
                  >
                    {stateLine(c)}
                  </span>
                </p>
                <p className="flex items-center gap-2 text-sm text-[var(--color-text)]">
                  <Users className="h-4 w-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
                  <span>{t("courses.choose.courseCounts", { series: c.series_count, free: c.seats_free })}</span>
                </p>
                {c.my_seat ? (
                  <p className="break-words text-sm text-[var(--color-text)]" data-testid="course-my-seat">
                    {t("courses.choose.mine")}: <bdi>{c.my_seat.room_name}</bdi>
                  </p>
                ) : c.year_seat ? (
                  <p className="break-words text-sm text-amber-900" data-testid="course-year-seat">
                    {t("courses.choose.inOtherCourse", { course: c.year_seat.course_name })}
                  </p>
                ) : null}
                {/* Phase R (plan M8a): information only. */}
                {c.earlier_year ? (
                  <p className="break-words text-sm text-[var(--color-text-muted)]" data-testid="course-earlier-year">
                    {t("courses.choose.earlierYear", { year: c.earlier_year })}
                  </p>
                ) : null}
                <span className="mt-auto inline-flex items-center gap-1 pt-1 text-sm font-semibold text-[var(--color-primary)]">
                  {t("courses.choose.openCourse")}
                  <ChevronLeft className="h-4 w-4 ltr:rotate-180" aria-hidden />
                </span>
              </Link>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/**
 * The series of one مقرر: today's page. `courseId` null reads the current
 * مقرر (one open مقرر); otherwise that مقرر (step two, `picked` is its card).
 */
function ChoiceList({
  courseId,
  picked,
  one = false,
  twoYears = false,
  openCourses = [],
}: {
  courseId: string | null;
  picked?: OpenCourse;
  /** AF-049: the one-مقرر card of one مقرر a year. */
  one?: boolean;
  /** AF-049 SM5: two years open under one مقرر a year (the year on the card, the other year's line). */
  twoYears?: boolean;
  openCourses?: OpenCourse[];
}) {
  const { t, i18n } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const locale = i18n.language || "ar";
  const [filters, setFilters] = useState<ChoiceFilters>(EMPTY_FILTERS);
  const [timeMode, setTimeMode] = useState<"" | TimeBand | "range">("");
  const debouncedQ = useDebounced(filters.q, 300);
  const sent = useMemo(() => ({ ...filters, q: debouncedQ }), [filters, debouncedQ]);
  const choice = useSeriesChoice(sent, true, courseId);
  const data = choice.data;
  const [pending, setPending] = useState<Pending | null>(null);
  const [notice, setNotice] = useState<{ ok: boolean; text: string } | null>(null);
  // AF-046: her seat is in another مقرر of this year (step two only).
  const otherSeat = data && !data.mine ? (data.other_seat ?? null) : null;
  const pickedName = picked ? courseName(picked, locale) : "";

  const onError = (message: string, err: unknown) => {
    setNotice({ ok: false, text: seatErrorText(t, err, message) });
    setPending(null);
  };
  const done = (key: string) => () => {
    setNotice({ ok: true, text: t(key) });
    setPending(null);
  };
  const subscribe = useSubscribeSeries(done("courses.choose.done.subscribed"), onError);
  const switchTo = useSwitchSeries(
    () => done(pending?.kind === "move" ? "courses.choose.done.movedCourse" : "courses.choose.done.switched")(),
    onError,
  );
  const leave = useLeaveSeries(done("courses.choose.done.left"), onError);
  const busy = subscribe.isPending || switchTo.isPending || leave.isPending;

  const confirm = () => {
    if (!pending) return;
    setNotice(null);
    if (pending.kind === "subscribe") subscribe.mutate(pending.row.id);
    // AF-046: the move across مقررات of one year is the same switch.
    else if (pending.kind === "switch" || pending.kind === "move") switchTo.mutate(pending.row.id);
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
      {picked ? (
        <BackLink to="/choose-series" className="w-fit" data-testid="choose-back">
          <span className="min-w-0 break-words">
            {t("courses.choose.back")} · <bdi>{pickedName}</bdi>
          </span>
        </BackLink>
      ) : null}
      {choice.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : choice.isError || !data ? (
        <p className="text-sm text-red-600" role="alert">
          {t("courses.loadError")}
        </p>
      ) : !data.course ? (
        // AF-050 (plan 4.6): what she does meanwhile (nothing), and a way back.
        <EmptyState
          title={t("courses.choose.noCourse")}
          description={t("guidance.empty.chooseNoCourse")}
          primaryAction={{ label: t("guidance.empty.backHome"), to: "/" }}
        />
      ) : (
        <>
          <WindowCard
            data={data}
            userTz={user?.timezone}
            locale={locale}
            one={one && !picked}
            entry={openCourses.find((c) => c.id === data.course?.id) ?? null}
            yearShown={twoYears}
          />
          {twoYears ? (
            <OtherYearLine other={otherYearCourse(openCourses, data.course.id)} userTz={user?.timezone} locale={locale} />
          ) : null}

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

          {otherSeat ? (
            <section aria-labelledby="other-seat-title" data-testid="other-seat">
              <div className="rounded-2xl border border-[var(--color-primary)] bg-[var(--color-primary)]/5 p-4">
                <h2 id="other-seat-title" className="text-base font-semibold text-[var(--color-text)]">
                  {t("courses.choose.otherSeat.title")}
                </h2>
                <p className="mt-1 break-words text-sm text-[var(--color-text)]">
                  {t("courses.choose.otherSeat.body", { series: otherSeat.room_name, course: otherSeat.course_name })}
                </p>
                <Button asChild variant="secondary" size="sm" className="mt-3">
                  <Link to={chooseSeriesHref(otherSeat.course_id, true)}>{t("courses.choose.otherSeat.open")}</Link>
                </Button>
              </div>
              {data.can_move_here ? null : (
                <p className="mt-2 rounded-xl bg-amber-50 p-3 text-sm text-amber-900" role="note" data-testid="move-by-staff">
                  {t("courses.choose.moveByStaff")}
                </p>
              )}
            </section>
          ) : null}

          {data.window === "closed" ? (
            data.mine || otherSeat ? null : (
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
                          row.full ? null : otherSeat ? (
                            data.can_move_here ? (
                              <Button
                                type="button"
                                size="sm"
                                variant="secondary"
                                disabled={busy}
                                onClick={() => setPending({ kind: "move", row })}
                              >
                                {t("courses.choose.moveCourse")}
                              </Button>
                            ) : null
                          ) : data.can_subscribe ? (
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
                  : pending?.kind === "move"
                    ? t("courses.choose.confirm.moveCourseTitle")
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
                      : pending.kind === "move"
                        ? t("courses.choose.confirm.moveCourseBody", {
                            from: otherSeat?.room_name ?? "",
                            fromCourse: otherSeat?.course_name ?? "",
                            series: pending.row.name,
                            teacher: pending.row.teacher_name,
                            course: pickedName || data.course?.name_ar || "",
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
                      : pending.kind === "switch" || pending.kind === "move"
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
function WindowCard({
  data,
  userTz,
  locale,
  one,
  entry,
  yearShown = false,
}: {
  data: SeriesChoice;
  userTz?: string | null;
  locale: string;
  one: boolean;
  /** The same مقرر on the open list (its description). */
  entry: OpenCourse | null;
  /** AF-049 SM5: two years are open; say which one this is. */
  yearShown?: boolean;
}) {
  const { t } = useTranslation();
  const course = data.course;
  if (!course) return null;
  const when = (iso: string) => {
    const f = formatSessionTime(iso, course.timezone, userTz, locale);
    return `${f.primary} (${f.city})`;
  };
  return (
    <PageCard data-testid="choose-window">
      {one ? (
        <OneCourseTitle course={course} description={entry} />
      ) : (
        <h2 className="text-lg font-semibold text-[var(--color-text)]">{course.name_ar}</h2>
      )}
      {yearShown ? (
        <p className="mt-0.5 text-sm font-medium text-[var(--color-primary)]" data-testid="choose-year">
          {t("courses.overview.year", { name: course.academic_year })}
        </p>
      ) : null}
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

/**
 * AF-049 SM5: the one line to the other open year while she may still
 * register there: «التسجيل للعام ١٤٤٩ (مقرر سورة يس) يبدأ …», or a plain link
 * when its registration is open. Nothing when there is no such year.
 */
function OtherYearLine({
  other,
  userTz,
  locale,
}: {
  other: OpenCourse | null;
  userTz?: string | null;
  locale: string;
}) {
  const { t } = useTranslation();
  if (!other) return null;
  const when = (iso: string) => formatSessionTime(iso, DEFAULT_TIMEZONE, userTz, locale).primary;
  const params = { year: other.academic_year, course: courseTitle(t, other, locale) };
  return (
    <p className="text-sm" data-testid="choose-other-year">
      <Link
        to={chooseSeriesHref(other.id, true)}
        className="inline-flex max-w-full items-start gap-1 break-words font-medium text-[var(--color-primary)] underline-offset-4 hover:underline"
      >
        <span className="min-w-0">
          {other.state === "registration"
            ? t("courses.choose.otherYearOpen", { ...params, date: when(other.registration_closes_at) })
            : t("courses.choose.otherYear", { ...params, date: when(other.registration_opens_at) })}
        </span>
        <ChevronLeft className="mt-0.5 h-4 w-4 shrink-0 ltr:rotate-180" aria-hidden />
      </Link>
    </p>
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
