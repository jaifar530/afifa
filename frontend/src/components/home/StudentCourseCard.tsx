// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4 (ST1; plan 5.3, 5.4, 4.3; contract 1.1, 5; D16; M8): the card
// «مقرركِ هذا العام» on a student's home, under «ابدئي من هنا». It renders
// only with `course_focus` (an approved seat). The owner settled that the
// weekly grades are the assessment: the card shows the آيات covered, the
// grades inside the سورة and the last grade, and computes no final mark.
//
// States: a مقرر with no سورة (its name only); not started; partly done;
// complete. A finished or archived مقرر stays her card until she has a newer
// seat (D16), titled with its year.

import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { BookOpen } from "lucide-react";
import { Button } from "../ui/Button";
import { chooseSeriesHref, hasDerivedName, surahPlainName } from "../../data/courses";
import {
  focusEnded,
  focusReplacesChooseCard,
  focusStage,
  mushafHrefForSurah,
  surahFocus,
} from "../../lib/courseFocus";
import { formatLocaleNumber } from "../../lib/formatLocaleNumber";
import type { CourseFocus, RecitationGrade } from "../../types";

const GRADE_KEYS: Record<RecitationGrade, string> = {
  excellent: "recitations.excellent",
  good: "recitations.good",
  needs_work: "recitations.needsWork",
  weak: "recitations.weak",
};

const GRADE_ORDER: RecitationGrade[] = ["excellent", "good", "needs_work", "weak"];

export function StudentCourseCard({ focus }: { focus: CourseFocus | null }) {
  const { t, i18n } = useTranslation();
  if (!focus) return null;
  const locale = i18n.language || "ar";
  const num = (n: number) => formatLocaleNumber(n, locale);
  const s = surahFocus(focus);
  const stage = focusStage(focus);
  const ended = focusEnded(focus);
  const surahName = s ? surahPlainName(s.surah, locale) : "";
  const graded = s ? GRADE_ORDER.reduce((sum, g) => sum + s.grades[g], 0) : 0;
  // Not rounded: 1 of 286 must not read 0 %, nor 285 of 286 read 100 %.
  const pct = s ? (s.covered / s.total) * 100 : 0;
  const progressText = s ? t("studentHome.course.progress", { covered: num(s.covered), total: num(s.total), count: s.total }) : "";

  return (
    <section
      className="rounded-xl border border-[var(--color-primary)]/20 bg-white p-4 shadow-sm"
      data-testid="student-course-card"
      data-stage={stage}
    >
      <div className="flex min-w-0 items-start gap-3">
        <BookOpen className="mt-0.5 h-6 w-6 shrink-0 text-[var(--color-primary)]" aria-hidden />
        <div className="min-w-0 flex-1">
          {/* A مقرر with no سورة: its name is the title («مقرركِ هذا العام: …»), or under last year's title. */}
          <h2 className="break-words text-sm font-semibold text-[var(--color-text)]">
            {ended
              ? t("studentHome.course.titleEnded", { year: focus.academic_year })
              : s
                ? t("studentHome.course.title")
                : t("studentHome.course.noSurah", { course: focus.course_name })}
          </h2>
          {s ? (
            <>
              <p className="mt-1 break-words text-lg font-bold text-[var(--color-text)]" data-testid="course-card-surah">
                {t("studentHome.course.surah", { surah: surahName })}
              </p>
              {hasDerivedName({ name_ar: focus.course_name, surah: s.surah }) ? null : (
                <p className="break-words text-sm text-[var(--color-text-muted)]" data-testid="course-card-name">
                  {focus.course_name}
                </p>
              )}
              <p className="mt-0.5 break-words text-sm text-[var(--color-text-muted)]" data-testid="course-card-assessment">
                {ended
                  ? t("studentHome.course.assessmentEnded", { surah: surahName })
                  : t("studentHome.course.assessment", { surah: surahName })}
              </p>
            </>
          ) : ended ? (
            <p className="mt-1 break-words text-sm text-[var(--color-text)]" data-testid="course-card-name">
              {focus.course_name}
            </p>
          ) : null}
          {focus.room_name ? (
            <p className="mt-0.5 break-words text-xs text-[var(--color-text-muted)]">
              {t("studentHome.course.series", { series: focus.room_name })}
            </p>
          ) : null}
        </div>
      </div>

      {s ? (
        <div className="mt-3 space-y-2">
          <div
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={s.total}
            aria-valuenow={s.covered}
            aria-valuetext={progressText}
            aria-label={t("recitations.ayahsOfSurah", { surah: surahName })}
            className="h-2.5 w-full overflow-hidden rounded-full bg-gray-100"
          >
            <div className="h-full rounded-full bg-[var(--color-primary)]" style={{ width: `${pct}%` }} />
          </div>
          <p className="break-words text-sm" data-testid="course-card-progress">
            <span className="font-semibold text-[var(--color-text)]">{progressText}</span>
            {s.lastGrade ? (
              <span className="text-[var(--color-text-muted)]">
                {" · "}
                {t("studentHome.course.lastGrade", { grade: t(GRADE_KEYS[s.lastGrade]) })}
              </span>
            ) : null}
          </p>
          {stage === "notStarted" ? (
            <p className="text-sm text-[var(--color-text-muted)]" data-testid="course-card-note">
              {t("studentHome.course.notStarted")}
            </p>
          ) : stage === "complete" ? (
            <p className="text-sm font-semibold" style={{ color: "var(--color-gold-text)" }} data-testid="course-card-note">
              {t("studentHome.course.done")}
            </p>
          ) : null}
          {graded > 0 ? (
            <p className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-[var(--color-text-muted)]" data-testid="course-card-grades">
              <span>{t("studentHome.course.grades")}:</span>
              {GRADE_ORDER.map((g) => (
                <span key={g} className="whitespace-nowrap">
                  {t(GRADE_KEYS[g])} {num(s.grades[g])}
                </span>
              ))}
            </p>
          ) : null}
          <p className="text-xs text-[var(--color-text-muted)]">{t("studentHome.course.others")}</p>
        </div>
      ) : null}

      {s || focusReplacesChooseCard(focus) ? (
        <div className="mt-3 flex flex-wrap gap-2">
          {s ? (
            <Button asChild variant="secondary" size="sm">
              <Link to={mushafHrefForSurah(s.surah)}>{t("studentHome.course.openSurah")}</Link>
            </Button>
          ) : null}
          {/* M8: the choose card steps aside while her مقرر is offered; she may still move or leave from here. */}
          {focusReplacesChooseCard(focus) ? (
            <Button asChild variant="ghost" size="sm">
              <Link to={chooseSeriesHref(focus.course_id, true)}>{t("courses.choose.home.openMine")}</Link>
            </Button>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
