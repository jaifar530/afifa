// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D (D35): «حضور لم يؤخذ» for a مشرفة (her أميرات) and the
// admin (everyone). The open حلقات grouped by أميرة with their age, then the
// current مقرر's overview: per أميرة on time / late / open / «لم تُعقد», the
// attendance rate of each series, and students absent three times in a row.
// AF-046 (build notes 1.8 W2): with more than one open مقرر, a row of chips
// (one per open مقرر) above the summary picks the مقرر it reads, and each open
// حلقة names its مقرر. With one, the page is today's.

import { useState } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { EmptyState } from "../../components/ui/EmptyState";
import { ClipboardCheck } from "lucide-react";
import { groupByTeacher, useAttendanceOverview, useOpenAttendance } from "../../data/attendance";
import { courseName, severalOpen, useOpenCourses } from "../../data/courses";
import { CourseChip } from "../../components/courses/CourseChip";
import { cn } from "@/lib/utils";
import { formatAgeMinutes, formatDayTime } from "../../components/attendance/format";
import { sheetLabel } from "../../components/attendance/AttendanceSheetPanel";
import { useGuidance } from "../../data/guidance";

export function AttendanceOpenPage() {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const open = useOpenAttendance();
  const guidance = useGuidance();
  const several = severalOpen(useOpenCourses());
  // null: the server's default (the current مقرر), as today.
  const [courseId, setCourseId] = useState<string | null>(null);
  const overview = useAttendanceOverview(several ? courseId : null);
  const groups = groupByTeacher(open.data ?? []);
  const ov = overview.data;

  const facts = guidance.data ?? null;
  const nothingHeldYet = !!facts?.scope && facts.scope.sessions_completed === 0;
  return (
    <PageShell
      helpScreen="attendance-open" title={t("attendance.open.title")} description={t("attendance.open.subtitle")} contentClassName="space-y-6">
      <PageCard>
        <h2 className="text-lg font-semibold">{t("attendance.open.listTitle", { count: open.data?.length ?? 0 })}</h2>
        {open.isPending ? (
          <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
        ) : open.isError ? (
          <p role="alert" className="mt-3 text-sm text-red-700">
            {t("attendance.errors.load")}
          </p>
        ) : groups.length === 0 ? (
          <EmptyState
            className="mt-2 border-0 bg-transparent py-8"
            icon={<ClipboardCheck className="h-10 w-10" />}
            title={t("attendance.open.empty")}
            // AF-050 (plan 4.6): before any حلقة has ended, "nothing open" is not "all done".
            description={nothingHeldYet ? t("guidance.empty.attendanceNothingYet") : undefined}
          />
        ) : (
          <div className="mt-3 space-y-4" data-testid="open-groups">
            {groups.map((g) => (
              <section key={g.teacherId} data-testid={`open-group-${g.teacherId}`}>
                <h3 className="font-medium">
                  <bdi>{g.name}</bdi>{" "}
                  <span className="text-sm text-[var(--color-text-muted)]">({g.items.length})</span>
                </h3>
                <ul className="mt-2 divide-y divide-border rounded-xl border border-border">
                  {g.items.map((s) => (
                    <li key={s.session_id} className="flex flex-wrap items-center gap-x-3 gap-y-1 p-3 text-sm">
                      <Link className="font-medium text-primary underline-offset-2 hover:underline" to={`/sessions/${s.session_id}/attendance`}>
                        <bdi>{s.room_name}</bdi> · <bdi>{sheetLabel(t, s.title, s.sequence_no)}</bdi>
                      </Link>
                      {several ? <CourseChip name={s.course_name} /> : null}
                      <span className="text-xs text-[var(--color-text-muted)]">
                        {formatDayTime(s.scheduled_at, s.timezone, lang)}
                      </span>
                      <span className="text-xs text-[var(--color-text-muted)]">
                        {t("attendance.open.age", { age: formatAgeMinutes(s.age_minutes, lang) })}
                      </span>
                      <span className="text-xs text-[var(--color-text-muted)]">
                        {t("attendance.open.students", { count: s.students })}
                      </span>
                      {s.reminder_sent_at ? (
                        <span className="rounded-full bg-muted px-2 py-0.5 text-xs">{t("attendance.open.reminded")}</span>
                      ) : null}
                      {s.supervisor_told_at ? (
                        <span className="rounded-full bg-amber-100 px-2 py-0.5 text-xs text-amber-900">
                          {t(s.notice_to === "admins" ? "attendance.open.toldAdmins" : "attendance.open.told")}
                        </span>
                      ) : null}
                    </li>
                  ))}
                </ul>
              </section>
            ))}
          </div>
        )}
      </PageCard>

      {several ? (
        <div className="flex flex-wrap gap-2" role="group" aria-label={t("attendance.open.courseChips")} data-testid="course-chips">
          {several.map((c) => {
            const on = (courseId ?? ov?.course?.id) === c.id;
            return (
              <button
                key={c.id}
                type="button"
                aria-pressed={on}
                className={cn(
                  "h-9 max-w-full truncate rounded-full border px-4 text-sm",
                  on ? "border-primary bg-primary text-primary-foreground" : "border-gray-200 bg-white text-[var(--color-text)]",
                )}
                onClick={() => setCourseId(c.id)}
              >
                <bdi>{courseName(c, lang)}</bdi>
              </button>
            );
          })}
        </div>
      ) : null}

      {ov?.course ? (
        <>
          <PageCard>
            <h2 className="text-lg font-semibold">{t("attendance.overview.teachersTitle")}</h2>
            <p className="mt-1 text-sm text-[var(--color-text-muted)]">
              <bdi>{ov.course.name_ar}</bdi> · {t("attendance.overview.teachersHint")}
            </p>
            {ov.teachers.length === 0 ? (
              <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("attendance.overview.none")}</p>
            ) : (
              <ul className="mt-3 space-y-2" data-testid="overview-teachers">
                {ov.teachers.map((tr) => (
                  <li key={tr.teacher_id} className="rounded-xl border border-border p-3">
                    <p className="font-medium">
                      <bdi>{tr.full_name || tr.name}</bdi>
                    </p>
                    <dl className="mt-2 grid grid-cols-4 gap-1 text-center text-xs">
                      {(
                        [
                          ["onTime", tr.on_time],
                          ["late", tr.late],
                          ["open", tr.open],
                          ["notHeld", tr.not_held],
                        ] as const
                      ).map(([k, n]) => (
                        <div key={k} className="rounded-lg bg-muted/50 p-1.5">
                          <dt className="text-[var(--color-text-muted)]">{t(`attendance.overview.${k}`)}</dt>
                          <dd className="text-base font-semibold">{n}</dd>
                        </div>
                      ))}
                    </dl>
                  </li>
                ))}
              </ul>
            )}
          </PageCard>

          <PageCard>
            <h2 className="text-lg font-semibold">{t("attendance.overview.seriesTitle")}</h2>
            <p className="mt-1 text-sm text-[var(--color-text-muted)]">
              {t("attendance.overview.seriesHint", { percent: ov.course.attendance_certificate_percent })}
            </p>
            {ov.series.length === 0 ? (
              <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("attendance.overview.none")}</p>
            ) : (
              <ul className="mt-3 divide-y divide-border" data-testid="overview-series">
                {ov.series.map((s) => (
                  <li key={s.room_id} className="flex flex-wrap items-baseline justify-between gap-2 py-2 text-sm">
                    <span>
                      <bdi className="font-medium">{s.name}</bdi>{" "}
                      <span className="text-xs text-[var(--color-text-muted)]">
                        · <bdi>{s.teacher_name}</bdi> · {t("attendance.overview.held", { count: s.held })}
                      </span>
                    </span>
                    <span className="font-semibold">
                      {s.percent === null ? "—" : t("attendance.overview.percent", { percent: s.percent })}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </PageCard>

          <PageCard>
            <h2 className="text-lg font-semibold">{t("attendance.overview.absencesTitle")}</h2>
            {ov.absences.length === 0 ? (
              <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("attendance.overview.noAbsences")}</p>
            ) : (
              <ul className="mt-3 divide-y divide-border" data-testid="overview-absences">
                {ov.absences.map((a) => (
                  <li key={`${a.student_id}-${a.room_id}`} className="py-2 text-sm">
                    <span className="font-medium">
                      <bdi>{a.full_name || a.name}</bdi>
                    </span>{" "}
                    <span className="text-xs text-[var(--color-text-muted)]">
                      · <bdi>{a.room_name ?? ""}</bdi> · {t("attendance.overview.streak", { count: a.streak })}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </PageCard>
        </>
      ) : null}
    </PageShell>
  );
}
