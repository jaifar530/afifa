// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 (build notes 1.8 W2): a row of filter chips, «كل المقررات» and one
// per مقرر, for lists whose rows span more than one مقرر (change requests).

import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";

export function CourseFilterChips({
  courses,
  value,
  onChange,
  label,
  allLabel,
}: {
  courses: { id: string; name: string }[];
  value: string | null;
  onChange: (id: string | null) => void;
  label: string;
  allLabel: string;
}) {
  const { t } = useTranslation();
  const chip = (on: boolean) =>
    cn(
      "h-9 max-w-full truncate rounded-full border px-4 text-sm",
      on ? "border-primary bg-primary text-primary-foreground" : "border-gray-200 bg-white text-[var(--color-text)]",
    );
  return (
    <div className="flex flex-wrap gap-2" role="group" aria-label={label} data-testid="course-filter">
      <button type="button" aria-pressed={value === null} className={chip(value === null)} onClick={() => onChange(null)}>
        {allLabel}
      </button>
      {courses.map((c) => (
        <button
          key={c.id}
          type="button"
          aria-pressed={value === c.id}
          className={chip(value === c.id)}
          title={t("courses.chip.title", { name: c.name })}
          onClick={() => onChange(c.id)}
        >
          <bdi>{c.name || c.id}</bdi>
        </button>
      ))}
    </div>
  );
}
