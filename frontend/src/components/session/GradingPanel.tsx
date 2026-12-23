// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, X } from "lucide-react";
import type { RecitationGrade, RecitationPublic } from "../../types";
import type { SessionParticipant } from "../../hooks/useSessionState";
import {
  getAllSurahs,
  getSurahAyahCount,
  getSurahName,
  getSurahNameWithArabic,
} from "../../lib/quranService";
import type { Riwaya } from "../../lib/quranService";
import { cn } from "@/lib/utils";
import {
  FormSelect,
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { courseSurahOf, defaultSurahFor } from "../../lib/courseSurah";
import { GradeBadge } from "../recitations/GradeBadge";
import {
  useCompletePlanRecitation,
  useCreateAndGradeRecitation,
  useCreatePlannedTarget,
  useRecitationsFeed,
} from "../../data/recitations";

const GRADE_ORDER: RecitationGrade[] = ["excellent", "good", "needs_work", "weak"];
const GRADE_COLORS: Record<RecitationGrade, string> = {
  excellent: "#1B5E20",
  good: "#4CAF50",
  needs_work: "#F57F17",
  weak: "#EF5350",
};

export interface GradingPanelProps {
  activeReciter: SessionParticipant | null;
  currentAyah: { surah: number; ayah: number } | null;
  highlightRange: { surah: number; ayahStart: number; ayahEnd: number } | null;
  sessionId: string;
  roomId: string;
  riwaya: string;
  locale: string;
  onGradeSubmitted: (studentId: string, grade: string, notes?: string) => void;
  /** Fires after POST /recitations succeeds — use for linking error annotations to a recitation row. */
  onRecitationCreated?: (rec: RecitationPublic) => void;
  /** When set with `gradingMode: "completePlan"`, submit uses POST /recitations/:id/complete. */
  gradingMode?: "create" | "completePlan";
  planToComplete?: RecitationPublic | null;
  /** Graded, in either mode. */
  onPlanCompleted?: (rec: RecitationPublic) => void;
  /** When the title is shown elsewhere (e.g. Dialog header). */
  hideTitle?: boolean;
  /** Floating dock chrome (Prompt 4). */
  variant?: "inline" | "dock";
  /** Open annotations on the current recitation (homework note). */
  openAnnotationsCount?: number;
  onDismiss?: () => void;
  className?: string;
  /**
   * AF-049 (T1): the حلقة's مقرر سورة. It replaces the fallback to سورة 1 (a
   * highlighted range or the current آية still wins) and is pinned first in
   * the سورة lists.
   */
  courseSurah?: number | null;
}

/** AF-049: the second copy of the pinned سورة in «كل السور» (Radix needs distinct values). */
const ALL_GROUP_PREFIX = "all:";

function CourseMark() {
  const { t } = useTranslation();
  return (
    <span className="ms-1.5 rounded-full bg-[var(--color-primary)]/10 px-1.5 py-0.5 text-[10px] font-semibold text-[var(--color-primary)]">
      {t("recitations.courseSurahMark")}
    </span>
  );
}

/**
 * The grading panel's سورة drop-down (plan C4). Without a مقرر سورة it is the
 * same select as before AF-049; with one it starts with the group «سورة المقرر»
 * and then «كل السور» (the pinned سورة stays there too).
 */
function GradingSurahSelect({
  value,
  onChange,
  pinned,
  options,
  dir,
  ariaLabel,
  triggerClassName,
  triggerStyle,
}: {
  value: number;
  onChange: (surah: number) => void;
  pinned: number | null;
  options: { value: string; label: string }[];
  dir: "rtl" | "ltr";
  ariaLabel?: string;
  triggerClassName: string;
  triggerStyle: React.CSSProperties;
}) {
  const { t } = useTranslation();
  if (pinned == null) {
    return (
      <FormSelect
        value={String(value)}
        onValueChange={(v) => onChange(Number(v))}
        dir={dir}
        aria-label={ariaLabel}
        triggerClassName={triggerClassName}
        triggerStyle={triggerStyle}
        contentClassName="max-h-[min(22rem,70vh)]"
        options={options}
      />
    );
  }
  const pinnedValue = String(pinned);
  const pinnedOption = options.find((o) => o.value === pinnedValue);
  const selectedLabel = options.find((o) => o.value === String(value))?.label ?? String(value);
  return (
    <Select
      value={String(value)}
      onValueChange={(v) => onChange(Number(v.startsWith(ALL_GROUP_PREFIX) ? v.slice(ALL_GROUP_PREFIX.length) : v))}
      dir={dir}
    >
      <SelectTrigger aria-label={ariaLabel} className={triggerClassName} style={triggerStyle}>
        <SelectValue>{selectedLabel}</SelectValue>
      </SelectTrigger>
      <SelectContent position="popper" className="max-h-[min(22rem,70vh)]">
        <SelectGroup>
          <SelectLabel>{t("recitations.courseSurah")}</SelectLabel>
          <SelectItem value={pinnedValue} style={triggerStyle}>
            {pinnedOption?.label ?? pinnedValue}
            <CourseMark />
          </SelectItem>
        </SelectGroup>
        <SelectSeparator />
        <SelectGroup>
          <SelectLabel>{t("recitations.allSurahs")}</SelectLabel>
          {options.map((o) => (
            <SelectItem
              key={o.value}
              value={o.value === pinnedValue ? `${ALL_GROUP_PREFIX}${o.value}` : o.value}
              style={triggerStyle}
            >
              {o.label}
              {o.value === pinnedValue ? <CourseMark /> : null}
            </SelectItem>
          ))}
        </SelectGroup>
      </SelectContent>
    </Select>
  );
}

/** AF-049 (T1, T5): another سورة than the مقرر's is allowed; a quiet line says so. */
function OutsideCourseLine({
  surah,
  pinned,
  locale,
  onBack,
}: {
  surah: number;
  pinned: number | null;
  locale: string;
  onBack: () => void;
}) {
  const { t } = useTranslation();
  if (pinned == null || surah === pinned) return null;
  return (
    <div className="mb-3 flex flex-wrap items-baseline gap-x-2 gap-y-0.5 text-xs text-[var(--color-text-muted)]">
      <p className="min-w-0">{t("recitations.outsideCourse", { surah: getSurahName(pinned, locale) })}</p>
      <button
        type="button"
        className="font-semibold text-[var(--color-primary)] underline-offset-2 hover:underline"
        onClick={onBack}
      >
        {t("recitations.backToCourseSurah")}
      </button>
    </div>
  );
}

export function GradingPanel({
  activeReciter,
  currentAyah,
  highlightRange,
  sessionId,
  roomId,
  riwaya,
  locale,
  onGradeSubmitted,
  onRecitationCreated,
  gradingMode = "create",
  planToComplete = null,
  onPlanCompleted,
  hideTitle = false,
  variant = "inline",
  openAnnotationsCount = 0,
  onDismiss,
  className,
  courseSurah,
}: GradingPanelProps) {
  const { t, i18n } = useTranslation();
  const isRtl = i18n.language === "ar";
  const riwayaTyped = riwaya as Riwaya;
  const pinnedSurah = courseSurahOf(courseSurah);
  const [surah, setSurah] = useState(() => {
    if (highlightRange) return highlightRange.surah;
    if (currentAyah) return currentAyah.surah;
    // AF-049 (D11): the مقرر's سورة, else سورة 1 as before.
    return defaultSurahFor(pinnedSurah);
  });
  const [ayahStart, setAyahStart] = useState(() => {
    if (highlightRange) return highlightRange.ayahStart;
    if (currentAyah) return currentAyah.ayah;
    return 1;
  });
  const [ayahEnd, setAyahEnd] = useState(() => {
    if (highlightRange) return highlightRange.ayahEnd;
    if (currentAyah) return currentAyah.ayah;
    return 1;
  });
  const [notes, setNotes] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [okFlash, setOkFlash] = useState(false);
  const [targetOpen, setTargetOpen] = useState(false);
  const [targetSurah, setTargetSurah] = useState(() => defaultSurahFor(pinnedSurah));
  const [targetAyahStart, setTargetAyahStart] = useState(1);
  const [targetAyahEnd, setTargetAyahEnd] = useState(1);
  const [targetOk, setTargetOk] = useState(false);
  const [lastGradedStudentId, setLastGradedStudentId] = useState<string | null>(null);
  /** She changed the سورة or the آيات herself: nothing changes them for her any more. */
  const rangeTouchedRef = useRef(false);

  // AF-049: a مقرر سورة that arrives after mount replaces only the plain fallback.
  useEffect(() => {
    if (rangeTouchedRef.current || highlightRange || currentAyah || gradingMode === "completePlan") return;
    setSurah(defaultSurahFor(pinnedSurah));
  }, [pinnedSurah]);

  useEffect(() => {
    if (rangeTouchedRef.current) return;
    if (gradingMode === "completePlan" && planToComplete) {
      setSurah(planToComplete.surah);
      setAyahStart(planToComplete.ayah_start);
      setAyahEnd(planToComplete.ayah_end);
      return;
    }
    if (highlightRange) {
      setSurah(highlightRange.surah);
      setAyahStart(highlightRange.ayahStart);
      setAyahEnd(highlightRange.ayahEnd);
    } else if (currentAyah) {
      setSurah(currentAyah.surah);
      setAyahStart(currentAyah.ayah);
      setAyahEnd(currentAyah.ayah);
    }
  }, [
    gradingMode,
    planToComplete?.surah,
    planToComplete?.ayah_start,
    planToComplete?.ayah_end,
    highlightRange?.surah,
    highlightRange?.ayahStart,
    highlightRange?.ayahEnd,
    currentAyah?.surah,
    currentAyah?.ayah,
  ]);

  const listQuery = useRecitationsFeed("grading-panel", { sessionId, limit: 50, enabled: true });
  const list = listQuery.data ?? [];
  const loading = listQuery.isPending;

  const loadList = useCallback(async () => {
    await listQuery.refetch();
  }, [listQuery]);
  void loadList;

  const surahSelectOptions = useMemo(
    () =>
      getAllSurahs().map((s) => ({
        value: String(s.number),
        label: `${s.number}. ${getSurahNameWithArabic(s.number, locale)}`,
      })),
    [locale],
  );

  /** Same box model as native inputs so the surah select lines up in the grid. */
  const rangeFieldClass =
    "box-border h-9 w-full min-h-9 rounded-lg border border-input bg-background px-2 text-xs leading-none text-foreground shadow-none outline-none transition-[color,box-shadow] focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50 sm:text-xs sm:leading-none";
  const surahSelectTriggerClass = rangeFieldClass;
  const surahSelectStyle = { fontFamily: "var(--font-ui)", color: "var(--color-text)" } as const;

  const isCompletePlan = gradingMode === "completePlan" && planToComplete != null;
  /**
   * AF-069: opened to record a new recitation. The panel then completes that
   * recitation as soon as it exists (a grade that failed halfway, a word marked
   * meanwhile), and she can still correct its آيات.
   */
  const [openedAsNew] = useState(gradingMode === "create");
  const rangeEditable = !isCompletePlan || openedAsNew;

  const changeSurah = (n: number) => {
    if (n < 1 || n > 114) return;
    setSurah(n);
    const max = getSurahAyahCount(n, riwayaTyped);
    const clamp = (x: number) => Math.max(1, Math.min(x, max));
    setAyahStart((a) => clamp(a));
    setAyahEnd((a) => clamp(a));
  };

  const changeTargetSurah = (n: number) => {
    if (n < 1 || n > 114) return;
    setTargetSurah(n);
    const max = getSurahAyahCount(n, riwayaTyped);
    const clamp = (x: number) => Math.max(1, Math.min(x, max));
    setTargetAyahStart((a) => clamp(a));
    setTargetAyahEnd((a) => clamp(a));
  };

  const completePlanMutation = useCompletePlanRecitation(
    sessionId,
    async (data) => {
      setNotes("");
      setOkFlash(true);
      window.setTimeout(() => setOkFlash(false), 1800);
      onPlanCompleted?.(data);
      const sid = planToComplete?.student_id ?? activeReciter?.userId;
      if (sid) {
        setLastGradedStudentId(sid);
        onGradeSubmitted(sid, data.grade ?? "good", notes.trim() || undefined);
      }
      // Prefill next target after the graded range.
      const nextStart = Math.min(data.ayah_end + 1, getSurahAyahCount(data.surah, riwayaTyped));
      setTargetSurah(data.surah);
      setTargetAyahStart(nextStart);
      setTargetAyahEnd(nextStart);
      setTargetOpen(false);
      setTargetOk(false);
    },
    (message) => setError(message),
  );

  const createAndGradeMutation = useCreateAndGradeRecitation(
    sessionId,
    async (data) => {
      setNotes("");
      setOkFlash(true);
      window.setTimeout(() => setOkFlash(false), 1800);
      onPlanCompleted?.(data);
      if (data.student_id) {
        setLastGradedStudentId(data.student_id);
        onGradeSubmitted(data.student_id, data.grade ?? "good", notes.trim() || undefined);
      }
      const nextStart = Math.min(data.ayah_end + 1, getSurahAyahCount(data.surah, riwayaTyped));
      setTargetSurah(data.surah);
      setTargetAyahStart(nextStart);
      setTargetAyahEnd(nextStart);
      setTargetOpen(false);
      setTargetOk(false);
    },
    (message) => setError(message),
    onRecitationCreated,
  );

  const createTargetMutation = useCreatePlannedTarget(
    sessionId,
    () => {
      setTargetOk(true);
      setTargetOpen(false);
      window.setTimeout(() => setTargetOk(false), 2000);
    },
    (message) => setError(message),
  );

  const submitting = completePlanMutation.isPending || createAndGradeMutation.isPending;

  const submitGrade = (grade: RecitationGrade) => {
    if (isCompletePlan) {
      if (!planToComplete) return;
      setError(null);
      const range = { surah, ayah_start: ayahStart, ayah_end: Math.max(ayahStart, ayahEnd) };
      const corrected =
        rangeEditable &&
        (range.surah !== planToComplete.surah ||
          range.ayah_start !== planToComplete.ayah_start ||
          range.ayah_end !== planToComplete.ayah_end);
      completePlanMutation.mutate({
        planId: planToComplete.id,
        grade,
        notes,
        ...(corrected ? { range } : {}),
      });
      return;
    }

    if (!activeReciter) return;
    setError(null);
    createAndGradeMutation.mutate({
      student_id: activeReciter.userId,
      room_id: roomId,
      session_id: sessionId,
      surah,
      ayah_start: ayahStart,
      ayah_end: Math.max(ayahStart, ayahEnd),
      grade,
      teacher_notes: notes.trim() || undefined,
      riwaya: riwayaTyped,
    });
  };

  const disabled = isCompletePlan ? !planToComplete : !activeReciter;
  const isDock = variant === "dock";

  return (
    <div
      className={cn(
        isDock
          ? "rounded-[18px] border border-[rgba(15,23,42,0.10)] bg-white px-4 py-4 shadow-[0_12px_40px_rgba(0,0,0,0.14)]"
          : "border-t border-gray-100 bg-muted/20 px-4 py-4",
        className,
      )}
      style={{ fontFamily: "var(--font-ui)" }}
    >
      {isDock || !hideTitle ? (
        <div className="mb-3 flex items-start justify-between gap-2">
          <h3 className="text-sm font-semibold text-[var(--color-text)]">
            {t("liveSession.gradeRecitation")}
          </h3>
          {isDock && onDismiss ? (
            <button
              type="button"
              onClick={onDismiss}
              className="grid size-8 shrink-0 place-items-center rounded-lg text-[#6B7280] hover:bg-[#f1f3ee] hover:text-[#1A1A1A]"
              aria-label={t("common.close")}
            >
              <X className="size-4" strokeWidth={2} aria-hidden />
            </button>
          ) : null}
        </div>
      ) : null}

      {disabled ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("liveSession.setReciterFirst")}</p>
      ) : (
        <>
          <p className="mb-2 text-sm text-[var(--color-text)]">
            <span className="text-[var(--color-text-muted)]">{t("liveSession.reciter")}:</span>{" "}
            {activeReciter?.name ?? planToComplete?.student_name ?? "—"}
          </p>
          <p className="mb-2 text-xs text-[var(--color-text-muted)]" style={{ fontFamily: "var(--font-quran)" }}>
            {getSurahNameWithArabic(surah, locale)} · {t("liveSession.ayahRange")}: {ayahStart}–{ayahEnd}
          </p>
          {openAnnotationsCount > 0 ? (
            <p className="mb-3 rounded-lg bg-[rgba(205,147,3,0.12)] px-2.5 py-1.5 text-xs font-medium text-[#8A6200]">
              {t("liveSession.grading.openAnnotationsNote", { count: openAnnotationsCount })}
            </p>
          ) : null}
          {rangeEditable ? (
            <div className="mb-3 grid grid-cols-3 gap-2 text-xs items-end">
              <label className="col-span-1 flex min-w-0 flex-col gap-1.5">
                <span className="leading-tight text-[var(--color-text-muted)]">{t("recitations.surah")}</span>
                <GradingSurahSelect
                  value={surah}
                  onChange={(n) => {
                    rangeTouchedRef.current = true;
                    changeSurah(n);
                  }}
                  pinned={pinnedSurah}
                  dir={isRtl ? "rtl" : "ltr"}
                  ariaLabel={t("recitations.selectSurah")}
                  triggerClassName={surahSelectTriggerClass}
                  triggerStyle={surahSelectStyle}
                  options={surahSelectOptions}
                />
              </label>
              <label className="flex min-w-0 flex-col gap-1.5">
                <span className="leading-tight text-[var(--color-text-muted)]">{t("recitations.ayahStart")}</span>
                <input
                  type="number"
                  min={1}
                  className={cn(rangeFieldClass, "tabular-nums")}
                  value={ayahStart}
                  onChange={(e) => {
                    rangeTouchedRef.current = true;
                    setAyahStart(Number(e.target.value));
                  }}
                />
              </label>
              <label className="flex min-w-0 flex-col gap-1.5">
                <span className="leading-tight text-[var(--color-text-muted)]">{t("recitations.ayahEnd")}</span>
                <input
                  type="number"
                  min={1}
                  className={cn(rangeFieldClass, "tabular-nums")}
                  value={ayahEnd}
                  onChange={(e) => {
                    rangeTouchedRef.current = true;
                    setAyahEnd(Number(e.target.value));
                  }}
                />
              </label>
            </div>
          ) : null}
          {rangeEditable ? (
            <OutsideCourseLine
              surah={surah}
              pinned={pinnedSurah}
              locale={locale}
              onBack={() => {
                rangeTouchedRef.current = true;
                if (pinnedSurah != null) changeSurah(pinnedSurah);
              }}
            />
          ) : null}

          <div className="mb-3 flex flex-wrap gap-2">
            {GRADE_ORDER.map((g) => {
              const color = GRADE_COLORS[g];
              return (
                <button
                  key={g}
                  type="button"
                  disabled={submitting}
                  onClick={() => void submitGrade(g)}
                  className="rounded-lg border-2 bg-[rgba(255,255,255,0.9)] px-3 py-2 text-xs font-semibold shadow-sm disabled:opacity-50"
                  style={{
                    borderColor: color,
                    color,
                    backgroundColor: `${color}18`,
                  }}
                >
                  {t(`recitations.${g === "needs_work" ? "needsWork" : g}`)}
                </button>
              );
            })}
          </div>

          {okFlash ? (
            <p className="mb-2 flex items-center gap-1 text-sm text-[#1B5E20]">
              <Check className="size-4" aria-hidden />
              {t("liveSession.gradeSubmitted")}
            </p>
          ) : null}
          {error ? <p className="mb-2 text-sm text-red-600">{error}</p> : null}

          {(okFlash || lastGradedStudentId) && (activeReciter || planToComplete) ? (
            <div className="mb-3 rounded-lg border border-dashed border-[rgba(205,147,3,0.45)] bg-[rgba(205,147,3,0.06)] px-2.5 py-2">
              {!targetOpen ? (
                <button
                  type="button"
                  className="text-xs font-semibold text-[#8A6200] hover:underline"
                  onClick={() => setTargetOpen(true)}
                >
                  {t("memory.setTarget")}
                </button>
              ) : (
                <div className="space-y-2">
                  <p className="text-xs font-medium text-[#8A6200]">{t("memory.setTarget")}</p>
                  <div className="grid grid-cols-3 gap-2 text-xs items-end">
                    <label className="col-span-1 flex min-w-0 flex-col gap-1">
                      <span className="text-[var(--color-text-muted)]">{t("recitations.surah")}</span>
                      <GradingSurahSelect
                        value={targetSurah}
                        onChange={changeTargetSurah}
                        pinned={pinnedSurah}
                        dir={isRtl ? "rtl" : "ltr"}
                        triggerClassName={surahSelectTriggerClass}
                        triggerStyle={surahSelectStyle}
                        options={surahSelectOptions}
                      />
                    </label>
                    <label className="flex min-w-0 flex-col gap-1">
                      <span className="text-[var(--color-text-muted)]">{t("recitations.ayahStart")}</span>
                      <input
                        type="number"
                        min={1}
                        className={cn(rangeFieldClass, "tabular-nums")}
                        value={targetAyahStart}
                        onChange={(e) => setTargetAyahStart(Number(e.target.value))}
                      />
                    </label>
                    <label className="flex min-w-0 flex-col gap-1">
                      <span className="text-[var(--color-text-muted)]">{t("recitations.ayahEnd")}</span>
                      <input
                        type="number"
                        min={1}
                        className={cn(rangeFieldClass, "tabular-nums")}
                        value={targetAyahEnd}
                        onChange={(e) => setTargetAyahEnd(Number(e.target.value))}
                      />
                    </label>
                  </div>
                  <OutsideCourseLine
                    surah={targetSurah}
                    pinned={pinnedSurah}
                    locale={locale}
                    onBack={() => {
                      if (pinnedSurah != null) changeTargetSurah(pinnedSurah);
                    }}
                  />
                  <div className="flex flex-wrap gap-2">
                    <button
                      type="button"
                      disabled={createTargetMutation.isPending}
                      className="rounded-lg bg-[#CD9303] px-3 py-1.5 text-xs font-semibold text-[#3a2c00] disabled:opacity-50"
                      onClick={() => {
                        const sid =
                          lastGradedStudentId ??
                          activeReciter?.userId ??
                          planToComplete?.student_id ??
                          null;
                        if (!sid) return;
                        createTargetMutation.mutate({
                          student_id: sid,
                          room_id: roomId,
                          session_id: sessionId,
                          surah: targetSurah,
                          ayah_start: targetAyahStart,
                          ayah_end: Math.max(targetAyahStart, targetAyahEnd),
                          riwaya: riwayaTyped,
                        });
                      }}
                    >
                      {t("common.save")}
                    </button>
                    <button
                      type="button"
                      className="text-xs text-[var(--color-text-muted)] hover:underline"
                      onClick={() => setTargetOpen(false)}
                    >
                      {t("common.cancel")}
                    </button>
                  </div>
                </div>
              )}
              {targetOk ? (
                <p className="mt-1 text-xs text-[#1B5E20]">{t("liveSession.gradeSubmitted")}</p>
              ) : null}
            </div>
          ) : null}

          <label className="mb-4 block">
            <span className="sr-only">{t("liveSession.gradeNotes")}</span>
            <textarea
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder={t("liveSession.gradeNotes")}
              rows={2}
              className="w-full rounded-lg border border-gray-200 px-3 py-2 text-sm"
            />
          </label>
        </>
      )}

      {!isDock ? (
        <>
          <p className="mb-2 text-xs font-medium text-[var(--color-text-muted)]">{t("liveSession.sessionRecitations")}</p>
          {loading ? (
            <p className="text-xs text-[var(--color-text-muted)]">{t("common.loading")}</p>
          ) : list.length === 0 ? (
            <p className="text-xs text-[var(--color-text-muted)]">—</p>
          ) : (
            <ul className="max-h-40 space-y-2 overflow-y-auto text-xs">
              {list.map((r) => (
                <li key={r.id} className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-gray-100 bg-[var(--color-surface)] px-2 py-1.5">
                  <span className="min-w-0 truncate" style={{ fontFamily: "var(--font-quran)" }}>
                    {r.student_name ?? "—"} — {getSurahNameWithArabic(r.surah, locale)} {r.ayah_start}:{r.ayah_end}
                  </span>
                  <GradeBadge grade={r.grade} />
                </li>
              ))}
            </ul>
          )}
        </>
      ) : null}
    </div>
  );
}
