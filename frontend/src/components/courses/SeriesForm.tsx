// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: the add form of a series (study R4, R5, D4; screens
// «أضيفي حلقاتك» and «إضافة سلسلة لأميرة»). The أميرة types the weekday, the
// time, online or حضوري and the place; the dates come from the مقرر. A
// preview lists the weeks the server would create. With `teacherId` the
// series is added for that أميرة (her supervisor or the admin): confirmed at
// once, no draft box.
// AF-046 (W2): opened from a مقرر's block, so the مقرر may come from the open
// list, which has no zone or default length: then the length is not sent until
// she changes it (the server uses the مقرر's default and the preview shows it),
// and the zone is the one given (her series' zone, else Muscat). The refusals
// `teacher_time_clash` and `teacher_course_limit` are worded.

import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { cn } from "@/lib/utils";
import {
  clockToMinute,
  seriesErrorText,
  useCreateSeries,
  usePlaces,
  usePreviewSeries,
  WEEKDAY_KEYS,
  WEEKDAY_ORDER,
  type Course,
  type DeliveryMode,
  type SeriesPreview,
} from "../../data/courses";
import { formatSessionTime, tzCityLabel } from "../../lib/sessionTime";

/** What the form needs of a مقرر. AF-046: `default_duration_minutes` null =
 * not known (a مقرر from the open list). */
export type SeriesFormCourse = Pick<Course, "id" | "timezone"> & { default_duration_minutes: number | null };

/** The length the form starts with when the مقرر's default is not known (the database default). */
const FALLBACK_DURATION = 60;

export interface SeriesFormProps {
  course: SeriesFormCourse;
  /** Adding for this أميرة (supervisor, admin); absent: her own. */
  teacherId?: string;
  /** AF-065: `teacherId` is the signed-in person herself: the button does not say "for her". */
  forSelf?: boolean;
  /** Her institution, for the places of a حضوري series (null: unknown). */
  institutionCode?: string | null;
  onDone?: () => void;
  onCancel?: () => void;
}

export function SeriesForm({ course, teacherId, forSelf = false, institutionCode, onDone, onCancel }: SeriesFormProps) {
  const { t, i18n } = useTranslation();
  const [weekday, setWeekday] = useState<number>(6);
  const [time, setTime] = useState("20:00");
  const [duration, setDuration] = useState<number>(course.default_duration_minutes ?? FALLBACK_DURATION);
  // AF-046: with no known default the length is sent only once she changed it.
  const [durationTouched, setDurationTouched] = useState(course.default_duration_minutes !== null);
  const [mode, setMode] = useState<DeliveryMode>("online");
  const [placeId, setPlaceId] = useState("");
  const [name, setName] = useState("");
  const [draft, setDraft] = useState(false);
  const [preview, setPreview] = useState<SeriesPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const forTeacher = Boolean(teacherId);

  // Her own: the server lists her institution's places; for an أميرة: that
  // institution's places (enabled ones only).
  const places = usePlaces(forTeacher ? (institutionCode ?? null) : null, mode === "in_person");
  const placeOptions = useMemo(
    () =>
      (places.data?.places ?? []).filter(
        (p) => p.enabled && (!forTeacher || !institutionCode || p.institution_code === institutionCode),
      ),
    [places.data, forTeacher, institutionCode],
  );

  const onError = (message: string, err: unknown) => setError(seriesErrorText(t, err, message, !forTeacher));
  const previewMutation = usePreviewSeries(
    course.id,
    (p) => {
      setPreview(p);
      // The server's default length, shown once known.
      if (!durationTouched && typeof p.duration_minutes === "number") setDuration(p.duration_minutes);
    },
    onError,
  );
  const create = useCreateSeries(
    course.id,
    () => {
      setPreview(null);
      setName("");
      onDone?.();
    },
    onError,
  );

  const startMinute = clockToMinute(time);
  const valid =
    startMinute !== null && duration >= 10 && duration <= 300 && (mode === "online" || Boolean(placeId));

  function slot() {
    return {
      weekday,
      start_minute: startMinute ?? 0,
      ...(durationTouched ? { duration_minutes: duration } : {}),
    };
  }

  function onPreview() {
    setError(null);
    if (startMinute === null) return;
    previewMutation.mutate(slot());
  }

  function onSubmit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    if (!valid || create.isPending) return;
    create.mutate({
      ...slot(),
      teacher_id: teacherId,
      delivery_mode: mode,
      place_id: mode === "in_person" ? placeId : null,
      name: name.trim() || null,
      draft: forTeacher ? false : draft,
    });
  }

  const fieldClass =
    "h-11 w-full rounded-xl border border-gray-200 bg-white px-3 text-base text-[var(--color-text)] md:text-sm";

  return (
    <form className="space-y-4" onSubmit={onSubmit} data-testid="series-form">
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <label className="block text-sm font-medium text-[var(--color-text)]">
          {t("courses.series.weekday")}
          <select
            className={cn(fieldClass, "mt-1")}
            value={weekday}
            onChange={(e) => {
              setWeekday(Number(e.target.value));
              setPreview(null);
            }}
          >
            {WEEKDAY_ORDER.map((d) => (
              <option key={d} value={d}>
                {t(WEEKDAY_KEYS[d]!)}
              </option>
            ))}
          </select>
        </label>
        <label className="block text-sm font-medium text-[var(--color-text)]">
          {t("courses.series.time")}
          <input
            type="time"
            className={cn(fieldClass, "mt-1")}
            value={time}
            onChange={(e) => {
              setTime(e.target.value);
              setPreview(null);
            }}
            required
          />
        </label>
        <label className="block text-sm font-medium text-[var(--color-text)]">
          {t("courses.series.duration")}
          <input
            type="number"
            min={10}
            max={300}
            step={5}
            className={cn(fieldClass, "mt-1")}
            value={duration}
            onChange={(e) => {
              setDuration(Number(e.target.value));
              setDurationTouched(true);
            }}
          />
        </label>
      </div>
      <p className="text-xs text-[var(--color-text-muted)]">
        {t("courses.series.zoneHint", { zone: tzCityLabel(course.timezone, i18n.language) })}
      </p>

      <fieldset className="space-y-2">
        <legend className="text-sm font-medium text-[var(--color-text)]">{t("courses.series.mode")}</legend>
        <div className="flex flex-wrap gap-2">
          {(["online", "in_person"] as const).map((m) => (
            <label
              key={m}
              className={cn(
                "flex cursor-pointer items-center gap-2 rounded-xl border px-3 py-2 text-sm",
                mode === m ? "border-[var(--color-primary)] bg-[var(--color-primary)]/10" : "border-gray-200",
              )}
            >
              <input type="radio" name="delivery_mode" value={m} checked={mode === m} onChange={() => setMode(m)} />
              {t(`courses.mode.${m}`)}
            </label>
          ))}
        </div>
      </fieldset>

      {mode === "in_person" ? (
        <label className="block text-sm font-medium text-[var(--color-text)]">
          {t("courses.series.place")}
          <select
            className={cn(fieldClass, "mt-1")}
            value={placeId}
            onChange={(e) => setPlaceId(e.target.value)}
            required
          >
            <option value="">{t("courses.series.choosePlace")}</option>
            {placeOptions.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name_ar}
              </option>
            ))}
          </select>
          {!places.isPending && placeOptions.length === 0 ? (
            <span className="mt-1 block text-xs text-amber-700" role="note">
              {t("courses.series.noPlaces")}
            </span>
          ) : null}
        </label>
      ) : null}

      <label className="block text-sm font-medium text-[var(--color-text)]">
        {t("courses.series.name")}
        <input
          type="text"
          className={cn(fieldClass, "mt-1")}
          value={name}
          maxLength={120}
          placeholder={t("courses.series.namePlaceholder")}
          onChange={(e) => setName(e.target.value)}
        />
      </label>

      {!forTeacher ? (
        <label className="flex items-center gap-2 text-sm text-[var(--color-text)]">
          <input type="checkbox" checked={draft} onChange={(e) => setDraft(e.target.checked)} />
          {t("courses.series.saveAsDraft")}
        </label>
      ) : (
        <p className="text-xs text-[var(--color-text-muted)]">{t("courses.series.confirmedAtOnce")}</p>
      )}

      {preview ? (
        <div className="rounded-xl border border-gray-100 bg-[var(--color-surface-muted,#f8f8f6)] p-3" data-testid="series-preview">
          <p className="text-sm font-semibold text-[var(--color-text)]">
            {t("courses.series.previewCount", { n: preview.count })}
          </p>
          <ol className="mt-2 max-h-56 space-y-1 overflow-y-auto text-sm text-[var(--color-text)]">
            {preview.weeks.map((w) => (
              <li key={w.sequence_no} className="flex justify-between gap-2">
                <span>{t("courses.sessionN", { n: w.sequence_no })}</span>
                <span className="text-[var(--color-text-muted)]">
                  {formatSessionTime(w.starts_at, preview.timezone, preview.timezone, i18n.language).primary}
                </span>
              </li>
            ))}
          </ol>
        </div>
      ) : null}

      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}

      <div className="flex flex-wrap gap-2">
        <Button type="button" variant="outline" onClick={onPreview} disabled={startMinute === null || previewMutation.isPending}>
          {t("courses.series.preview")}
        </Button>
        <Button type="submit" disabled={!valid || create.isPending}>
          {forTeacher && !forSelf ? t("courses.series.addForHer") : draft ? t("courses.series.saveDraft") : t("courses.series.add")}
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
