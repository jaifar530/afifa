// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useMemo } from "react";
import { Link, useParams } from "react-router-dom";
import { BookMarked, Flame } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useAuthStore } from "../../stores/authStore";
import { can } from "../../lib/permissions";
import { Badge } from "../../components/ui/Badge";
import { PageCard } from "../../components/layout/PageCard";
import { PageShell } from "../../components/layout/PageShell";
import { SupervisorRecordsBanner } from "../../components/supervision/SupervisorViewBanner";
import { EmptyState } from "../../components/ui/EmptyState";
import { SurahProgressGrid } from "../../components/recitations/SurahProgressGrid";
import { RecentRecitationsList } from "../../components/recitations/RecentRecitationsList";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { roleTranslationKey } from "../../lib/roleLabels";
import { useStudentProgress, useStudentRecitations } from "../../data/users";
import { courseTitleWithYear, surahPlainName } from "../../data/courses";
import { courseRowsOf, focusOf, focusStage, surahFocus, type SurahFocus } from "../../lib/courseFocus";
import { formatLocaleNumber } from "../../lib/formatLocaleNumber";
import type { CourseFocus, RecitationGrade } from "../../types";

const GRADE_KEYS: Record<RecitationGrade, string> = {
  excellent: "recitations.excellent",
  good: "recitations.good",
  needs_work: "recitations.needsWork",
  weak: "recitations.weak",
};
const GRADE_ORDER: RecitationGrade[] = ["excellent", "good", "needs_work", "weak"];

export function StudentProgressPage() {
  const { id } = useParams<{ id: string }>();
  const { t, i18n } = useTranslation();
  const locale = i18n.language || "ar";
  const { full } = useLocaleDate();
  const user = useAuthStore((s) => s.user);

  // AF-019: her own page, or she sees students (`students_list`); the server scopes the rest.
  const allowed = !!id && !!user && (can(user, "students_list") || user.id === id);

  const progressQuery = useStudentProgress(id, allowed);
  const recentQuery = useStudentRecitations(id, { enabled: allowed, selectTop: 10 });

  const progress = progressQuery.data ?? null;
  const recent = recentQuery.data ?? [];
  const loading = allowed && (progressQuery.isPending || recentQuery.isPending);

  const forbidden = useMemo(() => {
    if (!allowed) return true;
    const progressForbidden =
      (progressQuery.error as { response?: { status?: number } } | null)?.response?.status === 403;
    const recentForbidden =
      (recentQuery.error as { response?: { status?: number } } | null)?.response?.status === 403;
    return progressForbidden || recentForbidden;
  }, [allowed, progressQuery.error, recentQuery.error]);

  if (loading) {
    return (
      <div className="flex justify-center py-16">
        <div className="h-10 w-10 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
      </div>
    );
  }

  if (forbidden || !progress) {
    return (
      <div className="rounded-2xl bg-[var(--color-surface)] p-8 text-center shadow-sm">
        <p className="text-[var(--color-text-muted)]">{t("errors.noPermission")}</p>
        <Link to="/" className="mt-4 inline-block text-[var(--color-primary)]">
          {t("nav.home")}
        </Link>
      </div>
    );
  }

  const gd = progress.grade_distribution;
  const sum = gd.excellent + gd.good + gd.needs_work + gd.weak;
  // AF-049 W4 (ST2): her مقرر's سورة first, when she has one. Without it the
  // page is as before.
  const focus = focusOf(progress);
  const courseSurah = surahFocus(focus);
  const own = user?.id === id;

  return (
    <PageShell
      helpScreen="student-progress"
      backTo={{ to: "/recitations", label: t("recitations.title") }}
      breadcrumb={[
        { label: t("nav.home"), to: "/" },
        { label: t("recitations.title"), to: "/recitations" },
        { label: progress.student_name },
      ]}
      title={progress.student_name}
      titleAside={<Badge variant="green">{t(roleTranslationKey("student"))}</Badge>}
      description={t("recitations.studentProgress")}
      contentClassName="space-y-8"
    >
      <SupervisorRecordsBanner kind="progress" graderIds={recent.map((r) => r.teacher_id)} />
      {focus && courseSurah ? <CourseProgressSection focus={focus} s={courseSurah} own={own} locale={locale} /> : null}
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <div className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm">
          <p className="text-xs text-[var(--color-text-muted)]">{t("recitations.totalRecitations")}</p>
          <p className="mt-1 text-3xl font-bold text-[var(--color-primary)]">{progress.total_recitations}</p>
        </div>
        {courseSurah ? (
          <div className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm" data-testid="tile-course-ayahs">
            <p className="text-xs text-[var(--color-text-muted)]">
              {t("recitations.ayahsOfSurah", { surah: surahPlainName(courseSurah.surah, locale) })}
            </p>
            <p className="mt-1 text-3xl font-bold text-[var(--color-gold-text)]">
              {/* AF-052 (fix 3): an LTR isolate so RTL shows «24 / 30», covered first. */}
              <bdi dir="ltr" data-testid="fraction">
                {courseSurah.covered} / {courseSurah.total}
              </bdi>
            </p>
          </div>
        ) : (
          <div className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm">
            <p className="text-xs text-[var(--color-text-muted)]">{t("recitations.surahsCovered")}</p>
            <p className="mt-1 text-3xl font-bold text-[var(--color-gold-text)]">
              <bdi dir="ltr" data-testid="fraction">
                {progress.surahs_covered.length} / 114
              </bdi>
            </p>
          </div>
        )}
        <div className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm">
          <p className="flex items-center gap-1 text-xs text-[var(--color-text-muted)]">
            <Flame className="h-4 w-4 text-orange-500" />
            {t("recitations.streak")}
          </p>
          <p className="mt-1 text-3xl font-bold text-orange-600">{progress.streak_days}</p>
        </div>
        <div className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm">
          <p className="text-xs text-[var(--color-text-muted)]">{t("recitations.lastRecitationAt")}</p>
          <p className="mt-1 text-sm font-medium text-[var(--color-text)]">
            {progress.last_recitation_date ? full(progress.last_recitation_date) : "—"}
          </p>
        </div>
      </div>

      {progress.total_recitations === 0 ? (
        <EmptyState
          icon={<BookMarked className="h-12 w-12" />}
          title={t("recitations.progressEmptyTitle")}
          description={t("recitations.progressEmptyDescription")}
        />
      ) : (
        <>
          <PageCard>
            <h2 className="mb-4 text-lg font-semibold text-[var(--color-text)]">
              {t("recitations.gradeDistribution")}
            </h2>
            <div className="flex h-6 overflow-hidden rounded-full bg-gray-100">
              {sum === 0 ? (
                <div className="h-full w-full bg-gray-200" />
              ) : (
                <>
                  <div className="h-full bg-[#1B5E20]" style={{ width: `${(gd.excellent / sum) * 100}%` }} />
                  <div className="h-full bg-[#4CAF50]" style={{ width: `${(gd.good / sum) * 100}%` }} />
                  <div className="h-full bg-[#F57F17]" style={{ width: `${(gd.needs_work / sum) * 100}%` }} />
                  <div className="h-full bg-[#EF5350]" style={{ width: `${(gd.weak / sum) * 100}%` }} />
                </>
              )}
            </div>
            <div className="mt-3 flex flex-wrap gap-4 text-sm text-[var(--color-text-muted)]">
              <span>{t("recitations.excellent")}: {gd.excellent}</span>
              <span>{t("recitations.good")}: {gd.good}</span>
              <span>{t("recitations.needsWork")}: {gd.needs_work}</span>
              <span>{t("recitations.weak")}: {gd.weak}</span>
            </div>
          </PageCard>

          <PageCard>
            <h2 className="mb-4 text-lg font-semibold text-[var(--color-text)]">{t("recitations.surahsCovered")}</h2>
            <SurahProgressGrid surahBestGrades={progress.surah_best_grades} courseSurah={courseSurah?.surah} />
          </PageCard>

          <PageCard>
            <h2 className="mb-4 text-lg font-semibold text-[var(--color-text)]">{t("recitations.recentList")}</h2>
            <RecentRecitationsList items={recent} courseRows={courseRowsOf(focus)} />
          </PageCard>
        </>
      )}
    </PageShell>
  );
}

/**
 * AF-049 W4 (ST2; plan 4.3): «تقدّمكِ في سورة المقرر» (staff: «تقدّمها …»):
 * the آيات covered of the total, the furthest آية, the grades inside the
 * سورة, the last grade and her recitations of other سور in the مقرر's series.
 * No final mark (contract 1.1).
 */
function CourseProgressSection({
  focus,
  s,
  own,
  locale,
}: {
  focus: CourseFocus;
  s: SurahFocus;
  own: boolean;
  locale: string;
}) {
  const { t } = useTranslation();
  const num = (n: number) => formatLocaleNumber(n, locale);
  const stage = focusStage(focus);
  const surahName = surahPlainName(s.surah, locale);
  // Not rounded: 1 of 286 must not read 0 %, nor 285 of 286 read 100 %.
  const pct = (s.covered / s.total) * 100;
  const progressText = t("studentHome.course.progress", { covered: num(s.covered), total: num(s.total), count: s.total });
  return (
    <PageCard data-testid="course-progress" data-stage={stage}>
      <h2 className="text-lg font-semibold text-[var(--color-text)]">
        {own ? t("recitations.progressInCourse") : t("recitations.progressInCourseHers")}
      </h2>
      <p className="mt-0.5 break-words text-sm text-[var(--color-text-muted)]">
        {courseTitleWithYear(
          t,
          { name_ar: focus.course_name, surah: focus.surah, academic_year: focus.academic_year },
          locale,
        )}
      </p>
      <div
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={s.total}
        aria-valuenow={s.covered}
        aria-valuetext={progressText}
        aria-label={t("recitations.ayahsOfSurah", { surah: surahName })}
        className="mt-4 h-3 w-full overflow-hidden rounded-full bg-gray-100"
      >
        <div className="h-full rounded-full bg-[var(--color-primary)]" style={{ width: `${pct}%` }} />
      </div>
      <p className="mt-2 break-words text-sm" data-testid="course-progress-figures">
        <span className="font-semibold text-[var(--color-text)]">{progressText}</span>
        {s.furthest ? (
          <span className="text-[var(--color-text-muted)]">
            {" · "}
            {own
              ? t("recitations.reachedAyah", { n: num(s.furthest) })
              : t("recitations.reachedAyahHers", { n: num(s.furthest), total: num(s.total) })}
          </span>
        ) : null}
        {s.lastGrade ? (
          <span className="text-[var(--color-text-muted)]">
            {" · "}
            {t("studentHome.course.lastGrade", { grade: t(GRADE_KEYS[s.lastGrade]) })}
          </span>
        ) : null}
      </p>
      {stage === "notStarted" ? (
        <p className="mt-2 text-sm text-[var(--color-text-muted)]" data-testid="course-progress-note">
          {own ? t("recitations.progressInCourseNotStarted") : t("recitations.progressInCourseNotStartedHers")}
        </p>
      ) : stage === "complete" ? (
        <p className="mt-2 text-sm font-semibold" style={{ color: "var(--color-gold-text)" }} data-testid="course-progress-note">
          {own ? t("recitations.progressInCourseDone") : t("recitations.progressInCourseDoneHers")}
        </p>
      ) : null}
      <div className="mt-3 flex flex-wrap gap-x-4 gap-y-1 text-sm text-[var(--color-text-muted)]" data-testid="course-progress-grades">
        <span className="font-medium text-[var(--color-text)]">{t("recitations.progressInCourseGrades")}:</span>
        {GRADE_ORDER.map((g) => (
          <span key={g} className="whitespace-nowrap">
            {t(GRADE_KEYS[g])}: {num(s.grades[g])}
          </span>
        ))}
      </div>
      <p className="mt-3 text-xs text-[var(--color-text-muted)]" data-testid="course-progress-other">
        {t("recitations.otherSurahs", { n: num(s.other) })}
      </p>
    </PageCard>
  );
}
