// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: «طلباتي» — the أميرة's own change requests with their
// state (بانتظار القرار، مقبول، مرفوض، مسحوب، and since fix pass 2 «انتهت
// صلاحية الطلب»), who decides, the decision and its note. A pending one can be
// withdrawn. AF-046: when her requests span more than one مقرر, each names
// its مقرر and chips filter by مقرر. New requests start on the حلقة
// page («طلب تغيير») or, with the switch on, on her series card.

import { useMemo, useState } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { CalendarClock } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/EmptyState";
import { ChangeRequestSummary } from "../../components/changeRequests/ChangeRequestSummary";
import { CourseFilterChips } from "../../components/courses/CourseFilterChips";
import { distinctCourses } from "../../lib/courseChips";
import { changeRequestErrorKey, useMyChangeRequests, useWithdrawChangeRequest } from "../../data/changeRequests";
import { useGuidance } from "../../data/guidance";

export function MyChangeRequestsPage() {
  const { t } = useTranslation();
  const list = useMyChangeRequests();
  const facts = useGuidance().data ?? null;
  const beforeSeries = !!facts?.teaching && facts.teaching.sessions_upcoming === 0;
  const [error, setError] = useState<string | null>(null);
  const withdraw = useWithdrawChangeRequest(
    () => setError(null),
    (m, err) => {
      const key = changeRequestErrorKey(err);
      setError(key ? t(key) : m);
    },
  );
  const all = list.data ?? [];
  const courses = useMemo(() => distinctCourses(all), [all]);
  const [picked, setCourseId] = useState<string | null>(null);
  const several = courses.length > 1;
  // A course no longer among the rows (another status tab) counts as «كل المقررات».
  const courseId = several && picked && courses.some((c) => c.id === picked) ? picked : null;
  const items = courseId ? all.filter((r) => r.course_id === courseId) : all;

  return (
    <PageShell
      helpScreen="my-change-requests" title={t("changeRequests.mineTitle")} description={t("changeRequests.mineSubtitle")} contentClassName="space-y-4">
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      {several ? (
        <CourseFilterChips
          courses={courses}
          value={courseId}
          onChange={setCourseId}
          label={t("changeRequests.courseFilter")}
          allLabel={t("changeRequests.allCourses")}
        />
      ) : null}
      {list.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : list.isError ? (
        <p role="alert" className="text-sm text-red-700">
          {t("changeRequests.loadError")}
        </p>
      ) : items.length === 0 ? (
        <PageCard>
          <EmptyState
            className="border-0 bg-transparent py-8"
            icon={<CalendarClock className="h-10 w-10" />}
            title={t("changeRequests.emptyMine")}
            // AF-050 (plan 4.6): before she has a coming حلقة, the hint about opening one misleads.
            description={
              beforeSeries ? t("guidance.empty.myChangeRequestsBefore") : t("changeRequests.emptyMineHint")
            }
          />
          <div className="flex justify-center">
            <Link className="text-sm text-primary underline-offset-2 hover:underline" to="/my-series">
              {t("courses.mySeries.title")}
            </Link>
          </div>
        </PageCard>
      ) : (
        <ul className="space-y-3" data-testid="my-requests">
          {items.map((r) => (
            <li key={r.id}>
              <ChangeRequestSummary
                request={r}
                showCourse={several}
                actions={
                  r.can_withdraw ? (
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      disabled={withdraw.isPending}
                      onClick={() => withdraw.mutate(r.id)}
                    >
                      {t("changeRequests.withdraw")}
                    </Button>
                  ) : undefined
                }
              />
            </li>
          ))}
        </ul>
      )}
    </PageShell>
  );
}
