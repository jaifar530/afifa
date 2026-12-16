// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: «المقررات» for the admin (study 4.1, R1): every مقرر with
// its state and dates, and the create form.

import { useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { CourseStateBadge } from "../../components/courses/CourseStateBadge";
import { CourseForm } from "../../components/courses/CourseForm";
import { courseDay, useAdminCourses } from "../../data/courses";
import { useLocaleDate } from "../../hooks/useLocaleDate";

export function CoursesPage() {
  const { t } = useTranslation();
  const { medium } = useLocaleDate();
  const navigate = useNavigate();
  const courses = useAdminCourses();
  const [creating, setCreating] = useState(false);

  return (
    <PageShell
      helpScreen="courses"
      title={t("courses.nav.courses")}
      description={t("courses.admin.description")}
      actions={
        !creating ? (
          <Button type="button" onClick={() => setCreating(true)}>
            {t("courses.create")}
          </Button>
        ) : null
      }
    >
      {creating ? (
        <PageCard>
          <h2 className="mb-3 text-lg font-semibold text-[var(--color-text)]">{t("courses.admin.newCourse")}</h2>
          <CourseForm onDone={(c) => void navigate(`/admin/courses/${c.id}`)} onCancel={() => setCreating(false)} />
        </PageCard>
      ) : null}
      {courses.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : courses.isError ? (
        <p className="text-sm text-red-600" role="alert">
          {t("courses.loadError")}
        </p>
      ) : (courses.data ?? []).length === 0 ? (
        <PageCard>
          <p className="text-sm text-[var(--color-text-muted)]">{t("courses.admin.empty")}</p>
        </PageCard>
      ) : (
        <ul className="space-y-3">
          {(courses.data ?? []).map((c) => (
            <li key={c.id}>
              <Link
                to={`/admin/courses/${c.id}`}
                className="block rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm hover:border-[var(--color-primary)]/40"
                data-testid="course-row"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="min-w-0 break-words font-semibold text-[var(--color-text)]">
                    {c.name_ar} · {c.academic_year}
                  </span>
                  <CourseStateBadge state={c.state} />
                </div>
                <p className="mt-1 text-sm text-[var(--color-text-muted)]">
                  {t("courses.fields.teaching")}: {medium(courseDay(c.teaching_starts_on))} – {medium(courseDay(c.teaching_ends_on))}
                </p>
                <p className="text-sm text-[var(--color-text-muted)]">
                  {t("courses.fields.registration")}: {medium(c.registration_opens_at)} – {medium(c.registration_closes_at)}
                </p>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </PageShell>
  );
}
