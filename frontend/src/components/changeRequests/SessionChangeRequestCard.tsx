// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: «طلب تغيير» on a حلقة of her own course series (R8, D9,
// D11, owner question 5). She asks her مشرفة (the admin when she has none)
// to move this حلقة to another date and time, or to cancel it, with a reason.
// A pending request is shown with «سحب الطلب». Only for a future, scheduled
// حلقة; the server checks everything again.

import { useState, type FormEvent } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageCard } from "../layout/PageCard";
import { Button } from "../ui/Button";
import { ChangeRequestSummary } from "./ChangeRequestSummary";
import {
  changeRequestErrorKey,
  localDateAndMinute,
  pendingFor,
  useAskSessionChange,
  useMyChangeRequests,
  useWithdrawChangeRequest,
  type ChangeRequestKind,
} from "../../data/changeRequests";
import { clockToMinute, minuteToClock } from "../../data/courses";
import { can } from "../../lib/permissions";
import { tzCityLabel } from "../../lib/sessionTime";
import { useAuthStore } from "../../stores/authStore";
import { VideoGuideButton } from "../help/VideoGuideButton";

export interface ChangeRequestSession {
  id: string;
  teacher_id: string;
  course_id?: string | null;
  status: string;
  scheduled_at: string;
  room_timezone: string;
}

const FIELD =
  "mt-1 block h-11 w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 text-base text-[var(--color-text)] md:text-sm";

export function SessionChangeRequestCard({ session, now = new Date() }: { session: ChangeRequestSession; now?: Date }) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const user = useAuthStore((s) => s.user);
  const own = Boolean(
    session.course_id && user && user.id === session.teacher_id && can(user, "change_request_create"),
  );
  const mine = useMyChangeRequests(own);
  const pending = pendingFor(mine.data, session.id);
  const future = session.status === "scheduled" && new Date(session.scheduled_at).getTime() > now.getTime();
  const initial = localDateAndMinute(session.scheduled_at, session.room_timezone);
  const [open, setOpen] = useState(false);
  const [kind, setKind] = useState<ChangeRequestKind>("time");
  const [date, setDate] = useState(initial.date);
  const [time, setTime] = useState(minuteToClock(initial.minute));
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [sent, setSent] = useState<string | null>(null);
  const onError = (m: string, err: unknown) => {
    const key = changeRequestErrorKey(err);
    setError(key ? t(key) : m);
  };
  const ask = useAskSessionChange(
    session.id,
    (r) => {
      setOpen(false);
      setReason("");
      setError(null);
      setSent(r.decider === "supervisor" ? t("changeRequests.sentToSupervisor") : t("changeRequests.sentToAdmins"));
    },
    onError,
  );
  const withdraw = useWithdrawChangeRequest(() => setSent(null), onError);

  if (!own || (!pending && !future)) return null;

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!reason.trim()) {
      setError(t("changeRequests.errors.reason_required"));
      return;
    }
    if (kind === "cancel") {
      ask.mutate({ kind, reason: reason.trim() });
      return;
    }
    const minute = clockToMinute(time);
    if (!date || minute == null) {
      setError(t("changeRequests.errors.proposed_time_required"));
      return;
    }
    ask.mutate({ kind, proposed_date: date, proposed_start_minute: minute, reason: reason.trim() });
  };

  return (
    <PageCard data-testid="session-change-request">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("changeRequests.askTitle")}</h2>
          {/* AF-042 */}
          <VideoGuideButton screen="session#change-request" compact />
        </div>
        <Link className="text-sm text-primary underline-offset-2 hover:underline" to="/my-change-requests">
          {t("changeRequests.nav.mine")}
        </Link>
      </div>
      {sent ? (
        <p className="mt-2 text-sm text-[#1B5E20]" role="status">
          {sent}
        </p>
      ) : null}
      {pending ? (
        <div className="mt-3">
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
        </div>
      ) : !open ? (
        <>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("changeRequests.askHint")}</p>
          <Button type="button" className="mt-3" onClick={() => setOpen(true)}>
            {t("changeRequests.ask")}
          </Button>
        </>
      ) : (
        <form className="mt-3 space-y-3" onSubmit={onSubmit} data-testid="change-request-form">
          <fieldset className="flex flex-wrap gap-4 text-sm">
            <legend className="sr-only">{t("changeRequests.kindLabel")}</legend>
            {(["time", "cancel"] as const).map((k) => (
              <label key={k} className="flex items-center gap-2">
                <input type="radio" name="kind" value={k} checked={kind === k} onChange={() => setKind(k)} />
                {t(`changeRequests.kind.${k}`)}
              </label>
            ))}
          </fieldset>
          {kind === "time" ? (
            <>
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <label className="block text-sm font-medium text-[var(--color-text)]">
                  {t("changeRequests.newDate")}
                  <input type="date" className={FIELD} value={date} required onChange={(e) => setDate(e.target.value)} />
                </label>
                <label className="block text-sm font-medium text-[var(--color-text)]">
                  {t("changeRequests.newTime")}
                  <input type="time" className={FIELD} value={time} required onChange={(e) => setTime(e.target.value)} />
                </label>
              </div>
              <p className="text-xs text-[var(--color-text-muted)]">
                {t("changeRequests.zoneNote", { city: tzCityLabel(session.room_timezone, lang) })}
              </p>
              <p className="text-xs text-[var(--color-text-muted)]" data-testid="same-week-hint">
                {t("changeRequests.sameWeekHint")}
              </p>
            </>
          ) : (
            <p className="rounded-xl bg-amber-50 p-3 text-sm text-amber-900">{t("changeRequests.cancelHint")}</p>
          )}
          <label className="block text-sm font-medium text-[var(--color-text)]">
            {t("changeRequests.reason")}
            <textarea
              className="mt-1 block min-h-24 w-full rounded-xl border border-gray-200 bg-white p-3 text-base md:text-sm"
              value={reason}
              maxLength={500}
              required
              onChange={(e) => setReason(e.target.value)}
            />
            <span className="mt-1 block text-xs text-[var(--color-text-muted)]">
              {t("changeRequests.chars", { n: reason.length, max: 500 })}
            </span>
          </label>
          {error ? (
            <p className="text-sm text-red-600" role="alert">
              {error}
            </p>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Button type="submit" disabled={ask.isPending}>
              {t("changeRequests.send")}
            </Button>
            <Button type="button" variant="ghost" onClick={() => setOpen(false)}>
              {t("common.cancel")}
            </Button>
          </div>
        </form>
      )}
      {error && pending ? (
        <p className="mt-2 text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
    </PageCard>
  );
}
