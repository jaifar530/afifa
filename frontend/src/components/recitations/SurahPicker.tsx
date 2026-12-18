// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown } from "lucide-react";
import {
  getSurah,
  getSurahAyahCount,
  getSurahName,
  getSurahNameWithArabic,
  searchSurahs,
} from "../../lib/quranService";
import type { SurahInfo } from "../../lib/quranService";
import type { QuranRiwaya } from "../../types";
import { cn } from "@/lib/utils";
import { courseSurahOf } from "../../lib/courseSurah";

export interface SurahPickerProps {
  /** Selected surah number, or `null` when `allowClear` and “all surahs” is chosen */
  value: number | null;
  onChange: (surah: number | null) => void;
  riwaya: QuranRiwaya;
  /** Show an “all surahs” row; `null` means all */
  allowClear?: boolean;
  disabled?: boolean;
  /** Merged onto the trigger button (e.g. align height with adjacent selects). */
  className?: string;
  /**
   * AF-049 (T1): the مقرر's سورة. The open list then starts with a group
   * «سورة المقرر» holding it (marked «المقرر»), then «كل السور» with all 114
   * (it stays there too). When another سورة is chosen, a quiet line under the
   * picker says so and offers «العودة إلى سورة المقرر». Absent or null: the
   * picker is exactly as before AF-049.
   */
  pinned?: number | null;
  /**
   * AF-049 (fix 1, F2): shown quietly in the trigger while nothing is chosen
   * (and there is no “all surahs” row), e.g. «اختاري السورة». Absent: the
   * trigger is empty as before.
   */
  placeholder?: string;
}

function surahRowLabel(s: SurahInfo, loc: string, riwaya: QuranRiwaya, ayahCount: (n: number) => string): string {
  return `${s.number}. ${getSurahNameWithArabic(s.number, loc)} · ${ayahCount(getSurahAyahCount(s.number, riwaya))}`;
}

export function SurahPicker({
  value,
  onChange,
  riwaya,
  allowClear = false,
  disabled = false,
  className,
  pinned,
  placeholder,
}: SurahPickerProps) {
  const { t, i18n } = useTranslation();
  const loc = i18n.language === "ar" ? "ar" : i18n.language === "fr" ? "fr" : "en";
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const rootRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const inputId = useId();
  const listboxId = useId();
  // AF-049: derived from the list's id (no new useId), so the ids of a picker
  // without `pinned` stay exactly as before.
  const pinnedGroupId = `${listboxId}-pinned`;
  const allGroupId = `${listboxId}-all`;
  const pinnedSurah = courseSurahOf(pinned);

  // AF-052 (fix 4): the count agrees with its number («30 آية», «10 آيات»).
  const ayahCount = (count: number) => t("mushaf.ayahCount", { count });

  const options = useMemo(() => {
    const list = searchSurahs(query, loc);
    if (value != null && !list.some((s) => s.number === value)) {
      const s = getSurah(value);
      return s ? [s, ...list] : list;
    }
    return list;
  }, [query, loc, value]);

  useEffect(() => {
    if (!open) return;
    function handleDoc(e: MouseEvent) {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    }
    document.addEventListener("mousedown", handleDoc);
    return () => document.removeEventListener("mousedown", handleDoc);
  }, [open]);

  useEffect(() => {
    if (open) setQuery("");
  }, [open]);

  // AF-049 (fix 1, F2): the search box takes the focus when the list opens,
  // so she can type at once (keyboard, and the phone's keyboard comes up).
  useEffect(() => {
    if (open) searchRef.current?.focus();
  }, [open]);

  const triggerLabel =
    value != null
      ? (() => {
          const s = getSurah(value);
          return s ? surahRowLabel(s, loc, riwaya, ayahCount) : String(value);
        })()
      : allowClear
        ? t("recitations.allSurahs")
        : (placeholder ?? "");
  const showsPlaceholder = value == null && !allowClear && Boolean(placeholder);

  // AF-049: the two groups show on the unfiltered list; a search shows the
  // matches as one list, as before, with the pinned سورة still marked.
  const pinnedInfo = pinnedSurah != null ? getSurah(pinnedSurah) : undefined;
  const grouped = pinnedInfo != null && query.trim() === "";
  const outsideCourse = pinnedSurah != null && value != null && value !== pinnedSurah;

  function renderRow(s: SurahInfo, key: string | number) {
    const selected = value === s.number;
    const label = surahRowLabel(s, loc, riwaya, ayahCount);
    return (
      <button
        key={key}
        type="button"
        role="option"
        aria-selected={selected}
        className={`flex w-full items-center gap-2 px-3 py-2 text-start text-sm transition hover:bg-gray-50 ${
          selected ? "bg-[var(--color-primary)]/10" : ""
        }`}
        style={{ fontFamily: "var(--font-quran)" }}
        onClick={() => {
          onChange(s.number);
          setOpen(false);
        }}
      >
        {selected ? <Check className="h-4 w-4 shrink-0" aria-hidden /> : <span className="w-4" />}
        <span className="min-w-0 flex-1">{label}</span>
        {pinnedSurah === s.number ? <CourseMark label={t("recitations.courseSurahMark")} /> : null}
      </button>
    );
  }

  return (
    <div ref={rootRef} className="relative w-full">
      <button
        type="button"
        disabled={disabled}
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-controls={listboxId}
        onClick={() => !disabled && setOpen((o) => !o)}
        className={cn(
          "flex h-11 w-full box-border items-center justify-between gap-2 rounded-xl border border-gray-200 bg-white px-3 text-start text-sm text-[var(--color-text)] shadow-sm transition hover:bg-gray-50 disabled:cursor-not-allowed disabled:opacity-60",
          className,
        )}
        style={{ fontFamily: "var(--font-quran)" }}
      >
        {showsPlaceholder ? (
          <span
            className="min-w-0 flex-1 truncate text-[var(--color-text-muted)]"
            style={{ fontFamily: "var(--font-ui)" }}
            data-testid="surah-picker-placeholder"
          >
            {triggerLabel}
          </span>
        ) : (
          <span className="min-w-0 flex-1 truncate">{triggerLabel}</span>
        )}
        {pinnedSurah != null && value === pinnedSurah ? <CourseMark label={t("recitations.courseSurahMark")} /> : null}
        <ChevronDown className={`h-4 w-4 shrink-0 opacity-60 transition ${open ? "rotate-180" : ""}`} aria-hidden />
      </button>

      {open ? (
        <div
          id={listboxId}
          role="listbox"
          className="absolute left-0 right-0 z-50 mt-1 max-h-[min(22rem,70vh)] overflow-hidden rounded-xl border border-gray-200 bg-[var(--color-surface)] shadow-lg"
        >
          <div className="border-b border-gray-100 p-2">
            <label htmlFor={inputId} className="sr-only">
              {t("recitations.surahSearch")}
            </label>
            <input
              ref={searchRef}
              id={inputId}
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t("recitations.surahSearch")}
              autoComplete="off"
              className="w-full rounded-lg border border-gray-200 bg-white px-3 py-2 text-sm text-[var(--color-text)] focus:outline-none focus:ring-2 focus:ring-[var(--color-primary)]"
              style={{ fontFamily: "var(--font-ui)" }}
              onKeyDown={(e) => {
                if (e.key === "Escape") setOpen(false);
              }}
            />
          </div>
          <div ref={listRef} className="max-h-60 overflow-y-auto py-1">
            {allowClear ? (
              <button
                type="button"
                role="option"
                aria-selected={value === null}
                className={`flex w-full items-center gap-2 px-3 py-2 text-start text-sm transition hover:bg-gray-50 ${
                  value === null ? "bg-[var(--color-primary)]/10" : ""
                }`}
                style={{ fontFamily: "var(--font-ui)" }}
                onClick={() => {
                  onChange(null);
                  setOpen(false);
                }}
              >
                {value === null ? <Check className="h-4 w-4 shrink-0" aria-hidden /> : <span className="w-4" />}
                {t("recitations.allSurahs")}
              </button>
            ) : null}
            {grouped && pinnedInfo ? (
              <>
                <div role="group" aria-labelledby={pinnedGroupId}>
                  <div
                    id={pinnedGroupId}
                    className="px-3 pb-1 pt-2 text-xs font-semibold text-[var(--color-text-muted)]"
                    style={{ fontFamily: "var(--font-ui)" }}
                  >
                    {t("recitations.courseSurah")}
                  </div>
                  {renderRow(pinnedInfo, `pinned-${pinnedInfo.number}`)}
                </div>
                <div className="my-1 border-t border-gray-100" aria-hidden />
                <div role="group" aria-labelledby={allGroupId}>
                  <div
                    id={allGroupId}
                    className="px-3 pb-1 pt-2 text-xs font-semibold text-[var(--color-text-muted)]"
                    style={{ fontFamily: "var(--font-ui)" }}
                  >
                    {t("recitations.allSurahs")}
                  </div>
                  {options.map((s) => renderRow(s, s.number))}
                </div>
              </>
            ) : (
              options.map((s) => renderRow(s, s.number))
            )}
          </div>
        </div>
      ) : null}

      {outsideCourse && pinnedSurah != null ? (
        <div className="mt-1.5 flex flex-wrap items-baseline gap-x-2 gap-y-0.5 text-xs text-[var(--color-text-muted)]" style={{ fontFamily: "var(--font-ui)" }}>
          <p className="min-w-0">{t("recitations.outsideCourse", { surah: getSurahName(pinnedSurah, loc) })}</p>
          <button
            type="button"
            className="font-semibold text-[var(--color-primary)] underline-offset-2 hover:underline disabled:opacity-60"
            disabled={disabled}
            onClick={() => onChange(pinnedSurah)}
          >
            {t("recitations.backToCourseSurah")}
          </button>
        </div>
      ) : null}
    </div>
  );
}

/** AF-049: the small «المقرر» mark on the pinned سورة (row and trigger). */
function CourseMark({ label }: { label: string }) {
  return (
    <span
      className="shrink-0 rounded-full bg-[var(--color-primary)]/10 px-2 py-0.5 text-[11px] font-semibold leading-4 text-[var(--color-primary)]"
      style={{ fontFamily: "var(--font-ui)" }}
    >
      {label}
    </span>
  );
}
