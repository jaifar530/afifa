// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 (M25, SM4, WZ1 step 4): the five attendance values of a مقرر, which
// no screen could set before. Their meaning is the server's
// (`attendance/rules.rs`, `notifications/course_jobs.rs`):
// - late_after_minutes: a student who joins more than N minutes after the
//   start is late;
// - attendance_reminder_after_minutes: one e-mail to the أميرة N minutes
//   after the حلقة's end while its attendance is still open;
// - attendance_notice_hour: at N:00 (course zone) on the day after the حلقة's
//   date, the مشرفة is told of attendance still open;
// - teacher_attendance_edit_days: the أميرة corrects a confirmed sheet up to
//   the N-th day after she confirmed it;
// - attendance_certificate_percent: the attendance needed for the attendance
//   certificate.
// Shared by the wizard and the edit form on the مقرر page.

import { useId } from "react";
import { useTranslation } from "react-i18next";
import { COURSE_DEFAULTS, COURSE_VALUE_RANGES, parseWhole, type CourseValueKey } from "../../../data/courses";

export const ATTENDANCE_KEYS = [
  "late_after_minutes",
  "attendance_reminder_after_minutes",
  "attendance_notice_hour",
  "teacher_attendance_edit_days",
  "attendance_certificate_percent",
] as const;

export type AttendanceKey = (typeof ATTENDANCE_KEYS)[number];
export type AttendanceValues = Record<AttendanceKey, string>;

/** The label key of every value a مقرر holds (the wizard's and the form's boxes). */
export const VALUE_LABELS: Record<CourseValueKey | "sort_order", string> = {
  default_capacity: "courses.fields.capacity",
  default_duration_minutes: "courses.fields.duration",
  late_after_minutes: "courses.fields.lateAfter",
  attendance_reminder_after_minutes: "courses.fields.reminderAfter",
  attendance_notice_hour: "courses.fields.noticeHour",
  teacher_attendance_edit_days: "courses.fields.editDays",
  attendance_certificate_percent: "courses.fields.certificatePercent",
  meet_min_presence_percent: "course.minPresence",
  sort_order: "courses.fields.sortOrder",
};

/** The boxes' text from a مقرر's values (the server's defaults for any missing). */
export function attendanceValuesOf(c?: Partial<Record<AttendanceKey, number>> | null): AttendanceValues {
  const out = {} as AttendanceValues;
  for (const k of ATTENDANCE_KEYS) out[k] = String(c?.[k] ?? COURSE_DEFAULTS[k]);
  return out;
}

/** The first value out of the server's range, in words, else null. */
export function valueError(
  t: (key: string, opts?: Record<string, unknown>) => string,
  values: Partial<Record<CourseValueKey | "sort_order", string>>,
): string | null {
  for (const [key, raw] of Object.entries(values) as [CourseValueKey | "sort_order", string][]) {
    const range = COURSE_VALUE_RANGES[key];
    if (parseWhole(raw, range) === null)
      return t("courses.setup.values.invalid", { field: t(VALUE_LABELS[key]), min: range[0], max: range[1] });
  }
  return null;
}

/** The five values as numbers (call after `valueError` found none). */
export function attendanceNumbers(values: AttendanceValues): Record<AttendanceKey, number> {
  const out = {} as Record<AttendanceKey, number>;
  for (const k of ATTENDANCE_KEYS) out[k] = parseWhole(values[k], COURSE_VALUE_RANGES[k]) ?? COURSE_DEFAULTS[k];
  return out;
}

const inputClass =
  "h-11 w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 text-base text-[var(--color-text)] md:text-sm sm:max-w-40";

export function AttendanceValuesFields({
  values,
  onChange,
  disabled,
}: {
  values: AttendanceValues;
  onChange: (v: AttendanceValues) => void;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const id = useId();
  return (
    <fieldset className="min-w-0 space-y-3" data-testid="attendance-values">
      <legend className="text-sm font-semibold text-[var(--color-text)]">{t("courses.fields.attendanceValues")}</legend>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        {ATTENDANCE_KEYS.map((k) => {
          const [lo, hi] = COURSE_VALUE_RANGES[k];
          return (
            <div key={k} className="min-w-0">
              <label htmlFor={`${id}-${k}`} className="block text-sm font-medium text-[var(--color-text)]">
                {t(VALUE_LABELS[k])}
              </label>
              <input
                id={`${id}-${k}`}
                type="number"
                inputMode="numeric"
                min={lo}
                max={hi}
                step={1}
                className={`${inputClass} mt-1`}
                value={values[k]}
                disabled={disabled}
                onChange={(e) => onChange({ ...values, [k]: e.target.value })}
                data-testid={`value-${k}`}
              />
            </div>
          );
        })}
      </div>
    </fieldset>
  );
}
