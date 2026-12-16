// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: after registration opens her series' time is locked for her
// (D11). With the admin's switch «طلب تغيير موعد السلسلة كاملة» on she may ask
// her مشرفة to move every remaining حلقة to another weekday and time; a
// pending one is shown with «سحب الطلب». The switch is off by default and the
// button is then absent (the server refuses too).

import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { cn } from "@/lib/utils";
import { ChangeRequestSummary } from "./ChangeRequestSummary";
import {
  changeRequestErrorKey,
  useAskSeriesChange,
  useMyChangeRequests,
  useWithdrawChangeRequest,
} from "../../data/changeRequests";
import {
  apiCode,
  clockToMinute,
  minuteToClock,
  seriesErrorText,
  WEEKDAY_KEYS,
  WEEKDAY_ORDER,
  type Series,
} from "../../data/courses";
import { can } from "../../lib/permissions";
import { tzCityLabel } from "../../lib/sessionTime";
import type { User } from "../../types";

const FIELD =
  "mt-1 h-11 w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 text-base text-[var(--color-text)] md:text-sm";

/** Whether «طلب تغيير موعد السلسلة» applies to this card. */
export function seriesRequestApplies(series: Series, user: User | null | undefined): boolean {
  return Boolean(
    user &&
      user.id === series.teacher_id &&
      series.series_state === "confirmed" &&
      !series.can_edit &&
      series.can_edit_titles &&
      can(user, "change_request_series"),
  );
}

export function SeriesChangeRequest({ series }: { series: Series }) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const mine = useMyChangeRequests();
  const pending = (mine.data ?? []).find(
    (r) => r.room_id === series.id && r.scope === "series" && r.status === "pending",
  );
  const [open, setOpen] = useState(false);
  const [weekday, setWeekday] = useState(series.weekday);
  const [time, setTime] = useState(minuteToClock(series.start_minute));
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string | null>(null);
  const onError = (m: string, err: unknown) => {
    // AF-046 (phase R): the hour of another series of hers, named.
    if (apiCode(err) === "teacher_time_clash") return setError(seriesErrorText(t, err, m, true));
    const key = changeRequestErrorKey(err);
    setError(key ? t(key) : m);
  };
  const ask = useAskSeriesChange(
    series.id,
    () => {
      setOpen(false);
      setReason("");
      setError(null);
    },
    onError,
  );
  const withdraw = useWithdrawChangeRequest(() => setError(null), onError);

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    const minute = clockToMinute(time);
    if (minute == null) {
      setError(t("changeRequests.errors.proposed_time_required"));
      return;
    }
    if (!reason.trim()) {
      setError(t("changeRequests.errors.reason_required"));
      return;
    }
    ask.mutate({ proposed_weekday: weekday, proposed_start_minute: minute, reason: reason.trim() });
  };

  const errorLine = error ? (
    <p className="mt-2 text-sm text-red-600" role="alert">
      {error}
    </p>
  ) : null;

  if (pending) {
    return (
      <div className="mt-3" data-testid="series-change-request">
        <ChangeRequestSummary
          request={pending}
          actions={
            pending.can_withdraw ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={withdraw.isPending}
                onClick={() => withdraw.mutate(pending.id)}
              >
                {t("changeRequests.withdraw")}
              </Button>
            ) : undefined
          }
        />
        {errorLine}
      </div>
    );
  }

  if (!open) {
    return (
      <div className="mt-3" data-testid="series-change-request">
        <Button type="button" size="sm" variant="outline" onClick={() => setOpen(true)}>
          {t("changeRequests.askSeries")}
        </Button>
      </div>
    );
  }

  return (
    <form className="mt-3 space-y-3 rounded-xl border border-gray-100 p-3" onSubmit={onSubmit} data-testid="series-change-form">
      <p className="text-sm text-[var(--color-text-muted)]">{t("changeRequests.askSeriesHint")}</p>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label className="block text-sm font-medium text-[var(--color-text)]">
          {t("courses.series.weekday")}
          <select className={cn(FIELD, "block")} value={weekday} onChange={(e) => setWeekday(Number(e.target.value))}>
            {WEEKDAY_ORDER.map((d) => (
              <option key={d} value={d}>
                {t(WEEKDAY_KEYS[d]!)}
              </option>
            ))}
          </select>
        </label>
        <label className="block text-sm font-medium text-[var(--color-text)]">
          {t("courses.series.time")}
          <input type="time" className={cn(FIELD, "block")} value={time} required onChange={(e) => setTime(e.target.value)} />
        </label>
      </div>
      <p className="text-xs text-[var(--color-text-muted)]">
        {t("changeRequests.zoneNote", { city: tzCityLabel(series.timezone, lang) })}
      </p>
      <label className="block text-sm font-medium text-[var(--color-text)]">
        {t("changeRequests.reason")}
        <textarea
          className="mt-1 block min-h-20 w-full rounded-xl border border-gray-200 bg-white p-3 text-base md:text-sm"
          value={reason}
          maxLength={500}
          required
          onChange={(e) => setReason(e.target.value)}
        />
      </label>
      {errorLine}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" disabled={ask.isPending}>
          {t("changeRequests.send")}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={() => setOpen(false)}>
          {t("common.cancel")}
        </Button>
      </div>
    </form>
  );
}
