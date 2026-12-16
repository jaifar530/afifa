// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: one أميرة's series in a مقرر and «إضافة سلسلة لأميرة»
// (study C2, D24, D25). On the supervisor's teacher page (the current مقرر)
// and on the admin's course page (that مقرر). The add button needs
// `series_add_for_teacher`; the server checks the scope again.
//
// AF-046 (build notes 1.8 W2): on the teacher page, with more than one open
// مقرر, one section per open مقرر, each with «إضافة سلسلة لها»; approve /
// return on her pending series (on the series card, `can_approve`). With one
// open مقرر (or a given مقرر) the section is today's.

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PageCard } from "../layout/PageCard";
import { Button } from "../ui/Button";
import { SeriesCard } from "./SeriesCard";
import { SeriesForm, type SeriesFormCourse } from "./SeriesForm";
import {
  courseName,
  severalOpen,
  useCourseSeries,
  useCurrentCourse,
  useOpenCourses,
  type Course,
  type CourseState,
} from "../../data/courses";
import { can } from "../../lib/permissions";
import { DEFAULT_TIMEZONE } from "../../lib/sessionTime";
import { useAuthStore } from "../../stores/authStore";

export interface TeacherSeriesSectionProps {
  teacherId: string;
  teacherName: string;
  institutionCode: string | null | undefined;
  /** The مقرر; absent: the current one (AF-046: each open one when several are open). */
  course?: Course;
}

export function TeacherSeriesSection({ teacherId, teacherName, institutionCode, course: given }: TeacherSeriesSectionProps) {
  const { t, i18n } = useTranslation();
  const open = useOpenCourses(!given);
  const current = useCurrentCourse(!given);
  const several = given ? null : severalOpen(open);

  if (several) {
    const full = current.data?.course ?? null;
    return (
      <section className="space-y-3" data-testid="teacher-series-courses" aria-label={t("courses.teacherSeries.severalTitle", { name: teacherName })}>
        {several.map((c) => (
          <CourseSection
            key={c.id}
            teacherId={teacherId}
            teacherName={teacherName}
            institutionCode={institutionCode}
            courseId={c.id}
            courseLabel={courseName(c, i18n.language || "ar")}
            state={c.state}
            formCourse={
              full && full.id === c.id
                ? { id: full.id, timezone: full.timezone, default_duration_minutes: full.default_duration_minutes }
                : c.timezone
                  ? { id: c.id, timezone: c.timezone, default_duration_minutes: c.default_duration_minutes ?? null }
                  : null
            }
          />
        ))}
      </section>
    );
  }
  const course = given ?? current.data?.course ?? null;
  // Wait for the open list before drawing today's section (no flicker into blocks).
  if (!course || (!given && open.isPending)) return null;
  return (
    <CourseSection
      teacherId={teacherId}
      teacherName={teacherName}
      institutionCode={institutionCode}
      courseId={course.id}
      courseLabel={course.name_ar}
      state={course.state}
      formCourse={{ id: course.id, timezone: course.timezone, default_duration_minutes: course.default_duration_minutes }}
    />
  );
}

function CourseSection({
  teacherId,
  teacherName,
  institutionCode,
  courseId,
  courseLabel,
  state,
  formCourse,
}: {
  teacherId: string;
  teacherName: string;
  institutionCode: string | null | undefined;
  courseId: string;
  courseLabel: string;
  state: CourseState;
  /** Null: a مقرر from an older server's open list (no zone or default length). */
  formCourse: SeriesFormCourse | null;
}) {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const series = useCourseSeries(courseId, teacherId);
  const [adding, setAdding] = useState(false);
  const readOnly = state === "finished" || state === "archived";
  const canAdd = can(user, "series_add_for_teacher") && !readOnly;
  const items = series.data ?? [];
  const course: SeriesFormCourse = formCourse ?? {
    id: courseId,
    timezone: items[0]?.timezone ?? DEFAULT_TIMEZONE,
    default_duration_minutes: null,
  };

  return (
    <PageCard data-testid="teacher-series" data-course={courseId}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <h2 className="break-words text-base font-semibold text-[var(--color-text)]">
            {t("courses.teacherSeries.title", { course: courseLabel })}
          </h2>
          <p className="text-sm text-[var(--color-text-muted)]">{t("courses.teacherSeries.hint", { name: teacherName })}</p>
        </div>
        {canAdd && !adding ? (
          <Button type="button" onClick={() => setAdding(true)} data-testid="add-series-for-teacher">
            {t("courses.teacherSeries.addFor", { name: teacherName })}
          </Button>
        ) : null}
      </div>
      {adding ? (
        <div className="mt-4 rounded-xl border border-gray-100 p-3">
          <SeriesForm
            course={course}
            teacherId={teacherId}
            institutionCode={institutionCode ?? null}
            onDone={() => setAdding(false)}
            onCancel={() => setAdding(false)}
          />
        </div>
      ) : null}
      {series.isPending ? (
        <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : items.length === 0 ? (
        <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("courses.teacherSeries.none")}</p>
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
