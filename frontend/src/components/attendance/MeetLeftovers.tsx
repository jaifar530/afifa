// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-035 (plan 5.9.5): the leftovers screen, the first view of the sheet for a
// حلقة held in a room Afifa made, once Google's list has been read. Only what
// still needs the أميرة: people in the meeting nobody was tied to, and students
// with a seat not accounted for. Designed for a phone, 390 px wide, right to left.

import { useEffect, useMemo, useState, type Dispatch, type SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight, CheckCircle2, UserRound } from "lucide-react";
import { Button } from "../ui/Button";
import { BottomSheet } from "../ui/BottomSheet";
import { cn } from "@/lib/utils";
import {
  ATTENDANCE_STATUSES,
  attendanceErrorKey,
  initialStatus,
  meetLeftovers,
  useMeetAttendanceAction,
  useSaveAttendanceSheet,
  type AttendanceSheet,
  type AttendanceStatus,
  type MeetParticipant,
  type MeetSheet,
  type MeetStudent,
} from "../../data/attendance";
import { formatTime } from "./format";
import { useAuthStore } from "../../stores/authStore";

/** How long «تراجع» stays after an assignment. */
export const UNDO_MS = 8_000;

export const STATUS_ON: Record<AttendanceStatus, string> = {
  present: "border-emerald-700 bg-emerald-700 text-white",
  late: "border-amber-600 bg-amber-500 text-[#1A1A1A]",
  excused: "border-sky-700 bg-sky-700 text-white",
  absent: "border-red-700 bg-red-700 text-white",
};

type T = (key: string, opts?: Record<string, unknown>) => string;

const CATEGORY_KEY: Record<string, string> = {
  guest: "att.meet.guest",
  unregistered: "att.meet.unregistered",
  other_user: "att.meet.otherUser",
};

export function minutesOf(seconds: number | null | undefined): number {
  return typeof seconds === "number" && seconds > 0 ? Math.round(seconds / 60) : 0;
}

/** A signed-in account that is nobody else's in Afifa can be remembered for her (5.9.5). */
export function rememberable(p: MeetParticipant): boolean {
  return p.kind === "signed_in" && p.category !== "other_user" && p.can_remember !== false;
}

/** «16:03 – 16:58 (55 د)»; a person still inside reads «الآن». */
export function timesLine(
  t: T,
  from: string | null | undefined,
  to: string | null | undefined,
  seconds: number | null | undefined,
  tz: string,
  lang: string,
): string | null {
  if (!from) return null;
  return t("att.meet.times", {
    from: formatTime(from, tz, lang),
    to: to ? formatTime(to, tz, lang) : t("att.meet.stillIn"),
    m: minutesOf(seconds),
  });
}

/** The hint under a remaining student (what AF-030's log, or Google, knows of her). */
export function studentHint(t: T, s: MeetStudent, meet: MeetSheet, tz: string, lang: string): string {
  if (s.reason === "short_stay") {
    return t("att.meet.shortStay", { count: minutesOf(s.present_seconds), of: minutesOf(meet.held_seconds) });
  }
  return s.opened_link_at
    ? t("att.meet.openedNotSeen", { time: formatTime(s.opened_link_at, tz, lang) })
    : t("att.meet.neverOpened");
}

interface Props {
  sheet: AttendanceSheet & { meet: MeetSheet };
  sessionId: string;
  lang: string;
  /** Her picks, shared with the full sheet so «كل الكشف» and back keeps them. */
  edits: Record<string, AttendanceStatus>;
  setEdits: Dispatch<SetStateAction<Record<string, AttendanceStatus>>>;
  onShowFull: () => void;
}

export function MeetLeftovers({ sheet, sessionId, lang, edits, setEdits, onShowFull }: Props) {
  const { t } = useTranslation();
  const meet = sheet.meet;
  const tz = sheet.timezone;
  const { participants, students, total, recognised } = meetLeftovers(meet);
  const [choosing, setChoosing] = useState<MeetParticipant | null>(null);
  const [remember, setRemember] = useState(true);
  const [undo, setUndo] = useState<{ studentId: string; name: string } | null>(null);
  const [listOpen, setListOpen] = useState(false);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);

  const failed = (err: unknown) => setMessage({ kind: "error", text: t(attendanceErrorKey(err)) });
  const action = useMeetAttendanceAction(sessionId, failed);
  const save = useSaveAttendanceSheet(sessionId, undefined, failed);
  const busy = action.isPending || save.isPending;
  const editable = sheet.can_edit;
  // «هذه أنا» is hers alone: a مشرفة must not claim an account as the أميرة's.
  // (`editor` "teacher" is the room's owner; her id is checked as well.)
  const viewerId = useAuthStore((s) => s.user?.id ?? null);
  const isTeacher = sheet.editor === "teacher" || (!!viewerId && viewerId === sheet.teacher_id);

  useEffect(() => {
    if (!undo) return;
    const id = window.setTimeout(() => setUndo(null), UNDO_MS);
    return () => window.clearTimeout(id);
  }, [undo]);

  const studentsById = useMemo(() => new Map(students.map((s) => [s.student_id, s])), [students]);
  const value = (s: MeetStudent): AttendanceStatus => edits[s.student_id] ?? s.proposed ?? "absent";

  // The twelve already written (tap on the summary): rows Google gave facts for
  // that are not among the remaining students.
  const present = sheet.rows.filter(
    (r) => !studentsById.has(r.student_id) && !!r.meet_first_joined_at && (r.status === "present" || r.status === "late"),
  );

  const nothingLeft = participants.length === 0 && students.length === 0;

  const openChooser = (p: MeetParticipant) => {
    setMessage(null);
    setRemember(rememberable(p));
    setChoosing(p);
  };

  const assign = (p: MeetParticipant, studentId: string, name: string, keep: boolean) => {
    setMessage(null);
    action.mutate(
      { action: "assign", participant_id: p.id, student_id: studentId, remember: keep && rememberable(p) },
      {
        onSuccess: () => {
          setChoosing(null);
          setUndo({ studentId, name });
        },
      },
    );
  };

  const confirm = () => {
    setMessage(null);
    // Every undecided row goes with the status shown (the proposal «غائبة» for
    // a remaining student), so the server's "every row has a status" holds.
    const rows = sheet.rows.flatMap((r) => {
      const s = studentsById.get(r.student_id);
      const v = s ? value(s) : r.status === null ? initialStatus(r) : null;
      if (!v || v === r.status) return [];
      return [{ student_id: r.student_id, status: v }];
    });
    save.mutate(
      { rows, confirm: true },
      {
        onSuccess: () => {
          setEdits({});
          setMessage({ kind: "ok", text: t("attendance.saved.confirmed") });
        },
      },
    );
  };

  // W4: a free حلقة (no published مقرر: `tracked` false) is never confirmed;
  // her picks for the remaining students are saved as they are.
  const tracked = sheet.tracked !== false;
  const picked = students.flatMap((s) => {
    const v = edits[s.student_id];
    const r = sheet.rows.find((row) => row.student_id === s.student_id);
    return v && v !== r?.status ? [{ student_id: s.student_id, status: v }] : [];
  });
  const saveOnly = () => {
    setMessage(null);
    save.mutate(
      { rows: picked, confirm: false },
      {
        onSuccess: () => {
          setEdits({});
          setMessage({ kind: "ok", text: t("attendance.saved.saved") });
        },
      },
    );
  };

  return (
    <div className="min-w-0 space-y-4" data-testid="meet-leftovers">
      <div className="flex justify-end">
        <button
          type="button"
          onClick={onShowFull}
          className="inline-flex min-h-10 items-center gap-1 text-sm font-semibold text-[var(--color-primary)] hover:underline"
          data-testid="meet-full-sheet"
        >
          {t("att.meet.fullSheet")}
          <ChevronRight className="size-4 rtl:rotate-180" aria-hidden />
        </button>
      </div>

      <div className="rounded-xl border border-emerald-300 bg-emerald-50 text-emerald-950">
        <button
          type="button"
          className="flex min-h-12 w-full min-w-0 items-center gap-2 px-3 py-2 text-start text-sm font-medium"
          aria-expanded={listOpen}
          onClick={() => setListOpen((o) => !o)}
          data-testid="meet-summary"
        >
          <CheckCircle2 className="size-4 shrink-0" aria-hidden />
          <span className="min-w-0 flex-1 break-words">{t("att.meet.summary", { n: recognised, total })}</span>
          <ChevronDown className={cn("size-4 shrink-0 transition-transform", listOpen && "rotate-180")} aria-hidden />
        </button>
        {listOpen ? (
          <ul className="space-y-1 border-t border-emerald-200 px-3 py-2 text-sm" data-testid="meet-present-list">
            {present.map((r) => (
              <li key={r.student_id} className="flex min-w-0 flex-wrap justify-between gap-x-2">
                <bdi className="min-w-0 break-words">{r.student_full_name || r.student_name}</bdi>
                <span className="text-xs text-emerald-900">
                  {timesLine(t, r.meet_first_joined_at, r.meet_last_left_at, r.present_seconds, tz, lang)}
                </span>
              </li>
            ))}
          </ul>
        ) : null}
      </div>

      <p className="text-base font-semibold text-[var(--color-text)]" data-testid="meet-left">
        {t("att.meet.left", { n: students.length, total })}
      </p>

      {undo ? (
        <div
          className="flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-xl bg-gray-900 px-3 py-2 text-sm text-white"
          role="status"
          data-testid="meet-undo"
        >
          <span className="min-w-0 break-words">{t("att.meet.assigned", { name: `⁨${undo.name}⁩` })}</span>
          <button
            type="button"
            className="min-h-10 px-2 font-semibold underline"
            disabled={busy}
            onClick={() => {
              const studentId = undo.studentId;
              setUndo(null);
              action.mutate({ action: "not-her", student_id: studentId });
            }}
          >
            {t("att.meet.undo")}
          </button>
        </div>
      ) : null}

      {participants.length > 0 ? (
        <section className="space-y-2" aria-labelledby="meet-unknown-heading">
          <h3 id="meet-unknown-heading" className="text-sm font-semibold text-[var(--color-text)]">
            {t("att.meet.unknownHeading", { n: participants.length })}
          </h3>
          {participants.map((p) => (
            <ParticipantCard
              key={p.id}
              p={p}
              t={t}
              tz={tz}
              lang={lang}
              disabled={!editable || busy}
              onYes={() => p.suggestion && assign(p, p.suggestion.student_id, p.suggestion.name, true)}
              onChoose={() => openChooser(p)}
              onNotMine={() => {
                setMessage(null);
                action.mutate({ action: "not-mine", participant_id: p.id });
              }}
            />
          ))}
        </section>
      ) : null}

      {students.length > 0 ? (
        <section className="space-y-2" aria-labelledby="meet-missing-heading">
          <h3 id="meet-missing-heading" className="text-sm font-semibold text-[var(--color-text)]">
            {t("att.meet.missingHeading", { n: students.length })}
          </h3>
          <ul className="divide-y divide-border rounded-xl border border-border">
            {students.map((s) => {
              const v = value(s);
              return (
                <li key={s.student_id} className="min-w-0 p-3" data-testid={`meet-student-${s.student_id}`}>
                  <p className="break-words font-medium text-[var(--color-text)]">
                    <bdi>{s.name}</bdi>
                  </p>
                  <p className="mt-0.5 break-words text-xs text-[var(--color-text-muted)]">
                    {studentHint(t, s, meet, tz, lang)}
                  </p>
                  <div role="radiogroup" aria-label={s.name} className="mt-2 grid grid-cols-4 gap-1">
                    {ATTENDANCE_STATUSES.map((st) => (
                      <button
                        key={st}
                        type="button"
                        role="radio"
                        aria-checked={v === st}
                        disabled={!editable || busy}
                        onClick={() => setEdits((prev) => ({ ...prev, [s.student_id]: st }))}
                        className={cn(
                          "min-h-10 min-w-0 rounded-lg border px-1 text-xs font-medium transition-colors sm:text-sm",
                          v === st
                            ? STATUS_ON[st]
                            : "border-border bg-[var(--color-surface)] text-[var(--color-text)] hover:bg-muted",
                          "disabled:cursor-not-allowed disabled:opacity-60",
                        )}
                      >
                        {t(`attendance.status.${st}`)}
                      </button>
                    ))}
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      ) : null}

      <MeetFootnotes meet={meet} t={t} />

      {message ? (
        <p
          role={message.kind === "error" ? "alert" : "status"}
          className={cn("text-sm", message.kind === "error" ? "text-red-700" : "text-emerald-800")}
        >
          {message.text}
        </p>
      ) : null}

      {!tracked ? (
        <p className="text-xs text-[var(--color-text-muted)]" data-testid="meet-free-halaqa">
          {t("attendance.freeHalaqa")}
        </p>
      ) : null}

      {editable && !tracked && picked.length > 0 ? (
        <div className="sticky bottom-0 z-10 -mx-1 bg-[var(--color-surface)] px-1 pb-[max(0.5rem,env(safe-area-inset-bottom))] pt-2">
          <Button
            type="button"
            size="lg"
            fullWidth
            disabled={busy}
            loading={save.isPending}
            onClick={saveOnly}
            data-testid="meet-save"
          >
            {t("attendance.save")}
          </Button>
        </div>
      ) : null}

      {editable && tracked ? (
        <div className="sticky bottom-0 z-10 -mx-1 bg-[var(--color-surface)] px-1 pb-[max(0.5rem,env(safe-area-inset-bottom))] pt-2">
          <Button
            type="button"
            size="lg"
            fullWidth
            disabled={busy || !sheet.can_confirm_now}
            loading={save.isPending}
            onClick={confirm}
            data-testid="meet-confirm"
          >
            {nothingLeft ? t("att.meet.confirmNothingLeft") : t("att.meet.confirm")}
          </Button>
          {!sheet.can_confirm_now ? (
            <p className="mt-1 text-center text-xs text-[var(--color-text-muted)]">{t("attendance.confirmAfterStart")}</p>
          ) : null}
        </div>
      ) : null}

      <BottomSheet
        open={choosing !== null}
        onOpenChange={(o) => {
          if (!o) setChoosing(null);
        }}
        title={t("att.meet.choose")}
        footer={
          choosing && rememberable(choosing) ? (
            <label className="flex min-h-12 items-center gap-3 pb-1 text-sm text-[var(--color-text)]" data-testid="meet-remember">
              <input
                type="checkbox"
                className="size-5 shrink-0"
                checked={remember}
                onChange={(e) => setRemember(e.target.checked)}
              />
              <span className="min-w-0">{t("att.meet.remember")}</span>
            </label>
          ) : undefined
        }
      >
        {choosing ? (
          <div className="space-y-2 pb-2" data-testid="meet-chooser">
            <p className="text-base font-semibold text-[var(--color-text)]">
              {t("att.meet.choose")}
              {choosing.display_name ? (
                <>
                  {" · "}
                  <bdi>«{choosing.display_name}»</bdi>
                </>
              ) : null}
            </p>
            <p className="text-xs text-[var(--color-text-muted)]">{t("att.meet.chooseHint")}</p>
            <ul className="space-y-1">
              {isTeacher && meet.teacher_recognised === false && choosing.kind === "signed_in" && choosing.category !== "other_user" ? (
                <li>
                  <button
                    type="button"
                    disabled={busy}
                    className="flex min-h-12 w-full items-center gap-2 rounded-xl border border-[var(--color-primary)] px-3 text-start text-sm font-semibold text-[var(--color-primary)] disabled:opacity-60"
                    data-testid="meet-this-is-me"
                    onClick={() =>
                      action.mutate(
                        { action: "this-is-me", participant_id: choosing.id },
                        { onSuccess: () => setChoosing(null) },
                      )
                    }
                  >
                    <UserRound className="size-4 shrink-0" aria-hidden />
                    {t("att.meet.thisIsMe")}
                  </button>
                </li>
              ) : null}
              {students.map((s) => (
                <li key={s.student_id}>
                  <button
                    type="button"
                    disabled={busy}
                    className="flex min-h-12 w-full min-w-0 items-center rounded-xl border border-border px-3 text-start text-sm text-[var(--color-text)] hover:bg-muted disabled:opacity-60"
                    data-testid={`meet-choose-${s.student_id}`}
                    onClick={() => assign(choosing, s.student_id, s.name, remember)}
                  >
                    <bdi className="min-w-0 break-words">{s.name}</bdi>
                  </button>
                </li>
              ))}
            </ul>
          </div>
        ) : null}
      </BottomSheet>
    </div>
  );
}

function ParticipantCard({
  p,
  t,
  tz,
  lang,
  disabled,
  onYes,
  onChoose,
  onNotMine,
}: {
  p: MeetParticipant;
  t: T;
  tz: string;
  lang: string;
  disabled: boolean;
  onYes: () => void;
  onChoose: () => void;
  onNotMine: () => void;
}) {
  const name = p.display_name || p.other_user_name || "—";
  const times = timesLine(t, p.first_joined_at, p.last_left_at, p.present_seconds, tz, lang);
  const category = t(CATEGORY_KEY[p.category] ?? "att.meet.unregistered");
  return (
    <div className="min-w-0 space-y-2 rounded-xl border border-border p-3" data-testid={`meet-participant-${p.id}`}>
      <p className="break-words font-medium text-[var(--color-text)]">
        «<bdi>{name}</bdi>»
        {p.category === "other_user" && p.other_user_name && p.other_user_name !== p.display_name ? (
          <span className="text-sm font-normal text-[var(--color-text-muted)]">
            {" · "}
            <bdi>{p.other_user_name}</bdi>
          </span>
        ) : null}
      </p>
      <p className="break-words text-xs text-[var(--color-text-muted)]">
        {category}
        {times ? <> · {times}</> : null}
      </p>
      {p.suggestion ? (
        <div className="flex min-w-0 flex-wrap items-center justify-between gap-2" data-testid="meet-suggestion">
          <span className="min-w-0 break-words text-sm text-[var(--color-text)]">
            {t("att.meet.maybe", { name: `⁨${p.suggestion.name}⁩` })}
          </span>
          <Button type="button" size="sm" className="min-h-10 min-w-0 whitespace-normal" disabled={disabled} onClick={onYes}>
            {t("att.meet.yesHer")}
          </Button>
        </div>
      ) : null}
      <div className="grid grid-cols-2 gap-2">
        <Button type="button" variant="outline" size="sm" className="min-h-10 min-w-0 whitespace-normal" disabled={disabled} onClick={onChoose}>
          {t("att.meet.choose")}
        </Button>
        <Button type="button" variant="ghost" size="sm" className="min-h-10 min-w-0 whitespace-normal" disabled={disabled} onClick={onNotMine}>
          {t("att.meet.notMine")}
        </Button>
      </div>
    </div>
  );
}

/** «زائرة من الإدارة: …» and «غير مسجّلات: n» under the lists. */
export function MeetFootnotes({ meet, t }: { meet: MeetSheet; t: T }) {
  const visitors = Array.isArray(meet.staff_visitors) ? meet.staff_visitors : [];
  const unregistered = meet.unregistered_count ?? 0;
  if (visitors.length === 0 && unregistered <= 0) return null;
  return (
    <div className="space-y-1 text-xs text-[var(--color-text-muted)]" data-testid="meet-footnotes">
      {visitors.length > 0 ? (
        <p className="break-words">{t("att.meet.staffVisitors", { names: visitors.map((v) => `⁨${v.name}⁩`).join("، ") })}</p>
      ) : null}
      {unregistered > 0 ? <p>{t("att.meet.unregisteredCount", { n: unregistered })}</p> : null}
    </div>
  );
}
