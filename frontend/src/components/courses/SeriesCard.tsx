// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: one سلسلة حلقات of a مقرر. The buttons follow the flags the
// server computed (can_confirm, can_delete, can_edit_capacity, ...), so the
// lock after registration opens and the course read-only rule show here too.
// AF-046 (W2): the approval badge (only on a series ever under approval), the
// returned note, approve / return for staff (`can_approve`), and the refusals
// `teacher_time_clash` / `teacher_course_limit` in words.

import { useState } from "react";
import { Link, useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { SeriesChangeRequest, seriesRequestApplies } from "../changeRequests/SeriesChangeRequest";
import { ApprovalBadge, SeriesApprovalActions } from "./SeriesApproval";
import {
  clockToMinute,
  minuteToClock,
  seriesErrorText,
  useSeriesAction,
  useUpdateSeriesCapacity,
  useUpdateSeriesSlot,
  WEEKDAY_KEYS,
  WEEKDAY_ORDER,
  type Series,
} from "../../data/courses";
import { useAuthStore } from "../../stores/authStore";
import { CopyJoinLinkButton } from "../join/JoinLinkCard";
import { joinUrl } from "../../lib/joinLink";

const SLOT_FIELD =
  "mt-1 block h-10 w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 text-base text-[var(--color-text)] md:text-sm";

export function SeriesCard({ series, showTeacher = false }: { series: Series; showTeacher?: boolean }) {
  const { t } = useTranslation();
  const location = useLocation();
  const user = useAuthStore((s) => s.user);
  const [error, setError] = useState<string | null>(null);
  const [capacity, setCapacity] = useState<string>(String(series.max_students));
  const [editingCapacity, setEditingCapacity] = useState(false);
  // AF-046: the clash and the limit name what holds them; «سلسلتكِ» when it is hers.
  const own = Boolean(user && user.id === series.teacher_id);
  const onError = (message: string, err: unknown) => setError(seriesErrorText(t, err, message, own));
  const action = useSeriesAction(() => setError(null), onError);
  const saveCapacity = useUpdateSeriesCapacity(() => {
    setEditingCapacity(false);
    setError(null);
  }, onError);
  const draft = series.series_state === "draft";
  // Phase E: the weekday, time and length while the series is still hers to
  // change (before registration opens; her مشرفة and the admin after).
  const [editingSlot, setEditingSlot] = useState(false);
  const [weekday, setWeekday] = useState(series.weekday);
  const [time, setTime] = useState(minuteToClock(series.start_minute));
  const [duration, setDuration] = useState(String(series.duration_minutes));
  const saveSlot = useUpdateSeriesSlot(() => {
    setEditingSlot(false);
    setError(null);
  }, onError);
  const openSlot = () => {
    setWeekday(series.weekday);
    setTime(minuteToClock(series.start_minute));
    setDuration(String(series.duration_minutes));
    setEditingSlot(true);
  };

  return (
    <li className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm" data-testid="series-card">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="break-words font-semibold text-[var(--color-text)]">{series.name}</p>
          {showTeacher ? <p className="text-sm text-[var(--color-text-muted)]">{series.teacher_name}</p> : null}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge
            variant="outline"
            className={draft ? "border-amber-200 bg-amber-50 text-amber-900" : "border-[#1B5E20]/30 bg-[#E8F5E9] text-[#1B5E20]"}
          >
            {draft ? t("courses.series.stateDraft") : t("courses.series.stateConfirmed")}
          </Badge>
          {/* AF-046: a draft is not submitted; its approval state shows once confirmed. */}
          {!draft ? <ApprovalBadge approval={series.approval} /> : null}
        </div>
      </div>
      {!draft && series.approval === "returned" && series.approval_note ? (
        <p className="mt-2 break-words rounded-xl bg-red-50 p-2 text-sm text-red-800" data-testid="approval-note">
          {t("courses.approval.note", { note: series.approval_note })}
        </p>
      ) : null}
      {!draft && own && (series.approval === "pending" || series.approval === "returned") ? (
        <p className="mt-2 text-xs text-[var(--color-text-muted)]" data-testid="approval-own-hint">
          {t(
            series.approval === "pending"
              ? "courses.approval.ownPending"
              : // Phase R: once her slot is locked she cannot send it back herself.
                series.can_edit
                ? "courses.approval.ownReturned"
                : "courses.approval.ownReturnedLocked",
          )}
        </p>
      ) : null}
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

      {editingSlot ? (
        <form
          className="mt-3 space-y-2"
          data-testid="series-slot-form"
          onSubmit={(e) => {
            e.preventDefault();
            const minute = clockToMinute(time);
            const length = Number(duration);
            if (minute == null || !Number.isInteger(length) || length < 10 || length > 300) {
              setError(t("courses.errors.invalid_slot"));
              return;
            }
            saveSlot.mutate({ id: series.id, weekday, start_minute: minute, duration_minutes: length });
          }}
        >
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
            <label className="block text-sm font-medium text-[var(--color-text)]">
              {t("courses.series.weekday")}
              <select className={SLOT_FIELD} value={weekday} onChange={(e) => setWeekday(Number(e.target.value))}>
                {WEEKDAY_ORDER.map((d) => (
                  <option key={d} value={d}>
                    {t(WEEKDAY_KEYS[d]!)}
                  </option>
                ))}
              </select>
            </label>
            <label className="block text-sm font-medium text-[var(--color-text)]">
              {t("courses.series.time")}
              <input type="time" className={SLOT_FIELD} value={time} required onChange={(e) => setTime(e.target.value)} />
            </label>
            <label className="block text-sm font-medium text-[var(--color-text)]">
              {t("courses.series.duration")}
              <input
                type="number"
                min={10}
                max={300}
                step={5}
                className={SLOT_FIELD}
                value={duration}
                onChange={(e) => setDuration(e.target.value)}
              />
            </label>
          </div>
          <p className="text-xs text-[var(--color-text-muted)]">{t("courses.series.slotEditHint")}</p>
          <div className="flex flex-wrap gap-2">
            <Button type="submit" size="sm" disabled={saveSlot.isPending}>
              {t("common.save")}
            </Button>
            <Button type="button" size="sm" variant="ghost" onClick={() => setEditingSlot(false)}>
              {t("common.cancel")}
            </Button>
          </div>
        </form>
      ) : null}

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

      {series.join_code ? (
        // AF-030: the series' one link, for the أميرة, her مشرفة and the admin.
        // AF-046: the address keeps 12rem, so in a مقرر block on a phone it takes its own line.
        <div
          className="mt-3 flex flex-wrap items-center gap-2 rounded-xl border-2 border-dashed border-[var(--color-primary)]/30 px-3 py-2"
          data-testid="series-join-link"
        >
          <span className="text-xs font-medium text-[var(--color-text-muted)]">{t("joinLink.title")}</span>
          <bdi dir="ltr" className="min-w-[12rem] flex-1 break-all font-mono text-sm text-[var(--color-text)]">
            {joinUrl(series.join_code)}
          </bdi>
          <CopyJoinLinkButton url={joinUrl(series.join_code)} label={t("joinLink.copy")} />
          <Link to={`/rooms/${series.id}`} className="text-xs font-semibold text-[var(--color-primary)] hover:underline">
            {t("delivery.title")}
          </Link>
        </div>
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
        {series.can_edit && !editingSlot ? (
          <Button type="button" size="sm" variant="outline" onClick={openSlot}>
            {t("courses.series.editSlot")}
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
      {series.can_approve && series.approval === "pending" ? <SeriesApprovalActions seriesId={series.id} /> : null}
      {seriesRequestApplies(series, user) ? <SeriesChangeRequest series={series} /> : null}
    </li>
  );
}
