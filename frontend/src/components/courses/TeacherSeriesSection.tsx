// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: one أميرة's series in a مقرر and «إضافة سلسلة لأميرة»
// (study C2, D24, D25). On the supervisor's teacher page (the current مقرر)
// and on the admin's course page (that مقرر). The add button needs
// `series_add_for_teacher`; the server checks the scope again.

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PageCard } from "../layout/PageCard";
import { Button } from "../ui/Button";
import { SeriesCard } from "./SeriesCard";
import { SeriesForm } from "./SeriesForm";
import { useCourseSeries, useCurrentCourse, type Course } from "../../data/courses";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";

export interface TeacherSeriesSectionProps {
  teacherId: string;
  teacherName: string;
  institutionCode: string | null | undefined;
  /** The مقرر; absent: the current one. */
  course?: Course;
}

export function TeacherSeriesSection({ teacherId, teacherName, institutionCode, course: given }: TeacherSeriesSectionProps) {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const current = useCurrentCourse(!given);
  const course = given ?? current.data?.course ?? null;
  const series = useCourseSeries(course?.id, teacherId);
  const [adding, setAdding] = useState(false);

  if (!course) return null;
  const readOnly = course.state === "finished" || course.state === "archived";
  const canAdd = can(user, "series_add_for_teacher") && !readOnly;

  return (
    <PageCard data-testid="teacher-series">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <h2 className="text-base font-semibold text-[var(--color-text)]">
            {t("courses.teacherSeries.title", { course: course.name_ar })}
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
      ) : (series.data ?? []).length === 0 ? (
        <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("courses.teacherSeries.none")}</p>
      ) : (
        <ul className="mt-3 space-y-3">
          {(series.data ?? []).map((s) => (
            <SeriesCard key={s.id} series={s} />
          ))}
        </ul>
      )}
    </PageCard>
  );
}
