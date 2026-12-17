// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 WZ3 (plan 4.5, 5.1, 5.4 `home.yearCourse.*`; M27): the staff home card
// «مقرر العام» for the holders of `courses_manage` (admin, مشرفة المنصة). It
// reads what «المقررات» already loads: the admin list of مقررات with their
// totals and the course settings (the same query keys; no new address).
// What it says comes from `lib/yearCourse.ts`.
//
// AF-050 (contract 7, plan addendum 5.1): while «ابدئي من هنا» is shown its
// step «جهّزي مقرر العام» says the same, so the "none" state and the draft rows
// are not drawn (`hideSetup`); the later states are. Nothing is drawn while
// the list loads or when it fails (the home keeps its other blocks).
// W6 (A4): the teaching, ending and finished rows add «أتممن السورة: N من M»
// and «متوسط التقدّم في السورة: P٪» when the مقرر has a سورة and students.

import { useMemo } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { BookOpenCheck } from "lucide-react";
import { Button } from "../ui/Button";
import {
  courseDay,
  courseTitle,
  courseTitleWithYear,
  isOneCourseMode,
  surahFiguresOf,
  useAdminCourses,
  useCourseSettings,
} from "../../data/courses";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { formatLocaleNumber } from "../../lib/formatLocaleNumber";
import { can } from "../../lib/permissions";
import { setupNextHref, yearCourseView, type YearCourseRow } from "../../lib/yearCourse";
import { useAuthStore } from "../../stores/authStore";

const SETUP = "/admin/courses/setup";

export function YearCourseCard({ hideSetup }: { hideSetup: boolean }) {
  const user = useAuthStore((s) => s.user);
  const allowed = can(user, "courses_manage");
  const list = useAdminCourses(allowed);
  const settings = useCourseSettings(allowed);
  if (!allowed || list.isPending || list.isError || !list.data) return null;
  // The setting decides the layout once known; until then (or on an error)
  // the AF-046 layout, which hides nothing (W1 decision 2).
  if (settings.isPending) return null;
  return <YearCourseBody courses={list.data} parallel={settings.data?.parallel_courses} hideSetup={hideSetup} />;
}

function YearCourseBody({
  courses,
  parallel,
  hideSetup,
}: {
  courses: Parameters<typeof yearCourseView>[0];
  parallel: boolean | undefined;
  hideSetup: boolean;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.language || "ar";
  const one = isOneCourseMode(parallel, courses);
  const view = useMemo(() => yearCourseView(courses, one, new Date()), [courses, one]);

  let body: React.ReactNode;
  if (view.kind === "none") {
    if (hideSetup) return null;
    body = (
      <div className="mt-2 space-y-3" data-testid="year-course-none">
        <p className="text-sm text-[var(--color-text)]">{t("home.yearCourse.none")}</p>
        <Button asChild size="sm">
          <Link to={SETUP}>{t("courses.admin.startSetup")}</Link>
        </Button>
      </div>
    );
  } else if (view.kind === "several") {
    body = (
      <div className="mt-2 flex flex-wrap items-center justify-between gap-3" data-testid="year-course-several">
        <p className="min-w-0 break-words text-sm text-[var(--color-text)]">
          {t("home.yearCourse.several", { year: view.year, n: formatLocaleNumber(view.count, locale) })}
        </p>
        <Button asChild size="sm" variant="secondary">
          <Link to="/admin/courses">{t("home.yearCourse.openCourses")}</Link>
        </Button>
      </div>
    );
  } else {
    const rows = hideSetup ? view.rows.filter((r) => r.kind !== "draft") : view.rows;
    if (rows.length === 0) return null;
    body = (
      <ul className="mt-2 divide-y divide-gray-100">
        {rows.map((row) => (
          <Row key={`${row.kind}-${row.course.id}`} row={row} />
        ))}
      </ul>
    );
  }

  return (
    <section
      className="rounded-2xl border border-[var(--color-primary)]/20 bg-[var(--color-surface)] p-4 shadow-sm sm:p-5"
      aria-labelledby="year-course-title"
      data-testid="year-course-card"
    >
      <h2 id="year-course-title" className="flex items-center gap-2 text-base font-semibold text-[var(--color-text)]">
        <BookOpenCheck className="h-5 w-5 shrink-0 text-[var(--color-primary)]" aria-hidden />
        {t("home.yearCourse.title")}
      </h2>
      {body}
    </section>
  );
}

function Row({ row }: { row: YearCourseRow }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.language || "ar";
  const { medium, mediumTime } = useLocaleDate();
  const c = row.course;
  const n = (v: number) => formatLocaleNumber(v, locale);
  const page = `/admin/courses/${c.id}`;

  if (row.kind === "draft") {
    // The sentence names the مقرر; its button opens its page (review, publish).
    return (
      <li className="space-y-2 py-3 first:pt-1 last:pb-0" data-testid="year-course-row" data-kind="draft">
        <p className="break-words text-sm text-[var(--color-text)]">
          {t("home.yearCourse.draft", { course: courseTitle(t, c, locale) })}
        </p>
        <Button asChild size="sm">
          <Link to={page}>{t("home.yearCourse.continue")}</Link>
        </Button>
      </li>
    );
  }

  let line: string;
  let call = false;
  switch (row.kind) {
    case "preparing": {
      const date = medium(courseDay(c.last_day_to_add));
      line =
        row.done === null || row.total === null
          ? t("home.yearCourse.preparingNoCount", { date })
          : t("home.yearCourse.preparing", { date, done: n(row.done), total: n(row.total) });
      break;
    }
    case "registration":
      line = t("home.yearCourse.registration", {
        date: mediumTime(c.registration_closes_at),
        n: row.enrolled === null ? "—" : n(row.enrolled),
      });
      break;
    case "running":
      line = t("home.yearCourse.running", { date: medium(courseDay(c.teaching_ends_on)) });
      break;
    case "ending":
      line = t("home.yearCourse.ending", { date: medium(courseDay(c.teaching_ends_on)) });
      call = true;
      break;
    case "finished":
      line = t("home.yearCourse.finished", { date: medium(courseDay(c.teaching_ends_on)) });
      call = true;
      break;
  }

  // A4: once teaching starts, how far the students are in the سورة.
  const surah = row.kind === "running" || row.kind === "ending" || row.kind === "finished" ? surahFiguresOf(c.totals) : null;

  return (
    <li className="space-y-1 py-3 first:pt-1 last:pb-0" data-testid="year-course-row" data-kind={row.kind}>
      <Link
        to={page}
        className="block break-words text-sm font-semibold text-[var(--color-primary)] underline-offset-4 hover:underline"
      >
        {courseTitleWithYear(t, c, locale)}
      </Link>
      <p className="break-words text-sm text-[var(--color-text)]">{line}</p>
      {surah ? (
        <p
          className="flex flex-wrap gap-x-3 gap-y-0.5 text-xs text-[var(--color-text-muted)]"
          data-testid="year-course-surah"
        >
          <span>{t("home.yearCourse.surahDone", { done: n(surah.done), students: n(surah.students) })}</span>
          {surah.average == null ? null : (
            <span>{t("home.yearCourse.surahAverage", { n: n(surah.average) })}</span>
          )}
        </p>
      ) : null}
      {call ? (
        <div className="pt-1">
          <Button asChild size="sm">
            <Link to={setupNextHref(c.id)}>{t("courses.years.setupNext")}</Link>
          </Button>
        </div>
      ) : null}
    </li>
  );
}
