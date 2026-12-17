// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: the admin's مقرر form (study 4.1, R1). Create: every field.
// Edit: names, year, registration window, defaults and the time zone (the
// server refuses a zone change once the مقرر has series); teaching dates and
// breaks change through «تغيير مواعيد التدريس» (a preview first), so they
// are read-only here. Registration times are typed in the مقرر's zone.
// AF-035: the minimum stay in Google Meet (`meet_min_presence_percent`, 0..100,
// default 50) sits with the other defaults.
// AF-046 (build notes 1.8 W1): the year is picked from the list of academic
// years; «عام جديد» is its own step that shows the existing years and asks
// for a confirmation before it creates one (a name whose key exists picks that
// year instead). Description (ar, en) and display order. A warning, never an
// error, when the dates or the attendance notice hour differ from another
// مقرر of the same year.
// AF-049 (A1, D4, D7, D25, SM4, A2): editing a مقرر, its name boxes give way
// to the سورة (the server derives the names: «names out, سورة in» is a blank
// `name_ar` with the سورة, contract 9.4). Under "one" (`oneCourse`, decided by
// the page with `isOneCourseMode`) that is all; under "several" an optional
// custom name, «ترتيب العرض» and the year comparison stay. A change of an
// existing سورة asks first. The five attendance values have their boxes.
// Create and «نسخ إلى سنة جديدة» keep their name boxes: under "one" a مقرر is
// made by the wizard «إعداد مقرر العام» (`/admin/courses/setup`).

import { useMemo, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import {
  apiCode,
  apiErrorData,
  courseErrorText,
  hasDerivedName,
  surahNumberOf,
  surahPlainName,
  useAcademicYears,
  useAdminCourses,
  useCloneCourse,
  useCreateCourse,
  useCreateYear,
  useUpdateCourse,
  yearKey,
  type AcademicYear,
  type CloneResult,
  type Course,
  type CourseBreak,
} from "../../data/courses";
import { DEFAULT_TIMEZONE, listTimezoneOptions, localInputToUtc, utcToLocalInput } from "../../lib/sessionTime";
import { SurahField } from "./setup/SurahField";
import {
  AttendanceValuesFields,
  attendanceNumbers,
  attendanceValuesOf,
  valueError,
  type AttendanceValues,
} from "./setup/AttendanceValuesFields";

export const courseInputClass =
  "h-11 w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 text-base text-[var(--color-text)] md:text-sm";
const labelClass = "block min-w-0 text-sm font-medium text-[var(--color-text)]";

/** The breaks rows (add, edit, remove): the create form and the schedule change. */
export function BreaksEditor({ breaks, onChange }: { breaks: CourseBreak[]; onChange: (b: CourseBreak[]) => void }) {
  const { t } = useTranslation();
  return (
    <fieldset className="space-y-2">
      <legend className="text-sm font-medium text-[var(--color-text)]">{t("courses.fields.breaks")}</legend>
      {breaks.length === 0 ? <p className="text-xs text-[var(--color-text-muted)]">{t("courses.fields.noBreaks")}</p> : null}
      {breaks.map((b, i) => (
        <div key={i} className="grid grid-cols-1 gap-2 rounded-xl border border-gray-100 p-2 sm:grid-cols-[1fr_1fr_2fr_auto] sm:items-end" data-testid="break-row">
          <label className={labelClass}>
            {t("courses.fields.breakFrom")}
            <input
              type="date"
              className={`${courseInputClass} mt-1`}
              value={b.starts_on}
              onChange={(e) => onChange(breaks.map((x, j) => (j === i ? { ...x, starts_on: e.target.value } : x)))}
            />
          </label>
          <label className={labelClass}>
            {t("courses.fields.breakTo")}
            <input
              type="date"
              className={`${courseInputClass} mt-1`}
              value={b.ends_on}
              onChange={(e) => onChange(breaks.map((x, j) => (j === i ? { ...x, ends_on: e.target.value } : x)))}
            />
          </label>
          <label className={labelClass}>
            {t("courses.fields.breakLabel")}
            <input
              type="text"
              className={`${courseInputClass} mt-1`}
              value={b.label ?? ""}
              maxLength={80}
              onChange={(e) => onChange(breaks.map((x, j) => (j === i ? { ...x, label: e.target.value } : x)))}
            />
          </label>
          <Button type="button" variant="ghost" size="sm" onClick={() => onChange(breaks.filter((_, j) => j !== i))}>
            {t("courses.fields.removeBreak")}
          </Button>
        </div>
      ))}
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={() => onChange([...breaks, { starts_on: "", ends_on: "", label: "" }])}
      >
        {t("courses.fields.addBreak")}
      </Button>
    </fieldset>
  );
}

/** Breaks as the API takes them (complete rows; empty labels dropped). */
export function cleanBreaks(breaks: CourseBreak[]): CourseBreak[] {
  return breaks
    .filter((b) => b.starts_on && b.ends_on)
    .map((b) => ({ starts_on: b.starts_on, ends_on: b.ends_on, label: b.label?.trim() || null }));
}

/** AF-035 (plan 5.9.3): a student counts as attended in Google Meet from this share of the held time. */
export const DEFAULT_MIN_PRESENCE = 50;

/** A whole number 0..100, else null (the server's own bounds). */
export function parseMinPresence(raw: string): number | null {
  const v = raw.trim();
  if (!/^\d{1,3}$/.test(v)) return null;
  const n = Number(v);
  return n >= 0 && n <= 100 ? n : null;
}

export interface CourseFormProps {
  course?: Course;
  /** Phase E «نسخ إلى سنة جديدة»: a new مقرر from this one (names, zone and
   * defaults filled in; the year, dates and breaks are the new year's). */
  cloneFrom?: Course;
  onDone?: (c: Course) => void;
  onCloned?: (r: CloneResult) => void;
  onCancel?: () => void;
  /** AF-049 (D18, D25): the one-مقرر layout of the edit form (no custom name,
   * no «ترتيب العرض», no comparison with the year's other مقررات). Absent =
   * the AF-046 layout, which hides nothing. */
  oneCourse?: boolean;
}

export function CourseForm({ course, cloneFrom, onDone, onCloned, onCancel, oneCourse = false }: CourseFormProps) {
  const { t, i18n } = useTranslation();
  const editing = Boolean(course);
  const base = course ?? cloneFrom;
  const [timezone, setTimezone] = useState(base?.timezone ?? DEFAULT_TIMEZONE);
  const [nameAr, setNameAr] = useState(base?.name_ar ?? "");
  const [nameEn, setNameEn] = useState(base?.name_en ?? "");
  // AF-046: null = untouched (an edited مقرر keeps its year once the list is in).
  const [yearId, setYearId] = useState<string | null>(null);
  const [newYearOpen, setNewYearOpen] = useState(false);
  const [yearNote, setYearNote] = useState<string | null>(null);
  const [madeYears, setMadeYears] = useState<AcademicYear[]>([]);
  const yearsQuery = useAcademicYears();
  const years = useMemo(() => {
    const listed = yearsQuery.data ?? [];
    return [...listed, ...madeYears.filter((m) => !listed.some((y) => y.id === m.id))];
  }, [yearsQuery.data, madeYears]);
  const selectedYearId =
    yearId ??
    (course
      ? (course.academic_year_id ?? years.find((y) => yearKey(y.name) === yearKey(course.academic_year))?.id ?? "")
      : "");
  const selectedYear = years.find((y) => y.id === selectedYearId) ?? null;
  const [descAr, setDescAr] = useState(base?.description_ar ?? "");
  const [descEn, setDescEn] = useState(base?.description_en ?? "");
  const [sortOrder, setSortOrder] = useState(String(base?.sort_order ?? 0));
  const [regOpens, setRegOpens] = useState(course ? utcToLocalInput(course.registration_opens_at, course.timezone) : "");
  const [regCloses, setRegCloses] = useState(course ? utcToLocalInput(course.registration_closes_at, course.timezone) : "");
  const [teachFrom, setTeachFrom] = useState(course?.teaching_starts_on ?? "");
  const [teachTo, setTeachTo] = useState(course?.teaching_ends_on ?? "");
  const [capacity, setCapacity] = useState(base?.default_capacity ?? 15);
  const [duration, setDuration] = useState(base?.default_duration_minutes ?? 60);
  const [minPresence, setMinPresence] = useState(String(base?.meet_min_presence_percent ?? DEFAULT_MIN_PRESENCE));
  const [breaks, setBreaks] = useState<CourseBreak[]>(course?.breaks ?? []);
  // AF-049 (A1): the سورة of an edited مقرر, and (under "several") its custom
  // name: empty while the stored name is the derived one.
  const [surah, setSurah] = useState<number | null>(surahNumberOf(course?.surah));
  const [customName, setCustomName] = useState(course && !hasDerivedName(course) ? course.name_ar : "");
  const [values, setValues] = useState<AttendanceValues>(() => attendanceValuesOf(base));
  const [error, setError] = useState<string | null>(null);

  const onError = (m: string, err: unknown) => {
    setError(courseErrorText(t, err, m));
  };
  const create = useCreateCourse((c) => onDone?.(c), onError);
  const update = useUpdateCourse(course?.id ?? "", (c) => onDone?.(c), onError);
  const clone = useCloneCourse(cloneFrom?.id ?? "", (r) => onCloned?.(r), onError);
  const pending = create.isPending || update.isPending || clone.isPending;

  function onSubmit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    const opens = localInputToUtc(regOpens, timezone);
    const closes = localInputToUtc(regCloses, timezone);
    // An edited مقرر whose year was not touched keeps it even without the
    // years list (an older server): its id when known, else its name.
    const keptYear =
      course && yearId === null && !selectedYear
        ? { ...(course.academic_year_id ? { academic_year_id: course.academic_year_id } : {}), academic_year: course.academic_year }
        : null;
    const yearFields = selectedYear ? { academic_year_id: selectedYear.id, academic_year: selectedYear.name } : keptYear;
    if ((!editing && !nameAr.trim()) || !yearFields || !opens || !closes || (!editing && (!teachFrom || !teachTo))) {
      setError(t("courses.errors.missing_dates"));
      return;
    }
    const presence = parseMinPresence(minPresence);
    if (presence === null) {
      setError(t("course.minPresenceInvalid"));
      return;
    }
    const order = Number(sortOrder.trim() || "0");
    if (!oneCourse && (!Number.isInteger(order) || order < -1000 || order > 1000)) {
      setError(t("courses.errors.invalid_value"));
      return;
    }
    const valuesProblem = valueError(t, values);
    if (valuesProblem) {
      setError(valuesProblem);
      return;
    }
    // AF-049 (A1): an edit sends the سورة and a blank name (the server derives
    // both names), or (under "several") the custom name; a مقرر with no سورة
    // and nothing chosen keeps its stored name.
    let names: { name_ar?: string; name_en?: string | null; surah?: number } = {
      name_ar: nameAr.trim(),
      name_en: nameEn.trim() || null,
    };
    if (course) {
      const custom = oneCourse ? "" : customName.trim();
      // A changed custom name or سورة drops the stored English name, which
      // may name the old سورة (the form has no English box).
      const changed = custom !== course.name_ar || surah !== surahNumberOf(course.surah);
      if (custom) names = { name_ar: custom, ...(changed ? { name_en: null } : {}), ...(surah !== null ? { surah } : {}) };
      else if (surah !== null) names = { surah, name_ar: "" };
      else if (!oneCourse) {
        // "several", the custom name emptied and no سورة: a name is needed.
        setError(t("courses.errors.surah_required"));
        return;
      } else names = {};
      // A2: changing the سورة of a مقرر that has one asks first.
      const old = surahNumberOf(course.surah);
      if (old !== null && surah !== null && surah !== old) {
        const ok = window.confirm(
          t("courses.admin.surahChangeConfirm", { old: surahPlainName(old, i18n.language), new: surahPlainName(surah, i18n.language) }),
        );
        if (!ok) return;
      }
    }
    const common = {
      ...names,
      // AF-046: the year by id, and its name for an older server.
      ...yearFields,
      description_ar: descAr.trim() || null,
      description_en: descEn.trim() || null,
      ...(oneCourse ? {} : { sort_order: order }),
      timezone,
      registration_opens_at: opens.toISOString(),
      registration_closes_at: closes.toISOString(),
      default_capacity: capacity,
      default_duration_minutes: duration,
      meet_min_presence_percent: presence,
      ...attendanceNumbers(values),
    };
    const dated = { ...common, teaching_starts_on: teachFrom, teaching_ends_on: teachTo, breaks: cleanBreaks(breaks) };
    if (course) update.mutate(common);
    else if (cloneFrom) clone.mutate(dated);
    else create.mutate(dated);
  }

  return (
    <form className="space-y-4" onSubmit={onSubmit} data-testid="course-form">
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        {course ? (
          <div className="min-w-0 sm:col-span-2">
            <SurahField
              label={t("courses.fields.surah")}
              value={surah}
              onChange={setSurah}
              {...(oneCourse ? {} : { customName, onCustomName: setCustomName })}
            >
              {surah === null ? (
                <p className="text-sm text-amber-800" data-testid="form-no-surah">
                  {t("courses.admin.noSurah")}
                </p>
              ) : null}
            </SurahField>
          </div>
        ) : (
          <>
            <label className={labelClass}>
              {t("courses.fields.nameAr")}
              <input className={`${courseInputClass} mt-1`} dir="rtl" value={nameAr} maxLength={120} required onChange={(e) => setNameAr(e.target.value)} />
            </label>
            <label className={labelClass}>
              {t("courses.fields.nameEn")}
              <input className={`${courseInputClass} mt-1`} dir="ltr" value={nameEn} maxLength={120} onChange={(e) => setNameEn(e.target.value)} />
            </label>
          </>
        )}
        <div className="min-w-0">
          <label className={labelClass}>
            {t("courses.fields.year")}
            <select
              className={`${courseInputClass} mt-1`}
              value={selectedYearId}
              required
              onChange={(e) => {
                setYearId(e.target.value);
                setYearNote(null);
              }}
              data-testid="course-year"
            >
              <option value="">{t("courses.years.choose")}</option>
              {years.map((y) => (
                <option key={y.id} value={y.id}>
                  {y.name}
                </option>
              ))}
            </select>
          </label>
          {!newYearOpen ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="mt-1"
              onClick={() => {
                setNewYearOpen(true);
                setYearNote(null);
              }}
              data-testid="new-year-open"
            >
              {t("courses.years.new")}
            </Button>
          ) : null}
          {yearsQuery.isError ? (
            <p className="mt-1 text-xs text-red-700">{t("courses.years.loadError")}</p>
          ) : null}
          {yearNote ? (
            <p className="mt-1 text-xs text-[#1B5E20]" role="status" data-testid="year-note">
              {yearNote}
            </p>
          ) : null}
        </div>
      </div>
      {newYearOpen ? (
        <NewYearStep
          years={years}
          onPicked={(y, note) => {
            setMadeYears((prev) => (prev.some((m) => m.id === y.id) ? prev : [...prev, y]));
            setYearId(y.id);
            setYearNote(note);
            setNewYearOpen(false);
          }}
          onCancel={() => setNewYearOpen(false)}
        />
      ) : null}
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label className={labelClass}>
          {t("courses.fields.descriptionAr")}
          <textarea
            className={`${courseInputClass} mt-1 h-auto py-2`}
            dir="rtl"
            rows={2}
            maxLength={300}
            value={descAr}
            onChange={(e) => setDescAr(e.target.value)}
          />
        </label>
        <label className={labelClass}>
          {t("courses.fields.descriptionEn")}
          <textarea
            className={`${courseInputClass} mt-1 h-auto py-2`}
            dir="ltr"
            rows={2}
            maxLength={300}
            value={descEn}
            onChange={(e) => setDescEn(e.target.value)}
          />
        </label>
        {oneCourse ? null : (
          <div className="min-w-0">
            <label className={labelClass}>
              {t("courses.fields.sortOrder")}
              <input
                type="number"
                inputMode="numeric"
                step={1}
                className={`${courseInputClass} mt-1 sm:max-w-40`}
                value={sortOrder}
                aria-describedby="course-sort-order-hint"
                onChange={(e) => setSortOrder(e.target.value)}
              />
            </label>
            <p id="course-sort-order-hint" className="mt-1 text-xs text-[var(--color-text-muted)]">
              {t("courses.fields.sortOrderHelp")}
            </p>
          </div>
        )}
      </div>
      <label className={labelClass}>
        {t("courses.fields.timezone")}
        <select className={`${courseInputClass} mt-1`} value={timezone} onChange={(e) => setTimezone(e.target.value)}>
          {listTimezoneOptions().map((z) => (
            <option key={z} value={z}>
              {z}
            </option>
          ))}
        </select>
      </label>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label className={labelClass}>
          {t("courses.fields.registrationOpens")}
          <input type="datetime-local" className={`${courseInputClass} mt-1`} value={regOpens} required onChange={(e) => setRegOpens(e.target.value)} />
        </label>
        <label className={labelClass}>
          {t("courses.fields.registrationCloses")}
          <input type="datetime-local" className={`${courseInputClass} mt-1`} value={regCloses} required onChange={(e) => setRegCloses(e.target.value)} />
        </label>
        <label className={labelClass}>
          {t("courses.fields.teachingFrom")}
          <input
            type="date"
            className={`${courseInputClass} mt-1`}
            value={teachFrom}
            disabled={editing}
            required={!editing}
            onChange={(e) => setTeachFrom(e.target.value)}
          />
        </label>
        <label className={labelClass}>
          {t("courses.fields.teachingTo")}
          <input
            type="date"
            className={`${courseInputClass} mt-1`}
            value={teachTo}
            disabled={editing}
            required={!editing}
            onChange={(e) => setTeachTo(e.target.value)}
          />
        </label>
      </div>
      <p className="text-xs text-[var(--color-text-muted)]">
        {editing ? t("courses.fields.datesUseScheduleChange") : t("courses.fields.timesInZone", { zone: timezone })}
      </p>
      {!editing ? <BreaksEditor breaks={breaks} onChange={setBreaks} /> : null}
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label className={labelClass}>
          {t("courses.fields.capacity")}
          <input type="number" min={1} max={500} className={`${courseInputClass} mt-1`} value={capacity} onChange={(e) => setCapacity(Number(e.target.value))} />
        </label>
        <label className={labelClass}>
          {t("courses.fields.duration")}
          <input type="number" min={10} max={300} step={5} className={`${courseInputClass} mt-1`} value={duration} onChange={(e) => setDuration(Number(e.target.value))} />
        </label>
        <label className={`${labelClass} sm:col-span-2`}>
          {t("course.minPresence")}
          <input
            type="number"
            inputMode="numeric"
            min={0}
            max={100}
            step={1}
            className={`${courseInputClass} mt-1 sm:max-w-40`}
            value={minPresence}
            onChange={(e) => setMinPresence(e.target.value)}
            data-testid="course-min-presence"
          />
        </label>
      </div>
      <AttendanceValuesFields values={values} onChange={setValues} />
      {oneCourse ? null : (
        <YearDiffersWarning
          course={course}
          yearId={selectedYearId}
          opens={localInputToUtc(regOpens, timezone)?.toISOString() ?? null}
          closes={localInputToUtc(regCloses, timezone)?.toISOString() ?? null}
          teachFrom={teachFrom}
          teachTo={teachTo}
        />
      )}
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" disabled={pending}>
          {editing ? t("common.save") : cloneFrom ? t("courses.clone.submit") : t("courses.create")}
        </Button>
        {onCancel ? (
          <Button type="button" variant="ghost" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
        ) : null}
      </div>
    </form>
  );
}

/**
 * AF-046: «عام جديد» as its own step. It shows the existing years first, then
 * asks to confirm the new name. A name whose key exists picks that year; the
 * server's `year_exists` (with `id`) does the same.
 * AF-049 (wizard): `initialName` fills the box (the suggested next year);
 * `onConfirmName` takes the confirmed new name instead of creating the year
 * now (the wizard sends it with the مقرر at its last step, D22).
 */
export function NewYearStep({
  years,
  onPicked,
  onCancel,
  initialName = "",
  onConfirmName,
}: {
  years: AcademicYear[];
  onPicked: (y: AcademicYear, note: string) => void;
  onCancel: () => void;
  initialName?: string;
  onConfirmName?: (name: string) => void;
}) {
  const { t } = useTranslation();
  const [name, setName] = useState(initialName);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const create = useCreateYear(
    (y) => onPicked(y, t("courses.years.created", { name: y.name })),
    (m, err) => {
      const id = apiErrorData(err).id;
      const known = typeof id === "string" ? years.find((y) => y.id === id) : undefined;
      if (apiCode(err) === "year_exists" && typeof id === "string") {
        onPicked(
          known ?? { id, name: name.trim(), courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" },
          t("courses.years.exists", { name: known?.name ?? name.trim() }),
        );
        return;
      }
      setConfirming(false);
      setError(courseErrorText(t, err, m));
    },
  );

  function next() {
    setError(null);
    const v = name.trim();
    if (!v) {
      setError(t("courses.years.nameRequired"));
      return;
    }
    const same = years.find((y) => yearKey(y.name) === yearKey(v));
    if (same) {
      onPicked(same, t("courses.years.exists", { name: same.name }));
      return;
    }
    setConfirming(true);
  }

  return (
    <div className="space-y-3 rounded-xl border border-amber-200 bg-amber-50/60 p-3" data-testid="new-year-step">
      <h3 className="text-sm font-semibold text-[var(--color-text)]">{t("courses.years.newTitle")}</h3>
      <p className="break-words text-sm text-[var(--color-text)]" data-testid="new-year-existing">
        {years.length > 0
          ? t("courses.years.existing", { list: years.map((y) => y.name).join("، ") })
          : t("courses.years.existingNone")}
      </p>
      {confirming ? (
        <>
          <p className="break-words text-sm font-medium text-amber-900" role="note" data-testid="new-year-confirm">
            {t("courses.years.newConfirm", { name: name.trim() })}
          </p>
          <div className="flex flex-wrap gap-2">
            <Button
              type="button"
              size="sm"
              disabled={create.isPending}
              onClick={() => (onConfirmName ? onConfirmName(name.trim()) : create.mutate({ name: name.trim() }))}
              data-testid="new-year-create"
            >
              {t("courses.years.newCreate")}
            </Button>
            <Button type="button" variant="ghost" size="sm" disabled={create.isPending} onClick={() => setConfirming(false)}>
              {t("common.back")}
            </Button>
          </div>
        </>
      ) : (
        <>
          <label className={labelClass}>
            {t("courses.years.newName")}
            <input
              className={`${courseInputClass} mt-1 sm:max-w-60`}
              value={name}
              maxLength={40}
              placeholder="1449"
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => {
                // Inside the course form: Enter goes to the confirm step, never submits the مقرر.
                if (e.key === "Enter") {
                  e.preventDefault();
                  next();
                }
              }}
              data-testid="new-year-name"
            />
          </label>
          <div className="flex flex-wrap gap-2">
            <Button type="button" size="sm" variant="outline" onClick={next} data-testid="new-year-next">
              {t("courses.years.newNext")}
            </Button>
            <Button type="button" variant="ghost" size="sm" onClick={onCancel}>
              {t("common.cancel")}
            </Button>
          </div>
        </>
      )}
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** AF-046: a warning (never an error) when this مقرر's dates or notice hour
 * differ from another مقرر of the same year (D2: they share by copying). */
function YearDiffersWarning({
  course,
  yearId,
  opens,
  closes,
  teachFrom,
  teachTo,
}: {
  course?: Course;
  yearId: string;
  opens: string | null;
  closes: string | null;
  teachFrom: string;
  teachTo: string;
}) {
  const { t } = useTranslation();
  const all = useAdminCourses();
  if (!yearId || !opens || !closes || !teachFrom || !teachTo) return null;
  const sameTime = (a: string, b: string) => new Date(a).getTime() === new Date(b).getTime();
  const other = (all.data ?? []).find(
    (c) =>
      c.id !== course?.id &&
      c.academic_year_id === yearId &&
      c.state !== "archived" &&
      (!sameTime(c.registration_opens_at, opens) ||
        !sameTime(c.registration_closes_at, closes) ||
        c.teaching_starts_on !== teachFrom ||
        c.teaching_ends_on !== teachTo ||
        (course !== undefined && c.attendance_notice_hour !== course.attendance_notice_hour)),
  );
  if (!other) return null;
  return (
    <p className="rounded-xl bg-amber-50 p-3 text-sm text-amber-900" role="note" data-testid="year-differs">
      {t("courses.years.differs", { name: other.name_ar })}
    </p>
  );
}
