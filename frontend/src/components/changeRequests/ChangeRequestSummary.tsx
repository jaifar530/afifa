// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: one change request as the أميرة, her مشرفة and the admin
// read it: the series and the حلقة, what is asked (from → to, cancel, or the
// whole series to another day), the reason, the state and the decision.
// Times are shown in the course zone. Fix pass 2 (finding 7): a request
// nobody could act on any more is shown «انتهت صلاحية الطلب».
// AF-046: `showCourse` adds the مقرر's chip (lists spanning several مقررات).

import type { ReactNode } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Badge } from "../ui/Badge";
import { cn } from "@/lib/utils";
import { formatDayTime } from "../attendance/format";
import { minuteToClock, sessionDisplayTitle, WEEKDAY_KEYS } from "../../data/courses";
import type { ChangeRequest, ChangeRequestStatus } from "../../data/changeRequests";
import { tzCityLabel } from "../../lib/sessionTime";
import { CourseChip } from "../courses/CourseChip";

const STATUS_CLASS: Record<ChangeRequestStatus, string> = {
  pending: "border-amber-200 bg-amber-50 text-amber-900",
  approved: "border-[#1B5E20]/30 bg-[#E8F5E9] text-[#1B5E20]",
  rejected: "border-red-200 bg-red-50 text-red-800",
  withdrawn: "border-gray-200 bg-gray-50 text-gray-700",
  expired: "border-gray-300 bg-gray-100 text-gray-700",
};

export function RequestStatusBadge({ status }: { status: ChangeRequestStatus }) {
  const { t } = useTranslation();
  return (
    <Badge variant="outline" className={STATUS_CLASS[status]} data-testid="request-status">
      {t(`changeRequests.status.${status}`)}
    </Badge>
  );
}

/** «الأحد 18:00» of a series slot. */
function slotText(t: (k: string) => string, weekday: number | null, minute: number | null): string {
  if (weekday == null || minute == null) return "";
  return `${t(WEEKDAY_KEYS[weekday] ?? WEEKDAY_KEYS[0])} ${minuteToClock(minute)}`;
}

/** What the request asks, in one line. */
export function requestWhat(
  t: (key: string, opts?: Record<string, unknown>) => string,
  r: ChangeRequest,
  lang: string,
): string {
  const at = (iso: string | null) => (iso ? formatDayTime(iso, r.timezone, lang) : "");
  if (r.scope === "series") {
    return t("changeRequests.what.series", {
      from: slotText(t, r.original_weekday, r.original_start_minute),
      to: slotText(t, r.proposed_weekday, r.proposed_start_minute),
    });
  }
  if (r.kind === "cancel") return t("changeRequests.what.cancel", { at: at(r.original_at) });
  return t("changeRequests.what.time", { from: at(r.original_at), to: at(r.proposed_at) });
}

export function ChangeRequestSummary({
  request: r,
  showTeacher = false,
  showCourse = false,
  actions,
}: {
  request: ChangeRequest;
  showTeacher?: boolean;
  /** AF-046: name the مقرر (the list spans more than one). */
  showCourse?: boolean;
  actions?: ReactNode;
}) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const label =
    r.scope === "series"
      ? t("changeRequests.wholeSeries")
      : sessionDisplayTitle(t, { title: r.session_title, sequence_no: r.sequence_no });
  return (
    <article
      className={cn("rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm")}
      data-testid="change-request"
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="break-words font-semibold text-[var(--color-text)]">
            <bdi>{r.room_name}</bdi> ·{" "}
            {r.session_id ? (
              <Link className="text-primary underline-offset-2 hover:underline" to={`/sessions/${r.session_id}`}>
                <bdi>{label}</bdi>
              </Link>
            ) : (
              <bdi>{label}</bdi>
            )}
          </p>
          {showTeacher ? (
            <p className="text-sm text-[var(--color-text-muted)]">
              {t("changeRequests.fromTeacher", { name: r.teacher_name })}
            </p>
          ) : null}
          {showCourse ? <CourseChip name={r.course_name} className="mt-1" /> : null}
        </div>
        <RequestStatusBadge status={r.status} />
      </div>
      <p className="mt-2 break-words text-sm text-[var(--color-text)]" data-testid="request-what">
        {requestWhat(t, r, lang)}
      </p>
      <p className="mt-1 text-xs text-[var(--color-text-muted)]">
        {t("changeRequests.zoneNote", { city: tzCityLabel(r.timezone, lang) })}
      </p>
      <p className="mt-2 break-words text-sm text-[var(--color-text)]">
        <span className="text-[var(--color-text-muted)]">{t("changeRequests.reason")}: </span>
        {r.reason}
      </p>
      {r.status === "pending" ? (
        <p className="mt-1 text-xs text-[var(--color-text-muted)]">
          {r.decider === "supervisor"
            ? t("changeRequests.decidedBySupervisor", { name: r.supervisor_name ?? "" })
            : t("changeRequests.decidedByAdmins")}
        </p>
      ) : null}
      {r.status === "approved" || r.status === "rejected" ? (
        <p className="mt-2 break-words text-sm" data-testid="request-decision">
          <span className="text-[var(--color-text-muted)]">
            {t("changeRequests.decidedBy", {
              name: r.decided_by_name ?? "",
              at: r.decided_at ? formatDayTime(r.decided_at, r.timezone, lang) : "",
            })}
          </span>
          {r.decision_note ? <> · {r.decision_note}</> : null}
          {r.status === "approved" && r.scope === "series" && r.applied_count != null ? (
            <> · {t("changeRequests.moved", { count: r.applied_count })}</>
          ) : null}
        </p>
      ) : null}
      {r.status === "expired" ? (
        <p className="mt-2 break-words text-sm text-[var(--color-text-muted)]" data-testid="request-expired">
          {t("changeRequests.expiredNote", {
            at: r.decided_at ? formatDayTime(r.decided_at, r.timezone, lang) : "",
          })}
        </p>
      ) : null}
      {actions ? <div className="mt-3">{actions}</div> : null}
    </article>
  );
}
