// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { getSurahDisplayMeta, getSurahNameWithArabic, QURAN_SURAHS } from "../../lib/quranService";
import { courseSurahOf } from "../../lib/courseSurah";
import type { RecitationGrade } from "../../types";

interface SurahProgressGridProps {
  surahBestGrades: { surah: number; best_grade: string | null }[];
  /**
   * AF-049 (ST2): the سورة of her مقرر. Its square gets a frame, a name for
   * screen readers and a key line under the grid. Without it the grid is
   * exactly as before.
   */
  courseSurah?: number | null;
}

/** The frame around the مقرر's square (on top of its neighbours). */
const COURSE_CELL = "relative z-10 outline-2 outline-offset-1 outline-[var(--color-gold-text)]";

const cellColors: Record<RecitationGrade, string> = {
  excellent: "bg-[#1B5E20] text-white border-[#145a18]",
  good: "bg-[#4CAF50] text-white border-[#43a047]",
  needs_work: "bg-[#F57F17] text-white border-[#e65100]",
  weak: "bg-[#EF5350] text-white border-[#e53935]",
};

function parseGrade(g: string | null | undefined): RecitationGrade | null {
  if (!g) return null;
  if (g === "excellent" || g === "good" || g === "needs_work" || g === "weak") return g;
  return null;
}

export function SurahProgressGrid({ surahBestGrades, courseSurah }: SurahProgressGridProps) {
  const { t, i18n } = useTranslation();
  const [hover, setHover] = useState<number | null>(null);
  const loc = i18n.language === "ar" ? "ar" : i18n.language === "fr" ? "fr" : "en";

  const gradeBySurah = useMemo(() => {
    const m = new Map<number, RecitationGrade | null>();
    for (const x of surahBestGrades) {
      m.set(x.surah, parseGrade(x.best_grade));
    }
    return m;
  }, [surahBestGrades]);

  const ringed = courseSurahOf(courseSurah);

  const coveredSet = useMemo(
    () => new Set(surahBestGrades.map((x) => x.surah)),
    [surahBestGrades],
  );

  return (
    <div>
      <div className="grid w-full grid-cols-[repeat(auto-fit,minmax(28px,1fr))] gap-0.5">
        {QURAN_SURAHS.map((s) => {
          const g = gradeBySurah.get(s.number) ?? null;
          const covered = coveredSet.has(s.number);
          const cls =
            covered && g
              ? cellColors[g]
              : covered
                ? "bg-emerald-200 border-emerald-300 text-emerald-900"
                : "bg-gray-200 border-gray-300 text-gray-600";
          const meta = getSurahDisplayMeta(s.number);
          const nameLine = getSurahNameWithArabic(s.number, loc);
          const revLabel =
            meta?.revelationType === "meccan" ? t("mushaf.meccan") : t("mushaf.medinan");
          const title = meta
            ? `${meta.number}. ${nameLine} · ${t("mushaf.ayahCount", { count: meta.totalAyahs })} · ${revLabel} · ${t("mushaf.revelationOrder")}: ${meta.revelationOrder}${
                g ? ` — ${t(`recitations.${g === "needs_work" ? "needsWork" : g}`)}` : ""
              }`
            : String(s.number);
          const className = `flex h-7 min-h-[28px] min-w-[28px] items-center justify-center rounded border text-[0.65rem] font-semibold transition hover:scale-105 hover:shadow ${cls} ${
            hover === s.number ? "ring-2 ring-[var(--color-primary)]/40" : ""
          }`;
          const isCourse = ringed === s.number;
          return (
            <button
              key={s.number}
              type="button"
              title={title}
              onMouseEnter={() => setHover(s.number)}
              onMouseLeave={() => setHover(null)}
              className={isCourse ? `${className} ${COURSE_CELL}` : className}
              {...(isCourse
                ? { "aria-label": `${title} · ${t("recitations.courseSurah")}`, "data-course-surah": "true" }
                : {})}
            >
              {s.number}
            </button>
          );
        })}
      </div>
      {ringed ? (
        <p className="mt-3 flex items-center gap-2 text-xs text-[var(--color-text-muted)]" data-testid="course-surah-key">
          <span
            aria-hidden
            className={`inline-block h-3 w-3 shrink-0 rounded-sm border border-gray-300 bg-gray-200 ${COURSE_CELL}`}
          />
          <span className="min-w-0 break-words">
            {t("recitations.courseSurah")}: {getSurahNameWithArabic(ringed, loc)}
          </span>
        </p>
      ) : null}
    </div>
  );
}
