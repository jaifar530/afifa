// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 (build notes 1.7, 1.8 W2): «حلقات الأميرات» for مشرفة الأميرات (her
// أميرات), مشرفة المنصة and the admin (every أميرة). The year (the server's
// default: the year of the first open مقرر; staff who manage مقررات may pick
// any other, AF-069: a مشرفة the years with an open مقرر, and the page says that
// it shows one year), filter chips per مقرر (when the year has more than one) and
// «بانتظار الموافقة», per أميرة her series with مقرر, day, time, seats and
// approval state, approve / return inline, and a panel of what needs
// attention (أميرات with no series this year, pending and returned counts).
// A series still pending once its مقرر's teaching runs is marked red (1.6).
// Phone first: cards, not a wide table.
// AF-049 W2 (SM3: M16, M17): under one مقرر a year (the setting from the open
// list, which a مشرفة may read, and this year's مقررات) each أميرة shows
// «السلاسل: N» in place of «المقررات: N».

import { useMemo, useState } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ClipboardList } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { EmptyState } from "../../components/ui/EmptyState";
import { ApprovalBadge, SeriesApprovalActions } from "../../components/courses/SeriesApproval";
import { CourseChip } from "../../components/courses/CourseChip";
import { isOneCourseMode, minuteToClock, useAcademicYears, useOpenCourses, WEEKDAY_KEYS } from "../../data/courses";
import {
  overdueApproval,
  useSeriesOverview,
  type OverviewCourse,
  type OverviewSeries,
  type OverviewTeacher,
} from "../../data/seriesOverview";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import { cn } from "@/lib/utils";

const CHIP = "h-9 rounded-full border px-4 text-sm";
const CHIP_ON = "border-primary bg-primary text-primary-foreground";
const CHIP_OFF = "border-gray-200 bg-white text-[var(--color-text)]";

export function SeriesOverviewPage() {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  // Only staff who manage مقررات can list all the years.
  const canPickYear = can(user, "courses_manage");
  const years = useAcademicYears(canPickYear);
  const [yearId, setYearId] = useState<string | null>(null);
  const overview = useSeriesOverview(yearId);
  const [courseId, setCourseId] = useState<string | null>(null);
  const [pendingOnly, setPendingOnly] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const data = overview.data;
  const courses = data?.courses ?? [];
  const several = courses.length > 1;
  const courseById = useMemo(() => new Map(courses.map((c) => [c.id, c])), [courses]);
  const filtering = Boolean(courseId) || pendingOnly;
  // AF-049 (D18): the overview's مقررات are those of one year.
  const open = useOpenCourses();
  const one = isOneCourseMode(
    open.data?.parallel_courses,
    courses.map((c) => ({ academic_year: data?.year?.name ?? "", academic_year_id: data?.year?.id ?? null, state: c.state })),
  );

  const teachers = useMemo(() => {
    const all = data?.teachers ?? [];
    if (!filtering) return all.map((tr) => ({ teacher: tr, series: tr.series }));
    return all
      .map((tr) => ({
        teacher: tr,
        series: tr.series.filter(
          (s) => (!courseId || s.course_id === courseId) && (!pendingOnly || s.approval === "pending"),
        ),
      }))
      .filter((x) => x.series.length > 0);
  }, [data, courseId, pendingOnly, filtering]);

  const noSeries = useMemo(() => {
    const byId = new Map((data?.teachers ?? []).map((tr) => [tr.id, tr]));
    return (data?.gaps.no_series ?? []).map((id) => byId.get(id)).filter((x): x is OverviewTeacher => Boolean(x));
  }, [data]);

  // Each أميرة's مشرفة is named when the list holds more than one مشرفة.
  const showSupervisor = useMemo(
    () => new Set((data?.teachers ?? []).map((tr) => tr.supervisor_name ?? "")).size > 1,
    [data],
  );

  // AF-069: next year's مقرر opens while this year's still teaches. A مشرفة
  // reads its year from the open list, so what is prepared there can be reached.
  const yearOptions = useMemo(() => {
    if (canPickYear) return years.data ?? [];
    const byId = new Map((open.data?.courses ?? []).map((c) => [c.academic_year_id, c.academic_year]));
    if (data?.year) byId.set(data.year.id, data.year.name);
    return [...byId].map(([id, name]) => ({ id, name }));
  }, [canPickYear, years.data, open.data, data]);
  const severalYears = Boolean(data?.year) && yearOptions.length > 1;

  return (
    <PageShell
      helpScreen="series-overview"
      title={t("courses.overview.title")}
      description={t("courses.overview.subtitle")}
      contentClassName="space-y-4"
    >
      {overview.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : overview.isError || !data ? (
        <p role="alert" className="text-sm text-red-700">
          {t("courses.overview.loadError")}
        </p>
      ) : (
        <>
          <PageCard padding="sm" className="space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-base font-semibold text-[var(--color-text)]" data-testid="overview-year">
                {data.year ? t("courses.overview.year", { name: data.year.name }) : t("courses.overview.noYear")}
              </h2>
              {severalYears || (canPickYear && yearOptions.length > 1) ? (
                <label className="flex items-center gap-2 text-sm text-[var(--color-text-muted)]">
                  {t("courses.overview.yearLabel")}
                  <select
                    className="h-9 rounded-xl border border-gray-200 bg-white px-2 text-base text-[var(--color-text)] md:text-sm"
                    value={yearId ?? data.year?.id ?? ""}
                    onChange={(e) => {
                      setYearId(e.target.value || null);
                      setCourseId(null);
                    }}
                  >
                    {yearOptions.map((y) => (
                      <option key={y.id} value={y.id}>
                        {y.name}
                      </option>
                    ))}
                  </select>
                </label>
              ) : null}
            </div>
            {severalYears ? (
              <p className="text-sm text-[var(--color-text-muted)]" data-testid="overview-one-year">
                {t("courses.overview.oneYearShown")}
              </p>
            ) : null}
            <div className="flex flex-wrap gap-2" role="group" aria-label={t("courses.overview.filterLabel")}>
              {several ? (
                <>
                  <button
                    type="button"
                    aria-pressed={courseId === null}
                    className={cn(CHIP, courseId === null ? CHIP_ON : CHIP_OFF)}
                    onClick={() => setCourseId(null)}
                  >
                    {t("courses.overview.allCourses")}
                  </button>
                  {courses.map((c) => (
                    <button
                      key={c.id}
                      type="button"
                      aria-pressed={courseId === c.id}
                      className={cn(CHIP, "max-w-full truncate", courseId === c.id ? CHIP_ON : CHIP_OFF)}
                      onClick={() => setCourseId(c.id)}
                    >
                      <bdi>{c.name_ar}</bdi>
                    </button>
                  ))}
                </>
              ) : null}
              <button
                type="button"
                aria-pressed={pendingOnly}
                className={cn(CHIP, pendingOnly ? "border-amber-500 bg-amber-500 text-white" : CHIP_OFF)}
                onClick={() => setPendingOnly((v) => !v)}
                data-testid="filter-pending"
              >
                {t("courses.overview.pendingOnly")}
              </button>
            </div>
          </PageCard>

          <PageCard padding="sm" data-testid="overview-gaps">
            <h2 className="text-base font-semibold text-[var(--color-text)]">{t("courses.overview.gapsTitle")}</h2>
            <div className="mt-2 flex flex-wrap gap-2 text-sm">
              <span className="rounded-full bg-amber-50 px-3 py-1 text-amber-900" data-testid="gap-pending">
                {t("courses.overview.pendingCount", { count: data.gaps.pending })}
              </span>
              <span className="rounded-full bg-red-50 px-3 py-1 text-red-800" data-testid="gap-returned">
                {t("courses.overview.returnedCount", { count: data.gaps.returned })}
              </span>
            </div>
            {data.gaps.no_series.length === 0 ? (
              <p className="mt-2 text-sm text-[var(--color-text-muted)]">{t("courses.overview.noSeriesNone")}</p>
            ) : (
              <>
                {/* The count is the server's; the names are those the list holds. */}
                <p className="mt-3 text-sm font-medium text-[var(--color-text)]">
                  {t("courses.overview.noSeries", { count: data.gaps.no_series.length })}
                </p>
                <ul className="mt-1 flex flex-wrap gap-2" data-testid="gap-no-series">
                  {noSeries.map((tr) => (
                    <li key={tr.id}>
                      <Link
                        to={`/supervision/teachers/${tr.id}`}
                        className="inline-flex max-w-full rounded-full border border-gray-200 px-3 py-1 text-sm text-primary hover:underline"
                      >
                        <bdi className="truncate">{tr.name}</bdi>
                      </Link>
                    </li>
                  ))}
                </ul>
              </>
            )}
          </PageCard>

          {notice ? (
            <p role="status" className="rounded-xl bg-[#E8F5E9] p-3 text-sm text-[#1B5E20]">
              {notice}
            </p>
          ) : null}

          {(data.teachers ?? []).length === 0 ? (
            <PageCard>
              <EmptyState
                className="border-0 bg-transparent py-8"
                icon={<ClipboardList className="h-10 w-10" />}
                title={data.year ? t("courses.overview.empty") : t("courses.overview.noYear")}
                // AF-050 (plan 4.6): what comes next, and for staff where to do it.
                description={
                  data.year
                    ? t(canPickYear ? "guidance.empty.overviewNoTeachersStaff" : "guidance.empty.overviewNoTeachersSupervisor")
                    : t(canPickYear ? "guidance.empty.overviewNoCourseStaff" : "guidance.empty.overviewNoCourseSupervisor")
                }
                primaryAction={
                  canPickYear
                    ? data.year
                      ? { label: t("users.staffInvite.open"), to: "/users?invite=1" }
                      : { label: t("courses.nav.courses"), to: "/admin/courses" }
                    : undefined
                }
              />
            </PageCard>
          ) : teachers.length === 0 ? (
            <p className="text-sm text-[var(--color-text-muted)]">{t("courses.overview.emptyFiltered")}</p>
          ) : (
            <section aria-label={t("courses.overview.teachersTitle", { count: teachers.length })}>
              <ul className="space-y-3" data-testid="overview-teachers">
                {teachers.map(({ teacher, series }) => (
                  <TeacherCard
                    key={teacher.id}
                    teacher={teacher}
                    series={series}
                    showSupervisor={showSupervisor}
                    showCourse={several}
                    one={one}
                    countReady={!open.isPending}
                    courseById={courseById}
                    onDecided={(d) => setNotice(t(d === "approve" ? "courses.approval.approvedDone" : "courses.approval.returnedDone"))}
                  />
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </PageShell>
  );
}

function TeacherCard({
  teacher,
  series,
  showSupervisor,
  showCourse,
  one,
  countReady,
  courseById,
  onDecided,
}: {
  teacher: OverviewTeacher;
  series: OverviewSeries[];
  showSupervisor: boolean;
  showCourse: boolean;
  /** AF-049: one مقرر a year: her number of series, not of مقررات (always 1). */
  one: boolean;
  /** AF-049: the setting has answered (or failed): no «المقررات: N» flash before «السلاسل: N». */
  countReady: boolean;
  courseById: Map<string, OverviewCourse>;
  onDecided: (d: "approve" | "return") => void;
}) {
  const { t } = useTranslation();
  return (
    <li className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm" data-testid={`overview-teacher-${teacher.id}`}>
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
        <Link to={`/supervision/teachers/${teacher.id}`} className="min-w-0 break-words font-semibold text-primary hover:underline">
          <bdi>{teacher.name}</bdi>
        </Link>
        {countReady ? (
          <span className="text-xs text-[var(--color-text-muted)]" data-testid="overview-teacher-count">
            {one
              ? t("courses.overview.seriesCount", { count: teacher.series.length })
              : t("courses.overview.coursesCount", { count: teacher.courses_count })}
          </span>
        ) : null}
      </div>
      {showSupervisor ? (
        <p className="mt-0.5 text-xs text-[var(--color-text-muted)]">
          {teacher.supervisor_name
            ? t("courses.overview.supervisor", { name: teacher.supervisor_name })
            : t("courses.overview.noSupervisor")}
        </p>
      ) : null}
      {series.length === 0 ? (
        <p className="mt-2 text-sm text-[var(--color-text-muted)]">{t("courses.overview.teacherNone")}</p>
      ) : (
        <ul className="mt-3 space-y-2">
          {series.map((s) => (
            <SeriesRow key={s.id} series={s} course={courseById.get(s.course_id)} showCourse={showCourse} onDecided={onDecided} />
          ))}
        </ul>
      )}
    </li>
  );
}

function SeriesRow({
  series: s,
  course,
  showCourse,
  onDecided,
}: {
  series: OverviewSeries;
  course: OverviewCourse | undefined;
  showCourse: boolean;
  onDecided: (d: "approve" | "return") => void;
}) {
  const { t } = useTranslation();
  const overdue = overdueApproval(s, course);
  return (
    <li
      className={cn("rounded-xl border p-3 text-sm", overdue ? "border-red-300 bg-red-50/50" : "border-gray-100")}
      data-testid={`overview-series-${s.id}`}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="min-w-0 break-words font-medium text-[var(--color-text)]">
          <bdi>{s.name}</bdi>
        </span>
        <ApprovalBadge approval={s.approval} overdue={overdue} />
      </div>
      <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-[var(--color-text-muted)]">
        {showCourse ? <CourseChip name={s.course_name ?? course?.name_ar} /> : null}
        <span>
          {t(WEEKDAY_KEYS[s.weekday] ?? WEEKDAY_KEYS[0])} {minuteToClock(s.start_minute)} ·{" "}
          {t("courses.series.minutes", { n: s.duration_minutes })}
        </span>
        <span className="tabular-nums">
          {t("courses.series.students")}: {t("courses.series.seats", { enrolled: s.enrolled_count, max: s.max_students })}
        </span>
      </div>
      {overdue ? (
        <p className="mt-1 text-xs font-medium text-red-700" data-testid="approval-overdue">
          {t("courses.approval.overdue")}
        </p>
      ) : null}
      {s.approval === "returned" && s.approval_note ? (
        <p className="mt-1 break-words text-xs text-red-800">{t("courses.approval.note", { note: s.approval_note })}</p>
      ) : null}
      {s.approval === "pending" && s.can_approve !== false ? (
        <SeriesApprovalActions seriesId={s.id} onDone={onDecided} />
      ) : null}
    </li>
  );
}
