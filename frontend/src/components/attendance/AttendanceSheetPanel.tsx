// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: the attendance sheet of a حلقة (study section 12, D27-D34).
// Four statuses per student, the system's proposal for undecided rows,
// «الكل حاضرات», «اعتماد الحضور» once every student has a status, and
// «لم تُعقد» with a reason. The server decides who may write and until when.

import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import axios from "axios";
import { AlertTriangle, CheckCircle2, ChevronLeft, Hourglass, Info, RefreshCw } from "lucide-react";
import { Button } from "../ui/Button";
import { PageCard } from "../layout/PageCard";
import { cn } from "@/lib/utils";
import {
  ATTENDANCE_STATUSES,
  attendanceErrorKey,
  initialStatus,
  meetLeftovers,
  useAttendanceSheet,
  useMeetAttendanceAction,
  useNotHeld,
  useSaveAttendanceSheet,
  type AttendanceSheet,
  type AttendanceStatus,
  type MeetSheet,
  type SheetRow,
} from "../../data/attendance";
import { MeetFootnotes, MeetLeftovers } from "./MeetLeftovers";
import { formatDayTime, formatTime } from "./format";
import { useJoinHits } from "../../data/join";

const MAX_REASON = 300;

const REFUSALS = new Set([
  "attendance_edit_window_closed",
  "attendance_read_only",
  "session_cancelled",
  "permission_disabled",
  "forbidden",
]);

const STATUS_ON: Record<AttendanceStatus, string> = {
  present: "border-emerald-700 bg-emerald-700 text-white",
  late: "border-amber-600 bg-amber-500 text-[#1A1A1A]",
  excused: "border-sky-700 bg-sky-700 text-white",
  absent: "border-red-700 bg-red-700 text-white",
};

type T = (key: string, opts?: Record<string, unknown>) => string;

/** «عنوان الحلقة», else «الحلقة N». */
export function sheetLabel(t: T, title: string | null | undefined, sequenceNo: number | null | undefined): string {
  if (title && title.trim()) return title.trim();
  if (sequenceNo) return t("courses.sessionN", { n: sequenceNo });
  return t("sessions.untitledTitle");
}

/**
 * What the proposal rests on, per student. AF-030: the openings of the join
 * link («فتحت الرابط 2 مرة، أولها 16:02»), and for a switched حلقة both facts
 * («دخلت الغرفة 16:01 · فتحت الرابط …»).
 */
export function evidence(t: T, sheet: AttendanceSheet, row: SheetRow, language: string): string | null {
  const time = (iso: string) => formatTime(iso, sheet.timezone, language);
  const openings = typeof row.link_openings === "number" ? row.link_openings : null;
  const opened =
    openings && openings > 0
      ? t("attendance.evidence.opened", {
          n: openings,
          time: row.first_link_opening_at ? time(row.first_link_opening_at) : "—",
        })
      : null;
  const switched = !!sheet.venue_switched_at;
  if (sheet.kind === "live") {
    // A حلقة switched from Meet back to the room: her arrival may be a Meet
    // opening, not a room entry.
    const room = !row.joined_at
      ? t("attendance.evidence.notJoined")
      : row.attendance_source === "meet_click"
        ? t("attendance.evidence.meetOpenedAt", { time: time(row.joined_at) })
        : t(switched ? "attendance.evidence.inRoom" : "attendance.evidence.joinedAt", { time: time(row.joined_at) });
    return opened ? `${room} · ${opened}` : room;
  }
  if (sheet.kind === "meet") {
    // An older server: the clicks of AF-009.
    if (openings === null) {
      return row.join_clicks > 0 ? t("attendance.evidence.clicked") : t("attendance.evidence.notClicked");
    }
    const parts: string[] = [];
    if (switched && row.joined_at && row.attendance_source === "livekit") {
      parts.push(t("attendance.evidence.inRoom", { time: time(row.joined_at) }));
    }
    parts.push(opened ?? t("attendance.evidence.notOpened"));
    return parts.join(" · ");
  }
  return null;
}

interface Props {
  sessionId: string;
  /** Inside the حلقة page: nothing at all when the viewer may not see the sheet. */
  embedded?: boolean;
}

export function AttendanceSheetPanel({ sessionId, embedded = false }: Props) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const query = useAttendanceSheet(sessionId);
  const [edits, setEdits] = useState<Record<string, AttendanceStatus>>({});
  const [reasonDraft, setReasonDraft] = useState<string | null>(null);
  const [notHeldOpen, setNotHeldOpen] = useState(false);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  /** AF-035: the leftovers first, «كل الكشف» for every row. */
  const [view, setView] = useState<"leftovers" | "full">("leftovers");

  const done = (key: string) => {
    setEdits({});
    setReasonDraft(null);
    setNotHeldOpen(false);
    setMessage({ kind: "ok", text: t(key) });
  };
  const failed = (err: unknown) => setMessage({ kind: "error", text: t(attendanceErrorKey(err)) });
  const save = useSaveAttendanceSheet(sessionId, undefined, failed);
  const notHeld = useNotHeld(sessionId, () => done("attendance.saved.notHeld"), failed);

  if (query.isPending) {
    return embedded ? null : <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>;
  }
  if (query.isError || !query.data) {
    const status = axios.isAxiosError(query.error) ? query.error.response?.status : undefined;
    if (embedded) return null;
    return (
      <p role="alert" className="text-sm text-red-700">
        {t(status === 404 || status === 403 ? "attendance.errors.not_found" : "attendance.errors.load")}
      </p>
    );
  }

  const sheet = query.data;
  const meet = sheet.meet ?? null;
  const meetRead = meet?.state === "read";
  // AF-035: with Google's list read, a remaining student starts from the
  // leftovers' proposal, so both views show (and «اعتماد» sends) the same.
  const meetProposed = new Map<string, AttendanceStatus>(
    meetRead && meet ? meetLeftovers(meet).students.map((s) => [s.student_id, s.proposed]) : [],
  );
  const value = (r: SheetRow): AttendanceStatus | null =>
    r.student_id in edits ? edits[r.student_id] : (r.status ?? meetProposed.get(r.student_id) ?? initialStatus(r));
  // «اعتماد الحضور» stores every row as shown, proposals included; a plain
  // save stores only what was chosen, so an untouched proposal (absent for
  // someone who has not joined yet) never becomes a saved status.
  const changed = sheet.rows.filter((r) => value(r) !== null && value(r) !== r.status);
  const edited = sheet.rows.filter((r) => r.student_id in edits && edits[r.student_id] !== r.status);
  const allDecided = sheet.rows.length > 0 && sheet.rows.every((r) => value(r) !== null);
  const editable = sheet.can_edit;
  // W4: a free حلقة (no مقرر, so not tracked) can never be confirmed
  // (`can_confirm_now` needs a مقرر): no «اعتماد الحضور», one quiet line.
  const freeHalaqa = !sheet.tracked && !sheet.course_id;
  const busy = save.isPending || notHeld.isPending;
  const counts = Object.fromEntries(
    ATTENDANCE_STATUSES.map((s) => [s, sheet.rows.filter((r) => value(r) === s).length]),
  ) as Record<AttendanceStatus, number>;
  const isTeacher = sheet.editor === "teacher";
  const reason = reasonDraft ?? sheet.not_held_reason ?? "";

  const submit = (confirm: boolean) => {
    setMessage(null);
    save.mutate(
      { rows: (confirm ? changed : edited).map((r) => ({ student_id: r.student_id, status: value(r) })), confirm },
      { onSuccess: () => done(confirm ? "attendance.saved.confirmed" : "attendance.saved.saved") },
    );
  };

  // AF-035 (5.9.5): Google's list read, the sheet still open → only what is left.
  const leftoversFirst =
    !!meet && meet.state === "read" && (sheet.state === "open" || sheet.state === "not_due") && sheet.rows.length > 0;

  const label = sheetLabel(t, sheet.title, sheet.sequence_no);
  const when = formatDayTime(sheet.scheduled_at, sheet.timezone, lang);

  return (
    <section aria-labelledby={`att-${sessionId}`} data-testid="attendance-sheet" className="space-y-4">
      <div>
        <h2 id={`att-${sessionId}`} className="text-lg font-semibold text-[var(--color-text)]">
          {t("attendance.title")}
        </h2>
        <p className="mt-1 text-sm text-[var(--color-text-muted)]">
          <bdi>{sheet.room_name}</bdi> · <bdi>{label}</bdi> · {when}
        </p>
      </div>

      <StateBanner sheet={sheet} isTeacher={isTeacher} lang={lang} />

      {meet && sheet.state !== "cancelled" ? (
        <MeetStateLines sheet={sheet} meet={meet} sessionId={sessionId} lang={lang} />
      ) : null}

      {!editable && sheet.refusal && sheet.state !== "cancelled" ? (
        <p className="flex items-start gap-2 text-sm text-[var(--color-text-muted)]" data-testid="attendance-refusal">
          <Info className="mt-0.5 size-4 shrink-0" aria-hidden />
          {t(REFUSALS.has(sheet.refusal) ? `attendance.refusal.${sheet.refusal}` : "attendance.refusal.generic")}
        </p>
      ) : null}

      {leftoversFirst && view === "leftovers" ? (
        <MeetLeftovers
          sheet={{ ...sheet, meet: meet as MeetSheet }}
          sessionId={sessionId}
          lang={lang}
          edits={edits}
          setEdits={setEdits}
          onShowFull={() => setView("full")}
        />
      ) : sheet.state !== "cancelled" && sheet.rows.length > 0 ? (
        <>
          {leftoversFirst ? (
            <div className="flex justify-start">
              <button
                type="button"
                onClick={() => setView("leftovers")}
                className="inline-flex min-h-10 items-center gap-1 text-sm font-semibold text-[var(--color-primary)] hover:underline"
                data-testid="meet-back-to-leftovers"
              >
                <ChevronLeft className="size-4 rtl:rotate-180" aria-hidden />
                {t("att.meet.leftoversView")}
              </button>
            </div>
          ) : null}
          <p className="text-xs text-[var(--color-text-muted)]">
            {t(`attendance.kind.${sheet.kind}`, { n: sheet.late_after_minutes })}
          </p>
          {sheet.kind === "meet" && !meetRead ? (
            // AF-030 (plan 6.3): a redirect proves a click, not presence.
            // (AF-035: not once Google's own list has been read.)
            <p
              className="flex items-start gap-2 rounded-xl bg-amber-50 px-3 py-2 text-sm text-amber-900"
              role="note"
              data-testid="attendance-meet-proposal"
            >
              <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
              {t("attendance.meetProposal")}
            </p>
          ) : null}
          {sheet.venue_switched_at ? (
            <p className="text-xs text-[var(--color-text-muted)]" data-testid="attendance-switched">
              {/* The latest switch led to the mode the sheet is held in now. */}
              {t(sheet.kind === "live" ? "attendance.switchedRoom" : "attendance.switched", {
                time: formatTime(sheet.venue_switched_at, sheet.timezone, lang),
              })}
            </p>
          ) : null}

          <div className="flex flex-wrap items-center justify-between gap-2">
            <p className="text-sm text-[var(--color-text-muted)]" data-testid="attendance-counts">
              {t("attendance.counts", {
                present: counts.present,
                late: counts.late,
                excused: counts.excused,
                absent: counts.absent,
              })}
            </p>
            {editable ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={busy}
                onClick={() =>
                  setEdits(Object.fromEntries(sheet.rows.map((r) => [r.student_id, "present" as AttendanceStatus])))
                }
              >
                {t("attendance.allPresent")}
              </Button>
            ) : null}
          </div>

          <ul className="divide-y divide-border rounded-xl border border-border">
            {sheet.rows.map((r) => {
              const v = value(r);
              const proposed = r.status === null && r.proposed !== null && v === r.proposed;
              const ev = evidence(t, sheet, r, lang);
              return (
                <li key={r.student_id} className="p-3" data-testid={`attendance-row-${r.student_id}`}>
                  <div className="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-1">
                    <span className="font-medium text-[var(--color-text)]">
                      <bdi>{r.student_full_name || r.student_name}</bdi>
                    </span>
                    <span className="flex items-center gap-2 text-xs text-[var(--color-text-muted)]">
                      {ev}
                      {proposed ? (
                        <span className="rounded-full bg-amber-100 px-2 py-0.5 text-amber-900">
                          {t("attendance.proposed")}
                        </span>
                      ) : null}
                    </span>
                  </div>
                  {meet ? <MeetRowFacts sheet={sheet} row={r} sessionId={sessionId} lang={lang} /> : null}
                  <div
                    role="radiogroup"
                    aria-label={r.student_full_name || r.student_name}
                    className="mt-2 grid grid-cols-4 gap-1"
                  >
                    {ATTENDANCE_STATUSES.map((s) => (
                      <button
                        key={s}
                        type="button"
                        role="radio"
                        aria-checked={v === s}
                        disabled={!editable || busy}
                        onClick={() => setEdits((prev) => ({ ...prev, [r.student_id]: s }))}
                        className={cn(
                          "min-h-10 rounded-lg border px-1 text-xs font-medium transition-colors sm:text-sm",
                          v === s
                            ? STATUS_ON[s]
                            : "border-border bg-[var(--color-surface)] text-[var(--color-text)] hover:bg-muted",
                          "disabled:cursor-not-allowed disabled:opacity-60",
                        )}
                      >
                        {t(`attendance.status.${s}`)}
                      </button>
                    ))}
                  </div>
                </li>
              );
            })}
          </ul>

          {editable ? (
            <div className="flex flex-wrap items-center justify-end gap-2">
              {sheet.state !== "not_held" ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  disabled={busy || !sheet.can_confirm_now}
                  onClick={() => setNotHeldOpen((o) => !o)}
                  aria-expanded={notHeldOpen}
                >
                  {t("attendance.notHeld.button")}
                </Button>
              ) : null}
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={busy || edited.length === 0}
                onClick={() => submit(false)}
              >
                {sheet.state === "confirmed" ? t("attendance.saveChanges") : t("attendance.save")}
              </Button>
              {sheet.state !== "confirmed" && !freeHalaqa ? (
                <Button
                  type="button"
                  size="sm"
                  disabled={busy || !allDecided || !sheet.can_confirm_now}
                  onClick={() => submit(true)}
                  data-testid="attendance-confirm"
                >
                  {t("attendance.confirm")}
                </Button>
              ) : null}
            </div>
          ) : null}
          {editable && sheet.state !== "confirmed" && !allDecided && !freeHalaqa ? (
            <p className="text-end text-xs text-[var(--color-text-muted)]">{t("attendance.confirmNeedsAll")}</p>
          ) : null}
          {editable && sheet.tracked && !sheet.can_confirm_now ? (
            <p className="text-end text-xs text-[var(--color-text-muted)]">{t("attendance.confirmAfterStart")}</p>
          ) : null}
          {editable && freeHalaqa ? (
            <p className="text-end text-xs text-[var(--color-text-muted)]" data-testid="attendance-free-halaqa">
              {t("attendance.freeHalaqa")}
            </p>
          ) : null}

          {meetRead && meet ? <MeetFootnotes meet={meet} t={t} /> : null}

          {editable && (notHeldOpen || sheet.state === "not_held") ? (
            <form
              className="space-y-2 rounded-xl border border-border p-3"
              onSubmit={(e) => {
                e.preventDefault();
                setMessage(null);
                notHeld.mutate({ reason: reason.trim() });
              }}
            >
              <label htmlFor={`not-held-${sessionId}`} className="text-sm font-medium">
                {t("attendance.notHeld.reasonLabel")}
              </label>
              <textarea
                id={`not-held-${sessionId}`}
                className="block min-h-20 w-full rounded-lg border border-border bg-[var(--color-surface)] p-2 text-sm"
                maxLength={MAX_REASON}
                value={reason}
                onChange={(e) => setReasonDraft(e.target.value)}
                placeholder={t("attendance.notHeld.placeholder")}
              />
              <div className="flex items-center justify-between gap-2">
                <span className="text-xs text-[var(--color-text-muted)]">
                  {t("attendance.notHeld.count", { n: reason.length, max: MAX_REASON })}
                </span>
                <Button type="submit" size="sm" variant="secondary" disabled={busy || !reason.trim()}>
                  {sheet.state === "not_held" ? t("attendance.notHeld.update") : t("attendance.notHeld.submit")}
                </Button>
              </div>
            </form>
          ) : null}
        </>
      ) : sheet.state !== "cancelled" ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("attendance.noStudents")}</p>
      ) : null}

      {message ? (
        <p
          role={message.kind === "error" ? "alert" : "status"}
          className={cn("text-sm", message.kind === "error" ? "text-red-700" : "text-emerald-800")}
        >
          {message.text}
        </p>
      ) : null}

      {sheet.kind !== "in_person" && sheet.state !== "cancelled" ? (
        <JoinHitsList sessionId={sessionId} timezone={sheet.timezone} lang={lang} />
      ) : null}
    </section>
  );
}

/** Where a row's status came from (AF-035, 5.9.8): a person, Google Meet, or the Afifa room. */
export function rowSource(r: SheetRow): "teacher" | "meet" | "room" | null {
  if (r.marked_by_name) return "teacher";
  if (r.attendance_source === "google_meet_api") return "meet";
  if (r.attendance_source === "livekit") return "room";
  return null;
}

/**
 * AF-035 (5.9.7): under a row of the full sheet, who wrote it, Google's facts
 * («في Google Meet من … إلى …»), «عدّلتها الأميرة» when a person changed a row
 * Google had facts for, and «بحساب آخر أكّدتِه» with «ليست هي».
 */
function MeetRowFacts({
  sheet,
  row,
  sessionId,
  lang,
}: {
  sheet: AttendanceSheet;
  row: SheetRow;
  sessionId: string;
  lang: string;
}) {
  const { t } = useTranslation();
  const [error, setError] = useState<string | null>(null);
  const action = useMeetAttendanceAction(sessionId, (err) => setError(t(attendanceErrorKey(err))));
  const tz = sheet.timezone;
  const source = rowSource(row);
  const fromGoogle = !!row.meet_first_joined_at;
  const edited = !!row.marked_by_name && fromGoogle;
  const lines: ReactNode[] = [];
  if (edited) {
    lines.push(
      <span key="edited" data-testid="meet-row-edited">
        {t("att.meet.editedByName", {
          name: `⁨${row.marked_by_name}⁩`,
          time: row.marked_at ? formatDayTime(row.marked_at, tz, lang) : "—",
        })}
      </span>,
    );
  } else if (source) {
    lines.push(
      <span key="source" data-testid="meet-row-source">
        {t(`att.meet.source.${source}`)}
      </span>,
    );
  }
  if (fromGoogle) {
    lines.push(
      <span key="in-meet" data-testid="meet-row-in-meet">
        {t("att.meet.inMeet", {
          from: formatTime(row.meet_first_joined_at as string, tz, lang),
          to: row.meet_last_left_at ? formatTime(row.meet_last_left_at, tz, lang) : t("att.meet.stillIn"),
          m: Math.round((row.present_seconds ?? 0) / 60),
        })}
      </span>,
    );
  }
  const remembered = row.matched_by === "remembered";
  if (lines.length === 0 && !remembered) return null;
  return (
    <div className="mt-1 space-y-0.5 text-xs text-[var(--color-text-muted)]" data-testid={`meet-row-facts-${row.student_id}`}>
      {lines.length > 0 ? <p className="flex min-w-0 flex-wrap gap-x-2 break-words">{lines}</p> : null}
      {remembered ? (
        <p className="flex min-w-0 flex-wrap items-center gap-x-2" data-testid="meet-row-remembered">
          <span>{t("att.meet.viaRemembered")}</span>
          {sheet.can_edit ? (
            <button
              type="button"
              className="min-h-8 font-semibold text-[var(--color-primary)] hover:underline disabled:opacity-60"
              disabled={action.isPending}
              onClick={() => {
                setError(null);
                action.mutate({ action: "not-her", student_id: row.student_id });
              }}
            >
              {t("att.meet.notHer")}
            </button>
          ) : null}
        </p>
      ) : null}
      {error ? (
        <p role="alert" className="text-red-700">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** AF-035: how the sheet was confirmed, Google's list not read yet / not given, and «أعيدي الجلب من Google». */
function MeetStateLines({
  sheet,
  meet,
  sessionId,
  lang,
}: {
  sheet: AttendanceSheet;
  meet: MeetSheet;
  sessionId: string;
  lang: string;
}) {
  const { t } = useTranslation();
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const action = useMeetAttendanceAction(sessionId, (err) => setMessage({ kind: "error", text: t(attendanceErrorKey(err)) }));
  const how = meet.confirmed_how;
  return (
    <div className="space-y-2" data-testid="meet-state-lines">
      {how === "auto_matched" && sheet.state === "confirmed" ? (
        <Banner tone="green" testId="meet-auto-confirmed">
          {t("att.meet.autoConfirmed")}
        </Banner>
      ) : null}
      {how === "auto_closed" && sheet.state === "confirmed" ? (
        <Banner tone="gray" testId="meet-auto-closed">
          {t("att.meet.autoClosed")}
        </Banner>
      ) : null}
      {meet.state === "waiting" ? (
        <div
          className="flex items-start gap-2 rounded-xl border border-sky-200 bg-sky-50 p-3 text-sm text-sky-950"
          role="status"
          data-testid="meet-waiting"
        >
          <Hourglass className="mt-0.5 size-4 shrink-0" aria-hidden />
          <p className="min-w-0">
            {t("att.meet.waiting")}
            {meet.next_try_at ? (
              <>
                {" "}
                {t("att.meet.nextTry", { time: formatTime(meet.next_try_at, sheet.timezone, lang) })}
              </>
            ) : null}
          </p>
        </div>
      ) : null}
      {meet.state === "none" ? (
        <p className="flex items-start gap-2 text-sm text-[var(--color-text-muted)]" data-testid="meet-none">
          <Info className="mt-0.5 size-4 shrink-0" aria-hidden />
          {t("att.meet.none")}
        </p>
      ) : null}
      {meet.can_refetch ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          loading={action.isPending}
          data-testid="meet-refetch"
          onClick={() => {
            setMessage(null);
            action.mutate(
              { action: "refetch" },
              { onSuccess: () => setMessage({ kind: "ok", text: t("att.meet.refetched") }) },
            );
          }}
        >
          <RefreshCw className="size-4" aria-hidden />
          {t("att.meet.refetch")}
        </Button>
      ) : null}
      {message ? (
        <p role={message.kind === "error" ? "alert" : "status"} className={cn("text-sm", message.kind === "error" ? "text-red-700" : "text-emerald-800")}>
          {message.text}
        </p>
      ) : null}
    </div>
  );
}

const OUTCOME_KEYS: Record<string, string> = {
  not_open: "join.notOpenTitle",
  ended: "join.ended",
  cancelled: "join.cancelled",
  none: "join.none",
  not_enrolled: "join.notEnrolled",
  in_person: "delivery.inPerson",
};

/** AF-030: «سجل فتح الرابط» (`GET /api/sessions/{id}/join-hits`), read when opened. */
function JoinHitsList({ sessionId, timezone, lang }: { sessionId: string; timezone: string; lang: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const hits = useJoinHits(sessionId, open);
  return (
    <details
      className="rounded-xl border border-border p-3 text-sm"
      data-testid="attendance-join-hits"
      onToggle={(e) => setOpen((e.currentTarget as HTMLDetailsElement).open)}
    >
      <summary className="cursor-pointer font-medium text-[var(--color-text)]">{t("attendance.hits.title")}</summary>
      {!open ? null : hits.isPending ? (
        <p className="mt-2 text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : hits.isError ? (
        <p className="mt-2 text-red-700" role="alert">
          {t("attendance.errors.load")}
        </p>
      ) : (hits.data ?? []).length === 0 ? (
        <p className="mt-2 text-[var(--color-text-muted)]">{t("attendance.hits.empty")}</p>
      ) : (
        <ul className="mt-2 space-y-1">
          {(hits.data ?? []).map((h, i) => {
            const where =
              h.outcome === "enter" || h.outcome === "wait_start"
                ? t(h.mode === "google_meet" ? "delivery.meet" : h.mode === "in_person" ? "delivery.inPerson" : "delivery.afifa")
                : t(OUTCOME_KEYS[h.outcome] ?? "join.error");
            return (
              <li key={`${h.user_id}-${h.hit_at}-${i}`} className="text-[var(--color-text-muted)]">
                {/* Isolated so an Arabic name does not reorder an English line. */}
                {t("attendance.hits.row", {
                  name: `⁨${h.name}⁩`,
                  time: `⁨${formatTime(h.hit_at, timezone, lang)}⁩`,
                  where,
                })}
              </li>
            );
          })}
        </ul>
      )}
    </details>
  );
}

function StateBanner({ sheet, isTeacher, lang }: { sheet: AttendanceSheet; isTeacher: boolean; lang: string }) {
  const { t } = useTranslation();
  const at = (iso: string) => formatDayTime(iso, sheet.timezone, lang);
  const admins = sheet.notice_to === "admins";
  switch (sheet.state) {
    case "cancelled":
      return <Banner tone="gray">{t("attendance.state.cancelled")}</Banner>;
    case "not_held":
      return (
        <Banner tone="gray" testId="attendance-banner-not-held">
          {t("attendance.state.notHeld", { reason: sheet.not_held_reason ?? "" })}
        </Banner>
      );
    case "confirmed":
      return (
        <Banner tone="green" testId="attendance-banner-confirmed">
          {sheet.confirmed_by_name
            ? t("attendance.state.confirmedBy", { time: at(sheet.confirmed_at ?? ""), name: sheet.confirmed_by_name })
            : t("attendance.state.confirmed", { time: at(sheet.confirmed_at ?? "") })}
          {sheet.edit_until ? <> {t("attendance.state.editUntil", { time: at(sheet.edit_until) })}</> : null}
        </Banner>
      );
    case "open":
      return (
        <Banner tone="amber" testId="attendance-banner-open">
          {t("attendance.state.open", { time: at(sheet.due_at) })}{" "}
          {sheet.supervisor_told_at
            ? t(admins ? "attendance.state.toldAdmins" : isTeacher ? "attendance.state.toldYours" : "attendance.state.told", {
                time: at(sheet.supervisor_told_at),
              })
            : sheet.notice_at
              ? t(
                  admins
                    ? "attendance.state.willTellAdmins"
                    : isTeacher
                      ? "attendance.state.willTellYours"
                      : "attendance.state.willTell",
                  { time: at(sheet.notice_at) },
                )
              : null}
        </Banner>
      );
    default:
      return sheet.tracked ? (
        <Banner tone="gray">{t("attendance.state.notDue", { time: at(sheet.due_at) })}</Banner>
      ) : null;
  }
}

function Banner({
  tone,
  children,
  testId,
}: {
  tone: "amber" | "green" | "gray";
  children: ReactNode;
  testId?: string;
}) {
  const Icon = tone === "amber" ? AlertTriangle : tone === "green" ? CheckCircle2 : Info;
  return (
    <div
      data-testid={testId}
      className={cn(
        "flex items-start gap-2 rounded-xl border p-3 text-sm",
        tone === "amber" && "border-amber-300 bg-amber-50 text-amber-950",
        tone === "green" && "border-emerald-300 bg-emerald-50 text-emerald-950",
        tone === "gray" && "border-border bg-muted/40 text-[var(--color-text)]",
      )}
    >
      <Icon className="mt-0.5 size-4 shrink-0" aria-hidden />
      <p>{children}</p>
    </div>
  );
}

/**
 * The sheet as a card on the حلقة page: nothing while it loads or when the
 * viewer may not see it (the server answers 403/404).
 */
export function AttendanceSheetCard({ sessionId }: { sessionId: string }) {
  const query = useAttendanceSheet(sessionId);
  if (!query.data) return null;
  return (
    <PageCard>
      <AttendanceSheetPanel sessionId={sessionId} embedded />
    </PageCard>
  );
}

/** A student's own status on a course حلقة, once it has one. */
export function MyAttendanceLine({ status }: { status: string | null | undefined }) {
  const { t } = useTranslation();
  if (!status || !(ATTENDANCE_STATUSES as readonly string[]).includes(status)) return null;
  return (
    <PageCard>
      <p className="text-sm" data-testid="my-attendance">
        {t("attendance.mine", { status: t(`attendance.status.${status}`) })}
      </p>
    </PageCard>
  );
}
