// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase C: the link to «اختاري حلقتك» on a student's home while the
// current مقرر prepares or registers (D22). Nothing otherwise.

import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ListChecks } from "lucide-react";
import { Button } from "../ui/Button";
import { useCurrentCourse } from "../../data/courses";

export function ChooseSeriesHomeCard() {
  const { t } = useTranslation();
  const current = useCurrentCourse();
  const course = current.data?.course ?? null;
  if (!course || (course.state !== "registration" && course.state !== "preparing")) return null;
  const open = course.state === "registration";
  return (
    <section
      className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[var(--color-primary)]/20 bg-white p-4 shadow-sm"
      data-testid="choose-series-home"
    >
      <div className="flex min-w-0 items-start gap-3">
        <ListChecks className="mt-0.5 h-6 w-6 shrink-0 text-[var(--color-primary)]" aria-hidden />
        <div className="min-w-0">
          <h2 className="text-sm font-semibold text-[var(--color-text)]">{t("courses.choose.home.title")}</h2>
          <p className="mt-0.5 break-words text-sm text-[var(--color-text-muted)]">
            {open
              ? t("courses.choose.home.open", { course: course.name_ar })
              : t("courses.choose.home.notOpen", { course: course.name_ar })}
          </p>
        </div>
      </div>
      <Button asChild variant={open ? "primary" : "secondary"} size="sm">
        <Link to="/choose-series">{t("courses.choose.home.cta")}</Link>
      </Button>
    </section>
  );
}
