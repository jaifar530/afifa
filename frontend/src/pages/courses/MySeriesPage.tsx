// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: «أضيفي حلقاتك» (study R4, R5, D4, C2). The أميرة sees the
// current مقرر, the last day she can add, her series and the add form. After
// registration opens the add form closes for her and her supervisor adds for
// her (the message says so).

import { useState } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/EmptyState";
import { SeriesCard } from "../../components/courses/SeriesCard";
import { SeriesForm } from "../../components/courses/SeriesForm";
import { courseDay, useCourseSeries, useCurrentCourse } from "../../data/courses";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import { VideoGuideButton } from "../../components/help/VideoGuideButton";

export function MySeriesPage() {
  const { t } = useTranslation();
  const { medium } = useLocaleDate();
  const user = useAuthStore((s) => s.user);
  const current = useCurrentCourse();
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
        <EmptyState title={t("courses.mySeries.noCourse")} description={t("courses.mySeries.noCourseHint")} />
      ) : (
        <>
          <PageCard data-testid="current-course">
            <h2 className="text-lg font-semibold text-[var(--color-text)]">{course.name_ar}</h2>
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
            {closed ? (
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
            ) : null}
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
              <p className="text-sm text-[var(--color-text-muted)]">{t("courses.mySeries.none")}</p>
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
