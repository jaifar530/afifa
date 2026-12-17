// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase C: the link to «اختاري حلقتك» on a student's home while the
// current مقرر prepares or registers (D22). Nothing otherwise.
// AF-046 (build notes 1.8 W1): with more than one open مقرر the card names her
// مقرر and series when she holds a seat this year («مقرركِ وسلسلتكِ»), else
// lists the open مقررات («اختاري مقرركِ وحلقتكِ»); every link carries
// `?course=`. With one open مقرر it is today's card.
// AF-049 W5 (SM5, M5): under one مقرر a year with two open (this year's and
// next year's) it is the one-مقرر card «اختاري حلقتك», for the مقرر the page
// lands on (her seat's, else the one in registration, else the next to open);
// no «اختاري مقرركِ وحلقتكِ» / «مقرركِ وسلسلتكِ».

import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ListChecks } from "lucide-react";
import { Button } from "../ui/Button";
import {
  chooseSeriesHref,
  courseName,
  isOneCourseMode,
  severalOpen,
  useCurrentCourse,
  useOpenCourses,
  type OpenCourse,
} from "../../data/courses";
import { DEFAULT_TIMEZONE, formatSessionTime } from "../../lib/sessionTime";
import { preferredOpenCourse } from "../../lib/twoYearsOpen";
import { useAuthStore } from "../../stores/authStore";

export function ChooseSeriesHomeCard() {
  const open = useOpenCourses();
  const several = severalOpen(open);
  if (open.isPending) return null;
  if (several && isOneCourseMode(open.data?.parallel_courses, several))
    return <ChooseCard course={preferredOpenCourse(several)} />;
  return several ? <SeveralCard courses={several} /> : <OneCourseCard />;
}

function OneCourseCard() {
  const current = useCurrentCourse();
  return <ChooseCard course={current.data?.course ?? null} />;
}

/** «اختاري حلقتك» for one مقرر, while it prepares or registers. */
function ChooseCard({ course }: { course: { name_ar: string; state: string } | null }) {
  const { t } = useTranslation();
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

function SeveralCard({ courses }: { courses: OpenCourse[] }) {
  const { t, i18n } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const locale = i18n.language || "ar";
  const mine = courses.find((c) => c.my_seat);
  const offered = courses.filter((c) => c.state === "registration" || c.state === "preparing");
  if (!mine && offered.length === 0) return null;
  const when = (iso: string) => formatSessionTime(iso, DEFAULT_TIMEZONE, user?.timezone, locale).primary;
  const state = (c: OpenCourse) =>
    c.state === "registration"
      ? t("courses.choose.state.registration", { date: when(c.registration_closes_at) })
      : t("courses.choose.state.preparing", { date: when(c.registration_opens_at) });
  return (
    <section
      className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[var(--color-primary)]/20 bg-white p-4 shadow-sm"
      data-testid="choose-series-home"
    >
      <div className="flex min-w-0 items-start gap-3">
        <ListChecks className="mt-0.5 h-6 w-6 shrink-0 text-[var(--color-primary)]" aria-hidden />
        <div className="min-w-0">
          <h2 className="text-sm font-semibold text-[var(--color-text)]">
            {mine ? t("courses.choose.home.mineTitle") : t("courses.choose.home.pickTitle")}
          </h2>
          {mine?.my_seat ? (
            <p className="mt-0.5 break-words text-sm text-[var(--color-text-muted)]" data-testid="home-my-seat">
              {t("courses.choose.home.mine", { course: courseName(mine, locale), series: mine.my_seat.room_name })}
            </p>
          ) : (
            <ul className="mt-1 space-y-1" data-testid="home-open-courses">
              {offered.map((c) => (
                <li key={c.id} className="min-w-0 break-words text-sm">
                  <Link to={chooseSeriesHref(c.id, true)} className="text-[var(--color-primary)] hover:underline">
                    {t("courses.choose.home.line", { course: courseName(c, locale), state: state(c) })}
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
      <Button asChild variant={mine ? "secondary" : "primary"} size="sm">
        <Link to={chooseSeriesHref(mine?.id, true)}>
          {mine ? t("courses.choose.home.openMine") : t("courses.choose.home.cta")}
        </Link>
      </Button>
    </section>
  );
}
