// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: one سلسلة حلقات of a مقرر. The buttons follow the flags the
// server computed (can_confirm, can_delete, can_edit_capacity, ...), so the
// lock after registration opens and the course read-only rule show here too.

import { useState } from "react";
import { Link, useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import {
  courseErrorKey,
  minuteToClock,
  useSeriesAction,
  useUpdateSeriesCapacity,
  WEEKDAY_KEYS,
  type Series,
} from "../../data/courses";

export function SeriesCard({ series, showTeacher = false }: { series: Series; showTeacher?: boolean }) {
  const { t } = useTranslation();
  const location = useLocation();
  const [error, setError] = useState<string | null>(null);
  const [capacity, setCapacity] = useState<string>(String(series.max_students));
  const [editingCapacity, setEditingCapacity] = useState(false);
  const onError = (message: string, err: unknown) => {
    const key = courseErrorKey(err);
    setError(key ? t(key) : message);
  };
  const action = useSeriesAction(() => setError(null), onError);
  const saveCapacity = useUpdateSeriesCapacity(() => {
    setEditingCapacity(false);
    setError(null);
  }, onError);
  const draft = series.series_state === "draft";

  return (
    <li className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm" data-testid="series-card">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="break-words font-semibold text-[var(--color-text)]">{series.name}</p>
          {showTeacher ? <p className="text-sm text-[var(--color-text-muted)]">{series.teacher_name}</p> : null}
        </div>
        <Badge
          variant="outline"
          className={draft ? "border-amber-200 bg-amber-50 text-amber-900" : "border-[#1B5E20]/30 bg-[#E8F5E9] text-[#1B5E20]"}
        >
          {draft ? t("courses.series.stateDraft") : t("courses.series.stateConfirmed")}
        </Badge>
      </div>
      <dl className="mt-3 grid grid-cols-1 gap-x-4 gap-y-1 text-sm sm:grid-cols-2">
        <div className="flex gap-2">
          <dt className="text-[var(--color-text-muted)]">{t("courses.series.when")}</dt>
          <dd className="text-[var(--color-text)]">
            {t(WEEKDAY_KEYS[series.weekday] ?? WEEKDAY_KEYS[0])} {minuteToClock(series.start_minute)} ·{" "}
            {t("courses.series.minutes", { n: series.duration_minutes })}
          </dd>
        </div>
        <div className="flex gap-2">
          <dt className="text-[var(--color-text-muted)]">{t("courses.series.mode")}</dt>
          <dd className="min-w-0 break-words text-[var(--color-text)]">
            {t(`courses.mode.${series.delivery_mode}`)}
            {series.place_name ? ` · ${series.place_name}` : ""}
          </dd>
        </div>
        <div className="flex gap-2">
          <dt className="text-[var(--color-text-muted)]">{t("courses.series.students")}</dt>
          <dd className="tabular-nums text-[var(--color-text)]">
            {t("courses.series.seats", { enrolled: series.enrolled_count, max: series.max_students })}
          </dd>
        </div>
        <div className="flex gap-2">
          <dt className="text-[var(--color-text-muted)]">{t("courses.series.sessions")}</dt>
          <dd className="tabular-nums text-[var(--color-text)]">
            {series.sessions_count}
            {series.untitled_count > 0 ? ` · ${t("courses.series.untitled", { n: series.untitled_count })}` : ""}
          </dd>
        </div>
      </dl>

      {editingCapacity ? (
        <form
          className="mt-3 flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            const n = Number(capacity);
            if (Number.isInteger(n) && n > 0) saveCapacity.mutate({ id: series.id, max_students: n });
          }}
        >
          <label className="text-sm font-medium text-[var(--color-text)]">
            {t("courses.series.capacity")}
            <input
              type="number"
              min={1}
              max={500}
              className="mt-1 block h-10 w-28 rounded-xl border border-gray-200 px-3 text-base md:text-sm"
              value={capacity}
              onChange={(e) => setCapacity(e.target.value)}
            />
          </label>
          <Button type="submit" size="sm" disabled={saveCapacity.isPending}>
            {t("common.save")}
          </Button>
          <Button type="button" size="sm" variant="ghost" onClick={() => setEditingCapacity(false)}>
            {t("common.cancel")}
          </Button>
        </form>
      ) : null}

      {error ? (
        <p className="mt-2 text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}

      <div className="mt-3 flex flex-wrap gap-2">
        {series.can_confirm ? (
          <Button
            type="button"
            size="sm"
            disabled={action.isPending}
            onClick={() => action.mutate({ id: series.id, action: "confirm" })}
          >
            {t("courses.series.confirm")}
          </Button>
        ) : null}
        {!draft && (series.can_edit_titles || series.can_change_place) ? (
          <Button asChild size="sm" variant="outline">
            <Link to={`/series/${series.id}/titles`} state={{ from: location.pathname }}>
              {t("courses.series.titles")}
            </Link>
          </Button>
        ) : null}
        {series.can_edit_capacity && !editingCapacity ? (
          <Button type="button" size="sm" variant="outline" onClick={() => setEditingCapacity(true)}>
            {t("courses.series.editCapacity")}
          </Button>
        ) : null}
        {series.can_delete ? (
          <Button
            type="button"
            size="sm"
            variant="ghost"
            className="text-red-700"
            disabled={action.isPending}
            onClick={() => {
              if (window.confirm(t("courses.series.deleteConfirm", { name: series.name }))) {
                action.mutate({ id: series.id, action: "delete" });
              }
            }}
          >
            {t("common.delete")}
          </Button>
        ) : null}
      </div>
    </li>
  );
}
