// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * AF-018: dates on certificates (plan section 6). The Hijri date is computed in
 * the browser with the `islamic-umalqura` calendar of `Intl` and shown as three
 * editable fields, because Oman's announced month start can differ from the
 * computed calendar by a day. Month names come from fixed Arabic tables (the
 * Gregorian ones as used in Oman: ديسمبر, not كانون الأول).
 */

import type { HijriParts } from "./certificates";

export const HIJRI_MONTHS_AR = [
  "محرم",
  "صفر",
  "ربيع الأول",
  "ربيع الآخر",
  "جمادى الأولى",
  "جمادى الآخرة",
  "رجب",
  "شعبان",
  "رمضان",
  "شوال",
  "ذو القعدة",
  "ذو الحجة",
] as const;

export const GREGORIAN_MONTHS_AR = [
  "يناير",
  "فبراير",
  "مارس",
  "أبريل",
  "مايو",
  "يونيو",
  "يوليو",
  "أغسطس",
  "سبتمبر",
  "أكتوبر",
  "نوفمبر",
  "ديسمبر",
] as const;

/** Ranges the server accepts (plan section 6). */
export const HIJRI_YEAR_MIN = 1400;
export const HIJRI_YEAR_MAX = 1600;

/** The time zone of "today" for issue dates. */
export const ISSUE_TIME_ZONE = "Asia/Muscat";

const ISO_DATE = /^(\d{4})-(\d{2})-(\d{2})$/;

function parseIso(iso: string): { y: number; m: number; d: number } | null {
  const m = ISO_DATE.exec(iso);
  if (!m) return null;
  return { y: Number(m[1]), m: Number(m[2]), d: Number(m[3]) };
}

function utcNoon(iso: string): Date | null {
  const p = parseIso(iso);
  if (!p) return null;
  const date = new Date(Date.UTC(p.y, p.m - 1, p.d, 12));
  return Number.isNaN(date.getTime()) ? null : date;
}

/**
 * Tabular (arithmetic) Hijri date: the fallback when the browser has no
 * `islamic-umalqura` calendar. It can differ from Umm al-Qura by a day or two.
 */
export function hijriArithmetic(iso: string): HijriParts | null {
  const date = utcNoon(iso);
  if (!date) return null;
  // Julian day number at noon.
  const jd = Math.floor(date.getTime() / 86400000) + 2440588;
  const l0 = jd - 1948440 + 10632;
  const n = Math.floor((l0 - 1) / 10631);
  const l1 = l0 - 10631 * n + 354;
  const j =
    Math.floor((10985 - l1) / 5316) * Math.floor((50 * l1) / 17719) +
    Math.floor(l1 / 5670) * Math.floor((43 * l1) / 15238);
  const l2 =
    l1 -
    Math.floor((30 - j) / 15) * Math.floor((17719 * j) / 50) -
    Math.floor(j / 16) * Math.floor((15238 * j) / 43) +
    29;
  const m = Math.floor((24 * l2) / 709);
  const d = l2 - Math.floor((709 * m) / 24);
  const y = 30 * n + j - 30;
  return { y, m, d };
}

let umalquraFormatter: Intl.DateTimeFormat | null | undefined;

function getUmalqura(): Intl.DateTimeFormat | null {
  if (umalquraFormatter !== undefined) return umalquraFormatter;
  try {
    const f = new Intl.DateTimeFormat("en-u-ca-islamic-umalqura-nu-latn", {
      year: "numeric",
      month: "numeric",
      day: "numeric",
      timeZone: "UTC",
    });
    umalquraFormatter = f.resolvedOptions().calendar === "islamic-umalqura" ? f : null;
  } catch {
    umalquraFormatter = null;
  }
  return umalquraFormatter;
}

/** The Hijri (Umm al-Qura) date of a Gregorian `YYYY-MM-DD`. */
export function toHijri(iso: string): HijriParts | null {
  const date = utcNoon(iso);
  if (!date) return null;
  const f = getUmalqura();
  if (f) {
    const parts = f.formatToParts(date);
    const pick = (type: string) => Number(parts.find((p) => p.type === type)?.value);
    const out = { y: pick("year"), m: pick("month"), d: pick("day") };
    if (Number.isFinite(out.y) && Number.isFinite(out.m) && Number.isFinite(out.d)) return out;
  }
  return hijriArithmetic(iso);
}

const ARABIC_INDIC = ["٠", "١", "٢", "٣", "٤", "٥", "٦", "٧", "٨", "٩"];

/** Replaces Latin digits with Arabic-Indic digits (٠١٢…). */
export function toArabicIndicDigits(value: string | number): string {
  return String(value).replace(/[0-9]/g, (c) => ARABIC_INDIC[Number(c)]!);
}

function digitsOf(value: string | number, digits: "arabic_indic" | "latin"): string {
  return digits === "arabic_indic" ? toArabicIndicDigits(value) : String(value);
}

/** «٣ رجب ١٤٤٨ هـ» */
export function formatHijri(h: HijriParts, digits: "arabic_indic" | "latin" = "arabic_indic"): string {
  const month = HIJRI_MONTHS_AR[h.m - 1] ?? "";
  return `${digitsOf(h.d, digits)} ${month} ${digitsOf(h.y, digits)} هـ`;
}

/** «١٢ ديسمبر ٢٠٢٦ م» */
export function formatGregorian(iso: string, digits: "arabic_indic" | "latin" = "arabic_indic"): string {
  const p = parseIso(iso);
  if (!p) return iso;
  const month = GREGORIAN_MONTHS_AR[p.m - 1] ?? "";
  return `${digitsOf(p.d, digits)} ${month} ${digitsOf(p.y, digits)} م`;
}

/** Today's date (`YYYY-MM-DD`) in a time zone, Asia/Muscat by default. */
export function todayIn(timeZone: string = ISSUE_TIME_ZONE, now: Date = new Date()): string {
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).formatToParts(now);
  const pick = (type: string) => parts.find((p) => p.type === type)?.value ?? "";
  return `${pick("year")}-${pick("month")}-${pick("day")}`;
}

/** The same calendar day `years` years earlier (29 February becomes 28 February). */
export function yearsBefore(iso: string, years: number): string {
  const p = parseIso(iso);
  if (!p) return iso;
  const y = p.y - years;
  const lastDay = new Date(Date.UTC(y, p.m, 0)).getUTCDate();
  const d = Math.min(p.d, lastDay);
  return `${String(y).padStart(4, "0")}-${String(p.m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
}

/** Issue dates allowed (plan section 6): not in the future, at most two years back. */
export function issueDateRange(today: string): { min: string; max: string } {
  return { min: yearsBefore(today, 2), max: today };
}

export function isIssueDateAllowed(iso: string, today: string): boolean {
  if (!parseIso(iso) || !utcNoon(iso)) return false;
  const { min, max } = issueDateRange(today);
  return iso >= min && iso <= max;
}

/** The ranges the server checks: year 1400–1600, month 1–12, day 1–30. */
export function isHijriInRange(h: HijriParts): boolean {
  return (
    Number.isInteger(h.y) &&
    Number.isInteger(h.m) &&
    Number.isInteger(h.d) &&
    h.y >= HIJRI_YEAR_MIN &&
    h.y <= HIJRI_YEAR_MAX &&
    h.m >= 1 &&
    h.m <= 12 &&
    h.d >= 1 &&
    h.d <= 30
  );
}
