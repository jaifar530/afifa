// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: dates, times and ages on the attendance screens, in the
// course's zone, with Western digits in Arabic (as elsewhere).

import { intlLocaleForAppLanguage } from "../../lib/intlLocale";

function zone(tz: string | null | undefined): string | undefined {
  return tz || undefined;
}

/** «الأحد 14 ديسمبر، 5:30 م» in the given zone. */
export function formatDayTime(iso: string, tz: string | null | undefined, language: string): string {
  try {
    return new Intl.DateTimeFormat(intlLocaleForAppLanguage(language), {
      weekday: "short",
      day: "numeric",
      month: "short",
      hour: "numeric",
      minute: "2-digit",
      timeZone: zone(tz),
    }).format(new Date(iso));
  } catch {
    return iso;
  }
}

/** «5:30 م» in the given zone. */
export function formatTime(iso: string, tz: string | null | undefined, language: string): string {
  try {
    return new Intl.DateTimeFormat(intlLocaleForAppLanguage(language), {
      hour: "numeric",
      minute: "2-digit",
      timeZone: zone(tz),
    }).format(new Date(iso));
  } catch {
    return iso;
  }
}

/** «منذ 3 ساعات» from a number of minutes. */
export function formatAgeMinutes(minutes: number, language: string): string {
  const rtf = new Intl.RelativeTimeFormat(intlLocaleForAppLanguage(language), { numeric: "auto" });
  const m = Math.max(0, Math.round(minutes));
  if (m < 60) return rtf.format(-m, "minute");
  if (m < 48 * 60) return rtf.format(-Math.floor(m / 60), "hour");
  return rtf.format(-Math.floor(m / (24 * 60)), "day");
}

/** The age of an instant, relative to `now`. */
export function formatAgeSince(iso: string, language: string, now: Date = new Date()): string {
  return formatAgeMinutes((now.getTime() - new Date(iso).getTime()) / 60_000, language);
}
