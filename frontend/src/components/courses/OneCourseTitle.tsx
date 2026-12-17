// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W2 (D5, ST3, T6): the title of the one-مقرر card on «اختاري حلقتكِ»
// and «أضيفي حلقاتكِ»: «مقرر سورة الملك · عدد آياتها ٣٠». A custom name stays
// as stored with the سورة on a line under it («سورة الملك · عدد آياتها ٣٠»); a
// مقرر with no سورة shows its name only. Then the description the admin typed
// for the students (M6, M14), when there is one.

import { useTranslation } from "react-i18next";
import {
  courseDescription,
  courseTitle,
  hasDerivedName,
  surahAyahs,
  surahNumberOf,
  surahPlainName,
} from "../../data/courses";
import { formatLocaleNumber } from "../../lib/formatLocaleNumber";

export interface OneCourseTitleCourse {
  name_ar: string;
  name_en?: string | null;
  surah?: number | null;
  ayahs_total?: number | null;
}

export function OneCourseTitle({
  course,
  description,
}: {
  course: OneCourseTitleCourse;
  /** Where the description comes from (the course itself, or its entry in the open list). */
  description?: { description_ar?: string | null; description_en?: string | null } | null;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.language || "ar";
  const surah = surahNumberOf(course.surah);
  const total = surah ? (course.ayahs_total ?? surahAyahs(surah)) : null;
  const n = total ? formatLocaleNumber(total, locale) : null;
  const derived = hasDerivedName(course);
  const text = description ? courseDescription(description, locale) : null;
  return (
    <>
      <h2 className="break-words text-lg font-semibold text-[var(--color-text)]" data-testid="one-course-title">
        {courseTitle(t, course, locale)}
        {n && derived ? (
          <span className="font-normal text-[var(--color-text-muted)]">
            {" · "}
            {t("courses.oneCourse.ayahs", { n })}
          </span>
        ) : null}
      </h2>
      {surah && n && !derived ? (
        <p className="mt-0.5 break-words text-sm text-[var(--color-text-muted)]" data-testid="one-course-surah">
          {t("courses.fields.surahLine", { surah: surahPlainName(surah, locale), n })}
        </p>
      ) : null}
      {text ? (
        <p className="mt-1 break-words text-sm text-[var(--color-text-muted)]" data-testid="one-course-description">
          {text}
        </p>
      ) : null}
    </>
  );
}
