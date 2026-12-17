// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: «طلبات التغيير» for the مشرفة (her أميرات' requests) and
// the admin (every request; those of أميرات without a مشرفة are theirs to
// decide). Pending first; «موافقة» with an optional note, «رفض» with a
// required note. The decided ones stay listed with who decided and when.
//
// Fix pass 2: before approving a whole-series move the decider sees what
// moves and what keeps its time, and why (finding 5); «موافقة» shows only
// while approving is possible (`can_approve`: not on a finished مقرر, not a
// series move while the admin's switch is off; finding 7, 4); a مشرفة whose
// organising the admin turned off sees her أميرات' requests read-only, with a
// note that the administration decides them (finding 4).
// AF-046 (build notes 1.8 W2): when the requests span more than one مقرر,
// each names its مقرر and chips filter by مقرر.

import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { CalendarClock } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/EmptyState";
import { cn } from "@/lib/utils";
import { ChangeRequestSummary } from "../../components/changeRequests/ChangeRequestSummary";
import { CourseFilterChips } from "../../components/courses/CourseFilterChips";
import { distinctCourses } from "../../lib/courseChips";
import { formatDayTime } from "../../components/attendance/format";
import { apiCode, sessionDisplayTitle, seriesErrorText } from "../../data/courses";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import {
  changeRequestCodeKey,
  changeRequestErrorKey,
  useChangeRequestPreview,
  useChangeRequestsToDecide,
  useDecideChangeRequest,
  type ChangeRequest,
  type DecideFilter,
  type PreviewItem,
} from "../../data/changeRequests";

const FILTERS: DecideFilter[] = ["pending", "decided", "all"];

/** One حلقة of a preview: its label and its time (and where it goes). */
function previewLine(
  t: (key: string, opts?: Record<string, unknown>) => string,
  item: PreviewItem,
  timezone: string,
  lang: string,
): string {
  const label = sessionDisplayTitle(t, { title: item.title, sequence_no: item.sequence_no });
  const at = formatDayTime(item.at, timezone, lang);
  if (item.to) return t("changeRequests.preview.moveLine", { label, from: at, to: formatDayTime(item.to, timezone, lang) });
  return t("changeRequests.preview.keptLine", {
    label,
    at,
    reason: t(`changeRequests.preview.reason.${item.reason ?? "same_time"}`),
  });
}

/** Fix pass 2 (finding 5): what approving a whole-series move does now. */
function SeriesPreview({ request }: { request: ChangeRequest }) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const preview = useChangeRequestPreview(request.id, true);
  if (preview.isPending) {
    return <p className="text-sm text-[var(--color-text-muted)]">{t("changeRequests.preview.loading")}</p>;
  }
  if (preview.isError || !preview.data) {
    return (
      <p role="alert" className="text-sm text-red-700">
        {t("changeRequests.preview.loadError")}
      </p>
    );
  }
  const p = preview.data;
  const refusal = changeRequestCodeKey(p.refusal);
  return (
    <section
      className="space-y-2 rounded-xl border border-gray-200 bg-white p-3 text-sm"
      aria-label={t("changeRequests.preview.title")}
      data-testid="series-preview"
    >
      <p className="font-medium text-[var(--color-text)]">{t("changeRequests.preview.title")}</p>
      <p>{t("changeRequests.preview.moves", { count: p.moves.length })}</p>
      {p.moves.length > 0 ? (
        <ul className="list-inside list-disc space-y-1 break-words text-[var(--color-text-muted)]" data-testid="preview-moves">
          {p.moves.map((m) => (
            <li key={m.session_id}>{previewLine(t, m, p.timezone, lang)}</li>
          ))}
        </ul>
      ) : null}
      {p.unchanged.length > 0 ? (
        <>
          <p>{t("changeRequests.preview.kept", { count: p.unchanged.length })}</p>
          <ul className="list-inside list-disc space-y-1 break-words text-[var(--color-text-muted)]" data-testid="preview-kept">
            {p.unchanged.map((k) => (
              <li key={k.session_id}>{previewLine(t, k, p.timezone, lang)}</li>
            ))}
          </ul>
        </>
      ) : null}
      {refusal ? (
        <p role="alert" className="text-red-700" data-testid="preview-refusal">
          {t(refusal)}
        </p>
      ) : null}
    </section>
  );
}

function DecideBox({ request }: { request: ChangeRequest }) {
  const { t } = useTranslation();
  const [note, setNote] = useState("");
  const [error, setError] = useState<string | null>(null);
  const decide = useDecideChangeRequest(
    () => setError(null),
    (m, err) => {
      // AF-046 (phase R): another series of hers holds the new hour, named.
      if (apiCode(err) === "teacher_time_clash") return setError(seriesErrorText(t, err, m, false));
      const key = changeRequestErrorKey(err);
      setError(key ? t(key) : m);
    },
  );
  const series = request.scope === "series";
  // The approval waits for the preview of a series move, and not while it
  // says the approval would be refused.
  const preview = useChangeRequestPreview(request.id, series && request.can_approve);
  const approveReady = !series || (preview.isSuccess && !preview.data?.refusal);
  return (
    <div className="space-y-2" data-testid="decide-box">
      {series && request.can_approve ? <SeriesPreview request={request} /> : null}
      {!request.can_approve ? (
        <p className="text-sm text-[var(--color-text-muted)]" data-testid="approve-closed">
          {t("changeRequests.approveClosed")}
        </p>
      ) : null}
      <label className="block text-sm font-medium text-[var(--color-text)]">
        {t("changeRequests.note")}
        <textarea
          className="mt-1 block min-h-16 w-full rounded-xl border border-gray-200 bg-white p-3 text-base md:text-sm"
          value={note}
          maxLength={500}
          placeholder={t("changeRequests.notePlaceholder")}
          onChange={(e) => setNote(e.target.value)}
        />
      </label>
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        {request.can_approve ? (
          <Button
            type="button"
            size="sm"
            disabled={decide.isPending || !approveReady}
            onClick={() => decide.mutate({ id: request.id, approve: true, note })}
          >
            {t("changeRequests.approve")}
          </Button>
        ) : null}
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="text-red-700"
          disabled={decide.isPending}
          onClick={() => {
            if (!note.trim()) {
              setError(t("changeRequests.errors.note_required"));
              return;
            }
            decide.mutate({ id: request.id, approve: false, note });
          }}
        >
          {t("changeRequests.reject")}
        </Button>
      </div>
    </div>
  );
}

export function ChangeRequestsPage() {
  const { t } = useTranslation();
  const [filter, setFilter] = useState<DecideFilter>("pending");
  const list = useChangeRequestsToDecide(filter);
  const all = list.data ?? [];
  // AF-046: the مقرر level only when the rows span more than one.
  const courses = useMemo(() => distinctCourses(all), [all]);
  const [picked, setCourseId] = useState<string | null>(null);
  const several = courses.length > 1;
  // A course no longer among the rows (another status tab) counts as «كل المقررات».
  const courseId = several && picked && courses.some((c) => c.id === picked) ? picked : null;
  const items = courseId ? all.filter((r) => r.course_id === courseId) : all;
  const user = useAuthStore((s) => s.user);
  // Fix pass 2 (finding 4): organising off, the administration decides.
  const readOnly = user?.role === "supervisor" && !can(user, "supervision_manage");

  return (
    <PageShell
      helpScreen="change-requests" title={t("changeRequests.decideTitle")} description={t("changeRequests.decideSubtitle")} contentClassName="space-y-4">
      {readOnly ? (
        <p
          className="rounded-xl border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900"
          role="status"
          data-testid="decide-read-only"
        >
          {t("changeRequests.supervisorReadOnly")}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2" role="tablist" aria-label={t("changeRequests.filterLabel")}>
        {FILTERS.map((f) => (
          <button
            key={f}
            type="button"
            role="tab"
            aria-selected={filter === f}
            className={cn(
              "h-9 rounded-full border px-4 text-sm",
              filter === f
                ? "border-primary bg-primary text-primary-foreground"
                : "border-gray-200 bg-white text-[var(--color-text)]",
            )}
            onClick={() => setFilter(f)}
          >
            {t(`changeRequests.filter.${f}`)}
          </button>
        ))}
      </div>
      {several ? (
        <CourseFilterChips
          courses={courses}
          value={courseId}
          onChange={setCourseId}
          label={t("changeRequests.courseFilter")}
          allLabel={t("changeRequests.allCourses")}
        />
      ) : null}
      {list.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : list.isError ? (
        <p role="alert" className="text-sm text-red-700">
          {t("changeRequests.loadError")}
        </p>
      ) : items.length === 0 ? (
        <PageCard>
          <EmptyState
            className="border-0 bg-transparent py-8"
            icon={<CalendarClock className="h-10 w-10" />}
            title={filter === "pending" ? t("changeRequests.emptyPending") : t("changeRequests.empty")}
            // AF-050 (plan 4.6): what a request is, for the one who decides.
            description={t("guidance.empty.changeRequestsHint")}
          />
        </PageCard>
      ) : (
        <ul className="space-y-3" data-testid="requests-to-decide">
          {items.map((r) => (
            <li key={r.id}>
              <ChangeRequestSummary
                request={r}
                showTeacher
                showCourse={several}
                actions={r.status === "pending" && r.can_decide ? <DecideBox request={r} /> : undefined}
              />
            </li>
          ))}
        </ul>
      )}
    </PageShell>
  );
}
