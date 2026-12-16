// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046: a small chip with a مقرر's name (shown only when the rows in hand
// span more than one مقرر; see `lib/courseChips.ts`).

import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";

export function CourseChip({ name, className }: { name: string | null | undefined; className?: string }) {
  const { t } = useTranslation();
  const label = name?.trim();
  if (!label) return null;
  return (
    <span
      className={cn(
        "inline-flex max-w-full items-center truncate rounded-full border border-emerald-200 bg-emerald-50 px-2 py-0.5 text-[0.7rem] font-medium text-emerald-900",
        className,
      )}
      title={t("courses.chip.title", { name: label })}
      data-testid="course-chip"
    >
      <bdi className="truncate">{label}</bdi>
    </span>
  );
}
