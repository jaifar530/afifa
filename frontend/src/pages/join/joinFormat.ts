// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030: dates and countdowns of the join link page, in the room's time zone.

import { intlLocaleForAppLanguage } from "../../lib/intlLocale";

/** «الأربعاء 16 ديسمبر، 4:00 م GMT+4» in the room's zone (the browser's zone if the name is unknown). */
export function formatJoinWhen(iso: string, timeZone: string | null | undefined, language: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const locale = intlLocaleForAppLanguage(language);
  const opts: Intl.DateTimeFormatOptions = {
    weekday: "long",
    day: "numeric",
    month: "long",
    hour: "numeric",
    minute: "2-digit",
    timeZoneName: "short",
  };
  try {
    return new Intl.DateTimeFormat(locale, { ...opts, timeZone: timeZone || undefined }).format(date);
  } catch {
    return new Intl.DateTimeFormat(locale, opts).format(date);
  }
}

/**
 * Time left until `targetMs`: `mm:ss` under an hour, else days / hours and
 * minutes in words. Null when the moment has passed.
 */
export function formatRemaining(targetMs: number, nowMs: number, language: string): string | null {
  const ms = targetMs - nowMs;
  if (!Number.isFinite(ms) || ms <= 0) return null;
  const totalSec = Math.ceil(ms / 1000);
  if (totalSec < 3600) {
    const m = Math.floor(totalSec / 60);
    const s = totalSec % 60;
    return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }
  const locale = intlLocaleForAppLanguage(language);
  const unit = (u: "day" | "hour" | "minute", n: number) =>
    new Intl.NumberFormat(locale, { style: "unit", unit: u, unitDisplay: "long" }).format(n);
  const totalMin = Math.floor(totalSec / 60);
  const days = Math.floor(totalMin / (24 * 60));
  if (days >= 1) return unit("day", days);
  const hours = Math.floor(totalMin / 60);
  const minutes = totalMin % 60;
  return minutes > 0 ? `${unit("hour", hours)} ${unit("minute", minutes)}` : unit("hour", hours);
}
