// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: the admin's مقرر form (study 4.1, R1). Create: every field.
// Edit: names, year, registration window, defaults and the time zone (the
// server refuses a zone change once the مقرر has series); teaching dates and
// breaks change through «تغيير مواعيد التدريس» (a preview first), so they
// are read-only here. Registration times are typed in the مقرر's zone.
// AF-035: the minimum stay in Google Meet (`meet_min_presence_percent`, 0..100,
// default 50) sits with the other defaults.

import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import {
  courseErrorKey,
  useCloneCourse,
  useCreateCourse,
  useUpdateCourse,
  type CloneResult,
  type Course,
  type CourseBreak,
} from "../../data/courses";
import { DEFAULT_TIMEZONE, listTimezoneOptions, localInputToUtc, utcToLocalInput } from "../../lib/sessionTime";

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
}

export function CourseForm({ course, cloneFrom, onDone, onCloned, onCancel }: CourseFormProps) {
  const { t } = useTranslation();
  const editing = Boolean(course);
  const base = course ?? cloneFrom;
  const [timezone, setTimezone] = useState(base?.timezone ?? DEFAULT_TIMEZONE);
  const [nameAr, setNameAr] = useState(base?.name_ar ?? "");
  const [nameEn, setNameEn] = useState(base?.name_en ?? "");
  const [year, setYear] = useState(course?.academic_year ?? "");
  const [regOpens, setRegOpens] = useState(course ? utcToLocalInput(course.registration_opens_at, course.timezone) : "");
  const [regCloses, setRegCloses] = useState(course ? utcToLocalInput(course.registration_closes_at, course.timezone) : "");
  const [teachFrom, setTeachFrom] = useState(course?.teaching_starts_on ?? "");
  const [teachTo, setTeachTo] = useState(course?.teaching_ends_on ?? "");
  const [capacity, setCapacity] = useState(base?.default_capacity ?? 15);
  const [duration, setDuration] = useState(base?.default_duration_minutes ?? 60);
  const [minPresence, setMinPresence] = useState(String(base?.meet_min_presence_percent ?? DEFAULT_MIN_PRESENCE));
  const [breaks, setBreaks] = useState<CourseBreak[]>(course?.breaks ?? []);
  const [error, setError] = useState<string | null>(null);

  const onError = (m: string, err: unknown) => {
    const key = courseErrorKey(err);
    setError(key ? t(key) : m);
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
    if (!nameAr.trim() || !year.trim() || !opens || !closes || (!editing && (!teachFrom || !teachTo))) {
      setError(t("courses.errors.missing_dates"));
      return;
    }
    const presence = parseMinPresence(minPresence);
    if (presence === null) {
      setError(t("course.minPresenceInvalid"));
      return;
    }
    const common = {
      name_ar: nameAr.trim(),
      name_en: nameEn.trim() || null,
      academic_year: year.trim(),
      timezone,
      registration_opens_at: opens.toISOString(),
      registration_closes_at: closes.toISOString(),
      default_capacity: capacity,
      default_duration_minutes: duration,
      meet_min_presence_percent: presence,
    };
    const dated = { ...common, teaching_starts_on: teachFrom, teaching_ends_on: teachTo, breaks: cleanBreaks(breaks) };
    if (course) update.mutate(common);
    else if (cloneFrom) clone.mutate(dated);
    else create.mutate(dated);
  }

  return (
    <form className="space-y-4" onSubmit={onSubmit} data-testid="course-form">
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <label className={labelClass}>
          {t("courses.fields.nameAr")}
          <input className={`${courseInputClass} mt-1`} dir="rtl" value={nameAr} maxLength={120} required onChange={(e) => setNameAr(e.target.value)} />
        </label>
        <label className={labelClass}>
          {t("courses.fields.nameEn")}
          <input className={`${courseInputClass} mt-1`} dir="ltr" value={nameEn} maxLength={120} onChange={(e) => setNameEn(e.target.value)} />
        </label>
        <label className={labelClass}>
          {t("courses.fields.year")}
          <input
            className={`${courseInputClass} mt-1`}
            value={year}
            maxLength={40}
            placeholder="1448"
            required
            onChange={(e) => setYear(e.target.value)}
          />
        </label>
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
