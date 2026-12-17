// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 (A1, WZ1): the سورة of a مقرر, picked from the 114 (`SurahPicker`,
// used as it is), with «سورة الملك · عدد آياتها ٣٠» and «سيظهر باسم: مقرر سورة
// الملك». Under "several" (D7, D25) an optional custom name; while it is
// filled the مقرر shows under that name. Shared by the wizard's step 2 and the
// edit form on the مقرر page.

import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { SurahPicker } from "../../recitations/SurahPicker";
import { surahAyahs, surahCourseTitle, surahNumberOf, surahPlainName } from "../../../data/courses";
import { formatLocaleNumber } from "../../../lib/formatLocaleNumber";

const inputClass =
  "h-11 w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 text-base text-[var(--color-text)] md:text-sm";

export interface SurahFieldProps {
  label: string;
  value: number | null;
  onChange: (surah: number) => void;
  /** Under "several" only: the custom name box (D7). */
  customName?: string;
  onCustomName?: (name: string) => void;
  /** Lines under the picker (e.g. «سورة العام الماضي: …», a warning). */
  children?: ReactNode;
  disabled?: boolean;
}

/** «سورة الملك · عدد آياتها ٣٠» for a سورة in the interface language. */
export function SurahLine({ surah }: { surah: number }) {
  const { t, i18n } = useTranslation();
  const n = surahAyahs(surah) ?? 0;
  return (
    <p className="text-sm font-medium text-[var(--color-text)]" data-testid="surah-line">
      {t("courses.fields.surahLine", { surah: surahPlainName(surah, i18n.language), n: formatLocaleNumber(n, i18n.language) })}
    </p>
  );
}

export function SurahField({ label, value, onChange, customName, onCustomName, children, disabled }: SurahFieldProps) {
  const { t, i18n } = useTranslation();
  const labelId = useId();
  const customId = useId();
  const surah = surahNumberOf(value);
  const custom = customName?.trim() ?? "";
  return (
    <div className="min-w-0 space-y-2" role="group" aria-labelledby={labelId} data-testid="surah-field">
      <p id={labelId} className="text-sm font-medium text-[var(--color-text)]">
        {label}
      </p>
      <SurahPicker
        value={surah}
        onChange={(n) => n !== null && onChange(n)}
        riwaya="hafs"
        disabled={disabled}
        placeholder={t("courses.fields.surahPlaceholder")}
      />
      {surah !== null ? (
        <div className="space-y-0.5">
          <SurahLine surah={surah} />
          {!custom ? (
            <p className="break-words text-sm text-[var(--color-text-muted)]" data-testid="surah-will-show">
              {t("courses.fields.willShow", { title: surahCourseTitle(t, surah, i18n.language) })}
            </p>
          ) : null}
        </div>
      ) : null}
      {children}
      {onCustomName ? (
        <div className="pt-1">
          <label htmlFor={customId} className="block text-sm font-medium text-[var(--color-text)]">
            {t("courses.fields.customName")}
          </label>
          <input
            id={customId}
            className={`${inputClass} mt-1`}
            dir="rtl"
            maxLength={120}
            value={customName ?? ""}
            disabled={disabled}
            onChange={(e) => onCustomName(e.target.value)}
            aria-describedby={`${customId}-help`}
            data-testid="custom-name"
          />
          <p id={`${customId}-help`} className="mt-1 text-xs text-[var(--color-text-muted)]">
            {t("courses.fields.customNameHelp")}
          </p>
        </div>
      ) : null}
    </div>
  );
}
