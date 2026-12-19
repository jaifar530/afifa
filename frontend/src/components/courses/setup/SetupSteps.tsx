// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 (WZ1, plan 4.5): the five steps of «إعداد مقرر العام». Each step is
// one column at 360 px; the page holds the state, the navigation and step 5's
// requests (`pages/admin/CourseSetupPage.tsx`).

import { useState, type ReactNode } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";
import { BreaksEditor, NewYearStep, courseInputClass } from "../CourseForm";
import { SurahField, SurahLine } from "./SurahField";
import { AttendanceValuesFields, VALUE_LABELS, type AttendanceValues } from "./AttendanceValuesFields";
import {
  courseDay,
  courseTitle,
  suggestNextYearName,
  surahCourseTitle,
  surahNumberOf,
  surahPlainName,
  yearKey,
  type AcademicYear,
  type Course,
  type CourseValueKey,
} from "../../../data/courses";
import { useLocaleDate } from "../../../hooks/useLocaleDate";
import { listTimezoneOptions, localInputToUtc } from "../../../lib/sessionTime";
import { lastDayToAdd, type SetupDraft, type SetupStart, type SetupStep } from "./setupState";

const labelClass = "block min-w-0 text-sm font-medium text-[var(--color-text)]";

export interface StepContext {
  draft: SetupDraft;
  update: (patch: Partial<SetupDraft>) => void;
  one: boolean;
  /** The server's one-مقرر rule is on (the setting is one, whatever the
   * layout): a year that has its مقرر stops step 1, no same-year copy. */
  oneRule: boolean;
  years: AcademicYear[];
  courses: Course[];
  /** The chosen year (an existing one, or a new name made at step 5). */
  year: { id: string | null; name: string } | null;
  /** The non-archived مقررات of the chosen year. */
  yearCourses: Course[];
  lastCourse: Course | null;
  /** «البدء من» as it applies (a missing source falls back to fresh). */
  start: SetupStart;
  source: Course | null;
}

/** A radio row: one tap target, the text wraps. */
function Choice({
  name,
  checked,
  onChange,
  children,
  testId,
}: {
  name: string;
  checked: boolean;
  onChange: () => void;
  children: ReactNode;
  testId?: string;
}) {
  return (
    <label
      className={`flex min-w-0 cursor-pointer items-start gap-3 rounded-xl border p-3 text-sm ${
        checked ? "border-[var(--color-primary)] bg-[var(--color-primary)]/5" : "border-gray-200 bg-white"
      }`}
      data-testid={testId}
    >
      <input type="radio" name={name} className="mt-1 shrink-0" checked={checked} onChange={onChange} />
      <span className="min-w-0 flex-1 break-words">{children}</span>
    </label>
  );
}

// ─── Step 1: the year and «البدء من» ──────────────────────────────────────

export function YearStep({ ctx, onPickYear }: { ctx: StepContext; onPickYear: (y: { id: string | null; name: string }) => void }) {
  const { t, i18n } = useTranslation();
  const { draft, update, oneRule, years, courses, year, yearCourses, lastCourse, start } = ctx;
  const [newOpen, setNewOpen] = useState(false);
  const newest = years[0]?.name;
  const suggestion = newest ? suggestNextYearName(newest) : null;
  const suggested = suggestion && !years.some((y) => yearKey(y.name) === yearKey(suggestion)) ? suggestion : "";
  const stopped = oneRule && yearCourses.length > 0 ? yearCourses[0]! : null;
  const sameYear = !oneRule ? yearCourses : [];

  return (
    <div className="space-y-4">
      <fieldset className="min-w-0 space-y-2">
        <legend className="mb-2 text-base font-semibold text-[var(--color-text)]">{t("courses.setup.year.question")}</legend>
        {years.length === 0 && !draft.newYearName ? (
          <p className="text-sm text-[var(--color-text-muted)]">{t("courses.years.existingNone")}</p>
        ) : null}
        {years.map((y) => {
          const inYear = coursesOfYearNames(courses, y, t, i18n.language);
          return (
            <Choice key={y.id} name="setup-year" checked={draft.yearId === y.id} onChange={() => onPickYear({ id: y.id, name: y.name })} testId="setup-year">
              <span className="font-medium">{y.name}</span>
              {inYear ? <span className="block text-xs text-[var(--color-text-muted)]">{t("courses.setup.several.inYear", { list: inYear })}</span> : null}
            </Choice>
          );
        })}
        {draft.newYearName ? (
          <Choice name="setup-year" checked={draft.yearId === null} onChange={() => onPickYear({ id: null, name: draft.newYearName! })} testId="setup-year-new">
            {t("courses.setup.year.newPending", { name: draft.newYearName })}
          </Choice>
        ) : null}
        {newOpen ? (
          <NewYearStep
            years={years}
            initialName={suggested}
            onPicked={(y) => {
              setNewOpen(false);
              onPickYear({ id: y.id, name: y.name });
            }}
            onConfirmName={(name) => {
              setNewOpen(false);
              update({ newYearName: name });
              onPickYear({ id: null, name });
            }}
            onCancel={() => setNewOpen(false)}
          />
        ) : (
          <Button type="button" variant="outline" size="sm" onClick={() => setNewOpen(true)} data-testid="new-year-open">
            {t("courses.years.new")}
          </Button>
        )}
      </fieldset>

      {stopped ? (
        <div className="space-y-2 rounded-xl border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900" role="alert" data-testid="year-has-course">
          <p className="break-words font-medium">{t("courses.setup.year.hasCourse", { course: courseTitle(t, stopped, i18n.language) })}</p>
          <Link className="inline-block font-semibold underline underline-offset-2" to={`/admin/courses/${stopped.id}`}>
            {t("courses.setup.year.openCourse")}
          </Link>
        </div>
      ) : year ? (
        <fieldset className="min-w-0 space-y-2" data-testid="setup-start">
          <legend className="mb-2 text-sm font-semibold text-[var(--color-text)]">{t("courses.setup.year.startFrom")}</legend>
          {lastCourse ? (
            <Choice name="setup-start" checked={start === "last"} onChange={() => update({ start: "last", sourceId: lastCourse.id })} testId="start-last">
              <span className="font-medium">
                {t("courses.setup.year.fromLast", { course: courseTitle(t, lastCourse, i18n.language), year: lastCourse.academic_year })}
              </span>
              <span className="block text-xs text-[var(--color-text-muted)]">{t("courses.setup.year.fromLastHelp")}</span>
            </Choice>
          ) : null}
          {sameYear.length > 0 ? (
            <Choice
              name="setup-start"
              checked={start === "same"}
              onChange={() => update({ start: "same", sourceId: sameYear.some((c) => c.id === draft.sourceId) ? draft.sourceId : sameYear[0]!.id })}
              testId="start-same"
            >
              <span className="font-medium">{t("courses.setup.several.fromSameYear")}</span>
            </Choice>
          ) : null}
          {start === "same" && sameYear.length > 1 ? (
            <label className={labelClass}>
              {t("courses.setup.several.sourceInYear")}
              <select
                className={`${courseInputClass} mt-1`}
                value={ctx.source?.id ?? ""}
                onChange={(e) => update({ sourceId: e.target.value })}
                data-testid="same-source"
              >
                {sameYear.map((c) => (
                  <option key={c.id} value={c.id}>
                    {courseTitle(t, c, i18n.language)}
                  </option>
                ))}
              </select>
            </label>
          ) : null}
          <Choice name="setup-start" checked={start === "fresh"} onChange={() => update({ start: "fresh", sourceId: null })} testId="start-fresh">
            <span className="font-medium">{t("courses.setup.year.fresh")}</span>
            <span className="block text-xs text-[var(--color-text-muted)]">{t("courses.setup.year.freshHelp")}</span>
          </Choice>
        </fieldset>
      ) : null}
    </div>
  );
}

/** «سورة الملك، سورة مريم» for the non-archived مقررات of a year, or "". */
function coursesOfYearNames(courses: Course[], y: AcademicYear, t: (k: string, o?: Record<string, unknown>) => string, locale: string): string {
  return courses
    .filter((c) => (c.academic_year_id ? c.academic_year_id === y.id : yearKey(c.academic_year) === yearKey(y.name)))
    .filter((c) => c.state !== "archived" && !c.archived_at)
    .map((c) => courseTitle(t, c, locale))
    .join("، ");
}

// ─── Step 2: the سورة ─────────────────────────────────────────────────────

export function SurahStep({ ctx }: { ctx: StepContext }) {
  const { t, i18n } = useTranslation();
  const { draft, update, one, yearCourses, lastCourse } = ctx;
  const lastSurah = surahNumberOf(lastCourse?.surah);
  const sameSurah = !one && draft.surah !== null ? yearCourses.find((c) => surahNumberOf(c.surah) === draft.surah) : undefined;
  const [open, setOpen] = useState(Boolean(draft.descriptionAr || draft.descriptionEn));
  return (
    <div className="space-y-4">
      <SurahField
        label={t("courses.setup.surah.choose")}
        value={draft.surah}
        onChange={(surah) => update({ surah, suggestedSurah: null })}
        {...(one ? {} : { customName: draft.customName, onCustomName: (customName: string) => update({ customName }) })}
      >
        {lastSurah !== null ? (
          <p className="text-sm text-[var(--color-text-muted)]" data-testid="last-year-surah">
            {t("courses.setup.surah.lastYear", { surah: surahPlainName(lastSurah, i18n.language) })}
          </p>
        ) : null}
        {/* AF-052 (fix 2): the suggested سورة, while she has not picked one. */}
        {lastSurah !== null && draft.suggestedSurah !== null && draft.surah === draft.suggestedSurah ? (
          <p className="text-sm text-[var(--color-text-muted)]" data-testid="suggested-surah">
            {t("courses.setup.surah.suggested", {
              surah: surahPlainName(draft.suggestedSurah, i18n.language),
              last: surahPlainName(lastSurah, i18n.language),
            })}
          </p>
        ) : null}
        {sameSurah ? (
          <p className="rounded-xl bg-amber-50 p-2 text-sm text-amber-900" role="note" data-testid="same-surah">
            {t("courses.setup.several.sameSurah", { surah: surahPlainName(draft.surah!, i18n.language) })}
          </p>
        ) : null}
      </SurahField>
      <details className="rounded-xl border border-gray-100 p-3" open={open} onToggle={(e) => setOpen((e.target as HTMLDetailsElement).open)}>
        <summary className="cursor-pointer text-sm font-medium text-[var(--color-text)]">{t("courses.setup.surah.description")}</summary>
        <div className="mt-2 space-y-3">
          <label className={labelClass}>
            <span className="sr-only">{t("courses.setup.surah.description")}</span>
            <textarea
              className={`${courseInputClass} h-auto py-2`}
              dir="rtl"
              rows={2}
              maxLength={300}
              value={draft.descriptionAr}
              onChange={(e) => update({ descriptionAr: e.target.value })}
              data-testid="setup-description"
            />
          </label>
          {one ? null : (
            <label className={labelClass}>
              {t("courses.setup.surah.descriptionEn")}
              <textarea
                className={`${courseInputClass} mt-1 h-auto py-2`}
                dir="ltr"
                rows={2}
                maxLength={300}
                value={draft.descriptionEn}
                onChange={(e) => update({ descriptionEn: e.target.value })}
                data-testid="setup-description-en"
              />
            </label>
          )}
        </div>
      </details>
    </div>
  );
}

// ─── Step 3: calendar and registration ────────────────────────────────────

export function CalendarStep({ ctx }: { ctx: StepContext }) {
  const { t } = useTranslation();
  const { medium } = useLocaleDate();
  const { draft, update, start, lastCourse } = ctx;
  const lastDay = lastDayToAdd(draft);
  const stillRuns =
    lastCourse && lastCourse.published_at && !lastCourse.archived_at && ["preparing", "registration", "running"].includes(lastCourse.state)
      ? lastCourse
      : null;
  return (
    <div className="space-y-4">
      {start === "last" && draft.filledFrom?.startsWith("last:") ? (
        <p className="rounded-xl bg-[#E8F5E9] p-3 text-sm text-[#1B5E20]" data-testid="dates-moved">
          {t("courses.setup.calendar.moved")}
        </p>
      ) : null}
      {stillRuns ? (
        <p className="rounded-xl bg-amber-50 p-3 text-sm text-amber-900" role="note" data-testid="last-still-runs">
          {t("courses.setup.calendar.lastStillRuns", { year: stillRuns.academic_year, date: medium(courseDay(stillRuns.teaching_ends_on)) })}
        </p>
      ) : null}
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label className={labelClass}>
          {t("courses.fields.registrationOpens")}
          <input type="datetime-local" className={`${courseInputClass} mt-1`} value={draft.regOpens} onChange={(e) => update({ regOpens: e.target.value })} />
        </label>
        <label className={labelClass}>
          {t("courses.fields.registrationCloses")}
          <input type="datetime-local" className={`${courseInputClass} mt-1`} value={draft.regCloses} onChange={(e) => update({ regCloses: e.target.value })} />
        </label>
        <label className={labelClass}>
          {t("courses.fields.teachingFrom")}
          <input type="date" className={`${courseInputClass} mt-1`} value={draft.teachFrom} onChange={(e) => update({ teachFrom: e.target.value })} />
        </label>
        <label className={labelClass}>
          {t("courses.fields.teachingTo")}
          <input type="date" className={`${courseInputClass} mt-1`} value={draft.teachTo} onChange={(e) => update({ teachTo: e.target.value })} />
        </label>
      </div>
      {lastDay ? (
        <p className="text-sm font-medium text-[var(--color-text)]" data-testid="last-day-to-add">
          {t("courses.setup.calendar.lastDayToAdd", { date: medium(courseDay(lastDay)) })}
        </p>
      ) : null}
      <BreaksEditor breaks={draft.breaks} onChange={(breaks) => update({ breaks })} />
      <details className="rounded-xl border border-gray-100 p-3">
        <summary className="cursor-pointer text-sm font-medium text-[var(--color-text)]">
          {t("courses.setup.calendar.zone", { zone: draft.timezone })}
        </summary>
        <label className={`${labelClass} mt-2`}>
          {t("courses.fields.timezone")}
          <select className={`${courseInputClass} mt-1`} value={draft.timezone} onChange={(e) => update({ timezone: e.target.value })}>
            {listTimezoneOptions().map((z) => (
              <option key={z} value={z}>
                {z}
              </option>
            ))}
          </select>
        </label>
        <p className="mt-1 text-xs text-[var(--color-text-muted)]">{t("courses.fields.timesInZone", { zone: draft.timezone })}</p>
      </details>
    </div>
  );
}

// ─── Step 4: the values ───────────────────────────────────────────────────

const SERIES_KEYS: CourseValueKey[] = ["default_capacity", "default_duration_minutes", "meet_min_presence_percent"];

export function ValuesStep({ ctx }: { ctx: StepContext }) {
  const { t } = useTranslation();
  const { draft, update, one, start } = ctx;
  const attendance = draft.values as unknown as AttendanceValues;
  return (
    <div className="space-y-4">
      <p
        className={`rounded-xl p-3 text-sm ${start === "fresh" ? "bg-gray-50 text-[var(--color-text-muted)]" : "bg-[#E8F5E9] text-[#1B5E20]"}`}
        data-testid="values-origin"
      >
        {start === "last" ? t("courses.setup.values.copied") : start === "same" ? t("courses.setup.values.copiedSameYear") : t("courses.setup.values.defaults")}
      </p>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        {SERIES_KEYS.map((k) => (
          <label key={k} className={labelClass}>
            {t(VALUE_LABELS[k])}
            <input
              type="number"
              inputMode="numeric"
              className={`${courseInputClass} mt-1 sm:max-w-40`}
              value={draft.values[k]}
              onChange={(e) => update({ values: { ...draft.values, [k]: e.target.value } })}
              data-testid={`value-${k}`}
            />
          </label>
        ))}
      </div>
      <AttendanceValuesFields values={attendance} onChange={(v) => update({ values: { ...draft.values, ...v } })} />
      {one ? null : (
        <label className={labelClass}>
          {t("courses.fields.sortOrder")}
          <input
            type="number"
            inputMode="numeric"
            className={`${courseInputClass} mt-1 sm:max-w-40`}
            value={draft.sortOrder}
            onChange={(e) => update({ sortOrder: e.target.value })}
          />
          <span className="mt-1 block text-xs font-normal text-[var(--color-text-muted)]">{t("courses.fields.sortOrderHelp")}</span>
        </label>
      )}
      {start === "last" ? (
        <label className="flex min-w-0 items-start gap-3 rounded-xl border border-gray-200 p-3 text-sm" data-testid="copy-series">
          <input type="checkbox" className="mt-1 shrink-0" checked={draft.copySeries} onChange={(e) => update({ copySeries: e.target.checked })} />
          <span className="min-w-0">
            <span className="block font-medium text-[var(--color-text)]">{t("courses.setup.values.copySeries")}</span>
            <span className="block text-xs text-[var(--color-text-muted)]">{t("courses.setup.values.copySeriesHelp")}</span>
          </span>
        </label>
      ) : null}
    </div>
  );
}

// ─── Step 5: review ───────────────────────────────────────────────────────

function Pair({ label, children, testId }: { label: string; children: ReactNode; testId?: string }) {
  return (
    <div className="min-w-0" data-testid={testId}>
      <dt className="text-xs text-[var(--color-text-muted)]">{label}</dt>
      <dd className="break-words text-sm text-[var(--color-text)]">{children}</dd>
    </div>
  );
}

function ReviewGroup({ step, title, onEdit, children }: { step: SetupStep; title: string; onEdit: (s: SetupStep) => void; children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <section className="rounded-xl border border-gray-100 p-3" data-testid={`review-${step}`}>
      <div className="mb-2 flex items-center justify-between gap-2">
        <h3 className="text-sm font-semibold text-[var(--color-text)]">{title}</h3>
        <Button type="button" variant="ghost" size="sm" onClick={() => onEdit(step)} aria-label={`${t("courses.setup.review.edit")} · ${title}`}>
          {t("courses.setup.review.edit")}
        </Button>
      </div>
      <dl className="space-y-2">{children}</dl>
    </section>
  );
}

export function ReviewStep({
  ctx,
  onEdit,
  onSubmit,
  pending,
}: {
  ctx: StepContext;
  onEdit: (s: SetupStep) => void;
  onSubmit: (publish: boolean) => void;
  pending: boolean;
}) {
  const { t, i18n } = useTranslation();
  const { medium, mediumTime } = useLocaleDate();
  const { draft, one, year, start, source } = ctx;
  const opens = localInputToUtc(draft.regOpens, draft.timezone);
  const closes = localInputToUtc(draft.regCloses, draft.timezone);
  const lastDay = lastDayToAdd(draft);
  const custom = one ? "" : draft.customName.trim();
  const v = draft.values;
  const step = (k: string) => t(`courses.setup.steps.${k}`);
  return (
    <div className="space-y-3">
      <p className="text-sm text-[var(--color-text-muted)]">{t("courses.setup.review.intro")}</p>
      <ReviewGroup step={1} title={step("year")} onEdit={onEdit}>
        <Pair label={t("courses.fields.year")}>{year?.id ? year.name : t("courses.setup.year.newPending", { name: year?.name ?? "" })}</Pair>
        <Pair label={t("courses.setup.year.startFrom")} testId="review-start">
          {start === "last" && source
            ? t("courses.setup.year.fromLast", { course: courseTitle(t, source, i18n.language), year: source.academic_year })
            : start === "same" && source
              ? `${t("courses.setup.several.fromSameYear")}: ${courseTitle(t, source, i18n.language)}`
              : t("courses.setup.year.fresh")}
        </Pair>
      </ReviewGroup>
      <ReviewGroup step={2} title={step("surah")} onEdit={onEdit}>
        {draft.surah !== null ? (
          <Pair label={t("courses.fields.surah")} testId="review-surah">
            <SurahLine surah={draft.surah} />
            <span className="block">
              {t("courses.fields.willShow", {
                title: custom || surahCourseTitle(t, draft.surah, i18n.language),
              })}
            </span>
          </Pair>
        ) : null}
        {draft.descriptionAr.trim() ? <Pair label={t("courses.setup.surah.description")}>{draft.descriptionAr.trim()}</Pair> : null}
        {!one && draft.descriptionEn.trim() ? <Pair label={t("courses.setup.surah.descriptionEn")}>{draft.descriptionEn.trim()}</Pair> : null}
      </ReviewGroup>
      <ReviewGroup step={3} title={step("calendar")} onEdit={onEdit}>
        <Pair label={t("courses.fields.registration")} testId="review-registration">
          {opens && closes ? `${mediumTime(opens)} – ${mediumTime(closes)}` : "—"}
        </Pair>
        <Pair label={t("courses.fields.teaching")}>
          {draft.teachFrom && draft.teachTo ? `${medium(courseDay(draft.teachFrom))} – ${medium(courseDay(draft.teachTo))}` : "—"}
        </Pair>
        {lastDay ? <Pair label={t("courses.mySeries.lastDay")}>{medium(courseDay(lastDay))}</Pair> : null}
        <Pair label={t("courses.fields.breaks")}>
          {draft.breaks.filter((b) => b.starts_on && b.ends_on).length === 0
            ? t("courses.fields.noBreaks")
            : draft.breaks
                .filter((b) => b.starts_on && b.ends_on)
                .map((b) => `${b.label ? `${b.label}: ` : ""}${medium(courseDay(b.starts_on))} – ${medium(courseDay(b.ends_on))}`)
                .join("، ")}
        </Pair>
        <Pair label={t("courses.fields.timezone")}>
          <span dir="ltr">{draft.timezone}</span>
        </Pair>
      </ReviewGroup>
      <ReviewGroup step={4} title={step("values")} onEdit={onEdit}>
        <Pair label={t("courses.fields.defaults")}>
          {t("courses.fields.defaultsValue", { capacity: v.default_capacity, minutes: v.default_duration_minutes })}
        </Pair>
        <Pair label={t("course.minPresence")}>{v.meet_min_presence_percent}</Pair>
        <Pair label={t("courses.fields.attendanceValues")} testId="review-values">
          {t("courses.fields.valuesValue", {
            late: v.late_after_minutes,
            reminder: v.attendance_reminder_after_minutes,
            hour: v.attendance_notice_hour,
            days: v.teacher_attendance_edit_days,
            percent: v.attendance_certificate_percent,
          })}
        </Pair>
        {one ? null : <Pair label={t("courses.fields.sortOrder")}>{draft.sortOrder}</Pair>}
        {start === "last" ? (
          <Pair label={t("courses.setup.values.copySeries")}>
            {draft.copySeries ? t("courses.setup.review.copySeriesYes") : t("courses.setup.review.copySeriesNo")}
          </Pair>
        ) : null}
      </ReviewGroup>
      {lastDay && opens ? (
        <p className="rounded-xl bg-gray-50 p-3 text-sm text-[var(--color-text)]" data-testid="after-publish">
          {t("courses.setup.review.afterPublish", { lastDay: medium(courseDay(lastDay)), opens: mediumTime(opens) })}
        </p>
      ) : null}
      <div className="flex flex-col gap-2 sm:flex-row">
        <Button type="button" disabled={pending} onClick={() => onSubmit(true)} data-testid="setup-publish">
          {t("courses.setup.review.publish")}
        </Button>
        <Button type="button" variant="outline" disabled={pending} onClick={() => onSubmit(false)} data-testid="setup-draft">
          {t("courses.setup.review.draft")}
        </Button>
      </div>
    </div>
  );
}

/** The مقرر a refusal names: a known one by its title, else the name sent. */
export function refusedCourseTitle(
  t: (k: string, o?: Record<string, unknown>) => string,
  courses: Course[],
  id: unknown,
  name: unknown,
  locale: string,
): string {
  const c = typeof id === "string" ? courses.find((x) => x.id === id) : undefined;
  if (c) return courseTitle(t, c, locale);
  return typeof name === "string" ? name : "";
}
