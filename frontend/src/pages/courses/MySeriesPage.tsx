// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: «أضيفي حلقاتك» (study R4, R5, D4, C2). The أميرة sees the
// current مقرر, the last day she can add, her series and the add form. After
// registration opens the add form closes for her and her supervisor adds for
// her (the message says so).
//
// AF-046 (build notes 1.8 W2): with more than one open مقرر, one block per
// مقرر (name, description, teaching dates, last day to add, the lock note, her
// series and its own add button); blocks she has series in come first;
// `?course=<id>` scrolls to that block (the launch e-mail's link). An أميرة
// (role teacher) who already teaches in `teacher_course_limit` مقررات of the
// year sees «بلغتِ الحدّ…» in the other blocks instead of the add button (a
// مشرفة who teaches is not bound). Like the server (1.5) it counts the مقررات
// where she has a confirmed series (drafts do not count), read from her
// series lists (the same cache the blocks use); `my_series_count` (which
// counts drafts too) only orders the blocks. With one open مقرر the page is
// today's.
// AF-049 W2 (SM3: M12, M14; T6): under one مقرر a year (`isOneCourseMode` on
// the open list) the one-مقرر card reads «مقرر سورة الملك · عدد آياتها ٣٠» with
// the description, and the approval note shows there too (an أميرة only).
// AF-049 W5 (SM5, plan 4.2, M11): under one مقرر a year with two open (next
// year's published while this year's still teaches) the blocks stay, titled
// by year («العام الدراسي ١٤٤٩ · مقرر سورة يس»), the one she can add to first;
// the page speaks of adding series, not of choosing a مقرر.

import { useEffect, useMemo, useState } from "react";
import { useQueries } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/EmptyState";
import { SeriesCard } from "../../components/courses/SeriesCard";
import { SeriesForm, type SeriesFormCourse } from "../../components/courses/SeriesForm";
import { OneCourseTitle } from "../../components/courses/OneCourseTitle";
import {
  courseDay,
  courseDescription,
  courseName,
  courseSeriesQuery,
  courseTitle,
  isOneCourseMode,
  severalOpen,
  useCourseSeries,
  useCurrentCourse,
  useOpenCourses,
  type Course,
  type OpenCourse,
} from "../../data/courses";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { can } from "../../lib/permissions";
import { DEFAULT_TIMEZONE } from "../../lib/sessionTime";
import { orderForAdding } from "../../lib/twoYearsOpen";
import { cn } from "@/lib/utils";
import { useAuthStore } from "../../stores/authStore";
import { VideoGuideButton } from "../../components/help/VideoGuideButton";

export function MySeriesPage() {
  const { t } = useTranslation();
  const open = useOpenCourses();
  const current = useCurrentCourse();
  const several = severalOpen(open);
  const one = isOneCourseMode(open.data?.parallel_courses, open.data?.courses ?? []);

  if (open.isPending) {
    return (
      <PageShell helpScreen="my-series" title={t("courses.mySeries.title")} description={t("courses.mySeries.description")}>
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      </PageShell>
    );
  }
  if (several && open.data) {
    return (
      <PageShell
        helpScreen="my-series"
        title={t("courses.mySeries.title")}
        description={one ? t("courses.mySeries.description") : t("courses.mySeries.severalDescription")}
        contentClassName="space-y-6"
      >
        <SeveralCourses
          one={one}
          courses={several}
          limit={open.data.teacher_course_limit}
          approval={open.data.series_approval}
          current={current.data?.course ?? null}
        />
      </PageShell>
    );
  }
  return <OneCourse current={current} one={one} approval={open.data?.series_approval === true} />;
}

/** Today's page: the current مقرر. AF-049: `one` = one مقرر a year (D18). */
function OneCourse({
  current,
  one,
  approval,
}: {
  current: ReturnType<typeof useCurrentCourse>;
  one: boolean;
  approval: boolean;
}) {
  const { t } = useTranslation();
  const { medium } = useLocaleDate();
  const user = useAuthStore((s) => s.user);
  const course = current.data?.course ?? null;
  const series = useCourseSeries(course?.id, user?.id);
  const [adding, setAdding] = useState(false);
  // The lock binds the أميرة only (a supervisor may still add her own).
  const closed = Boolean(current.data?.teacher_add_closed) && user?.role === "teacher";
  const readOnly = course?.state === "finished" || course?.state === "archived";

  return (
    <PageShell helpScreen="my-series" title={t("courses.mySeries.title")} description={t("courses.mySeries.description")}>
      {current.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : current.isError ? (
        <p className="text-sm text-red-600" role="alert">
          {t("courses.loadError")}
        </p>
      ) : !course ? (
        // AF-050 (plan 4.6): the demo while she waits for the مقرر.
        <EmptyState
          title={t("courses.mySeries.noCourse")}
          description={t("courses.mySeries.noCourseHint")}
          primaryAction={{ label: t("guidance.steps.teacher.demo"), to: "/demo" }}
        />
      ) : (
        <>
          {/* AF-049 (M12): the approval binds the role «الأميرة» only, as in the blocks. */}
          {one && approval && user?.role === "teacher" ? (
            <p className="rounded-xl bg-sky-50 p-3 text-sm text-sky-950" role="note" data-testid="approval-on">
              {t("courses.mySeries.approvalOn")}
            </p>
          ) : null}
          <PageCard data-testid="current-course">
            {one ? (
              <OneCourseTitle course={course} description={course} />
            ) : (
              <h2 className="text-lg font-semibold text-[var(--color-text)]">{course.name_ar}</h2>
            )}
            <dl className="mt-2 grid grid-cols-1 gap-1 text-sm sm:grid-cols-2">
              <div className="flex flex-wrap gap-2">
                <dt className="text-[var(--color-text-muted)]">{t("courses.fields.teaching")}</dt>
                <dd>
                  {medium(courseDay(course.teaching_starts_on))} – {medium(courseDay(course.teaching_ends_on))}
                </dd>
              </div>
              <div className="flex flex-wrap gap-2">
                <dt className="text-[var(--color-text-muted)]">{t("courses.mySeries.lastDay")}</dt>
                <dd className="font-semibold">{medium(courseDay(course.last_day_to_add))}</dd>
              </div>
            </dl>
            {closed ? <ClosedNote /> : null}
          </PageCard>

          <section>
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-base font-semibold text-[var(--color-text)]">{t("courses.mySeries.mine")}</h2>
              {!closed && !readOnly && !adding ? (
                <Button type="button" onClick={() => setAdding(true)}>
                  {t("courses.series.addNew")}
                </Button>
              ) : null}
            </div>
            {adding ? (
              <PageCard className="mb-4">
                {/* AF-042 */}
                <div className="mb-2 flex justify-end">
                  <VideoGuideButton screen="my-series#form" compact />
                </div>
                <SeriesForm course={course} onDone={() => setAdding(false)} onCancel={() => setAdding(false)} />
              </PageCard>
            ) : null}
            {series.isPending ? (
              <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
            ) : (series.data ?? []).length === 0 ? (
              // AF-050 (plan 4.6): while she may add, say how in one line (the add button is just above).
              !closed && !readOnly && !adding ? (
                <EmptyState
                  className="py-8"
                  title={t("courses.mySeries.none")}
                  description={t("guidance.empty.mySeriesNone")}
                />
              ) : (
                <p className="text-sm text-[var(--color-text-muted)]">{t("courses.mySeries.none")}</p>
              )
            ) : (
              <ul className="space-y-3">
                {(series.data ?? []).map((s) => (
                  <SeriesCard key={s.id} series={s} />
                ))}
              </ul>
            )}
          </section>
        </>
      )}
    </PageShell>
  );
}

/** «إضافة سلسلة جديدة بعد بدء التسجيل تتم عن طريق مشرفتكِ» (+ the requests link). */
function ClosedNote() {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  return (
    <p className="mt-3 rounded-xl bg-amber-50 p-3 text-sm text-amber-900" role="note" data-testid="add-closed">
      {t("courses.mySeries.closed")}
      {can(user, "change_request_create") ? (
        <>
          {" "}
          {t("courses.mySeries.closedRequests")}{" "}
          <Link className="font-semibold underline underline-offset-2" to="/my-change-requests">
            {t("changeRequests.nav.mine")}
          </Link>
        </>
      ) : null}
    </p>
  );
}

/** How many open مقررات of `course`'s year hold a confirmed series of hers, this one left out. */
function otherCoursesTaught(course: OpenCourse, all: OpenCourse[], confirmedIn: Set<string>): number {
  return all.filter((c) => c.id !== course.id && c.academic_year_id === course.academic_year_id && confirmedIn.has(c.id))
    .length;
}

function SeveralCourses({
  one = false,
  courses,
  limit,
  approval,
  current,
}: {
  /** AF-049 SM5: two years open under one مقرر a year. */
  one?: boolean;
  courses: OpenCourse[];
  limit: number;
  approval: boolean;
  current: Course | null;
}) {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const [params] = useSearchParams();
  const target = params.get("course");
  // The limit binds the role «الأميرة» only.
  const bound = user?.role === "teacher";
  // Blocks with her series first; otherwise the server's order. AF-049 SM5:
  // under one مقرر a year, the year she can add to first.
  const ordered = useMemo(
    () =>
      one
        ? orderForAdding(courses, bound)
        : courses
            .map((c, i) => ({ c, i }))
            .sort((a, b) => Number((b.c.my_series_count ?? 0) > 0) - Number((a.c.my_series_count ?? 0) > 0) || a.i - b.i)
            .map((x) => x.c),
    [courses, one, bound],
  );
  // Her series per مقرر (the blocks read the same cache): where one is confirmed.
  const lists = useQueries({ queries: courses.map((c) => courseSeriesQuery(c.id, user?.id)) });
  const confirmedIn = new Set(
    courses
      .filter((_, i) => (lists[i]?.data ?? []).some((s) => s.series_state === "confirmed"))
      .map((c) => c.id),
  );

  useEffect(() => {
    if (!target) return;
    const el = document.getElementById(`course-block-${target}`);
    if (el && typeof el.scrollIntoView === "function") el.scrollIntoView({ behavior: "smooth", block: "start" });
  }, [target]);

  return (
    <>
      {approval && bound ? (
        <p className="rounded-xl bg-sky-50 p-3 text-sm text-sky-950" role="note" data-testid="approval-on">
          {t("courses.mySeries.approvalOn")}
        </p>
      ) : null}
      {ordered.map((c) => (
        <CourseBlock
          key={c.id}
          course={c}
          full={current && current.id === c.id ? current : null}
          reached={
            // Phase R: the server's own answer when it gives one (it counts every
            // non-archived مقرر of the year, active series only).
            c.limit_reached ?? (bound && !confirmedIn.has(c.id) && otherCoursesTaught(c, courses, confirmedIn) >= limit)
          }
          limit={limit}
          highlighted={target === c.id}
          yearTitle={one}
        />
      ))}
    </>
  );
}

function CourseBlock({
  course,
  full,
  reached,
  limit,
  highlighted,
  yearTitle = false,
}: {
  course: OpenCourse;
  /** The same مقرر from `courses/current` (zone and default length), when it is that one. */
  full: Course | null;
  reached: boolean;
  limit: number;
  highlighted: boolean;
  /** AF-049 SM5: «العام الدراسي ١٤٤٩ · مقرر سورة يس». */
  yearTitle?: boolean;
}) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const { medium } = useLocaleDate();
  const user = useAuthStore((s) => s.user);
  const series = useCourseSeries(course.id, user?.id);
  const [adding, setAdding] = useState(false);
  const closed = course.teacher_add_closed && user?.role === "teacher";
  const readOnly = course.state === "finished" || course.state === "archived";
  const description = courseDescription(course, lang);
  const items = series.data ?? [];
  // The zone and default length from the open list (phase R); from an older
  // server without them: her series' zone, else Muscat, and the server's
  // length until she changes it.
  const formCourse: SeriesFormCourse = full
    ? { id: full.id, timezone: full.timezone, default_duration_minutes: full.default_duration_minutes }
    : {
        id: course.id,
        timezone: course.timezone ?? items[0]?.timezone ?? DEFAULT_TIMEZONE,
        default_duration_minutes: course.default_duration_minutes ?? null,
      };

  return (
    <PageCard
      id={`course-block-${course.id}`}
      data-testid={`course-block-${course.id}`}
      className={cn("scroll-mt-20", highlighted && "ring-2 ring-[var(--color-primary)]/40")}
    >
      <h2 className="break-words text-lg font-semibold text-[var(--color-text)]">
        {yearTitle
          ? t("courses.mySeries.yearBlock", { year: course.academic_year, course: courseTitle(t, course, lang) })
          : courseName(course, lang)}
      </h2>
      {description ? <p className="mt-1 break-words text-sm text-[var(--color-text-muted)]">{description}</p> : null}
      <dl className="mt-2 grid grid-cols-1 gap-1 text-sm sm:grid-cols-2">
        <div className="flex flex-wrap gap-2">
          <dt className="text-[var(--color-text-muted)]">{t("courses.fields.teaching")}</dt>
          <dd>
            {medium(courseDay(course.teaching_starts_on))} – {medium(courseDay(course.teaching_ends_on))}
          </dd>
        </div>
        <div className="flex flex-wrap gap-2">
          <dt className="text-[var(--color-text-muted)]">{t("courses.mySeries.lastDay")}</dt>
          <dd className="font-semibold">{medium(courseDay(course.last_day_to_add))}</dd>
        </div>
      </dl>
      {closed ? <ClosedNote /> : null}

      <div className="mt-4 flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-base font-semibold text-[var(--color-text)]">{t("courses.mySeries.blockMine")}</h3>
        {!closed && !readOnly && !adding && !reached ? (
          <Button type="button" onClick={() => setAdding(true)} data-testid={`add-series-${course.id}`}>
            {t("courses.series.addNew")}
          </Button>
        ) : null}
      </div>
      {!closed && !readOnly && reached ? (
        <div className="mt-2 rounded-xl bg-amber-50 p-3 text-sm text-amber-900" role="note" data-testid={`limit-reached-${course.id}`}>
          <p className="font-medium">{t("courses.mySeries.limitReached")}</p>
          <p className="mt-1 text-xs">{t("courses.mySeries.limitHint", { limit })}</p>
        </div>
      ) : null}
      {adding ? (
        <div className="mt-3 rounded-xl border border-gray-100 p-3">
          <div className="mb-2 flex justify-end">
            <VideoGuideButton screen="my-series#form" compact />
          </div>
          <SeriesForm course={formCourse} onDone={() => setAdding(false)} onCancel={() => setAdding(false)} />
        </div>
      ) : null}
      {series.isPending ? (
        <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : items.length === 0 ? (
        <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("courses.mySeries.none")}</p>
      ) : (
        <ul className="mt-3 space-y-3">
          {items.map((s) => (
            <SeriesCard key={s.id} series={s} />
          ))}
        </ul>
      )}
    </PageCard>
  );
}
