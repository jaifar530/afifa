// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-007: lengths and sizes of recordings, for display.

import { intlLocaleForAppLanguage } from "./intlLocale";

/** `m:ss`, or `h:mm:ss` from one hour (Western digits, like the session timer). */
export function formatDuration(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = String(s).padStart(2, "0");
  if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${ss}`;
  return `${m}:${ss}`;
}

/** `45 MB`, `1.2 GB`, localized (binary units, as the server counts them). */
export function formatBytes(bytes: number, language: string): string {
  const units = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;
  let value = Math.max(0, bytes);
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i += 1;
  }
  const locale = intlLocaleForAppLanguage(language);
  try {
    return new Intl.NumberFormat(locale, {
      style: "unit",
      unit: units[i],
      unitDisplay: "short",
      maximumFractionDigits: i >= 3 ? 1 : 0,
    }).format(value);
  } catch {
    return `${value.toFixed(i >= 3 ? 1 : 0)} ${["B", "KB", "MB", "GB", "TB"][i]}`;
  }
}

/** Elapsed time since an ISO timestamp, as `formatDuration`. */
export function elapsedSince(startedAtIso: string, now: number = Date.now()): string {
  const start = Date.parse(startedAtIso);
  if (Number.isNaN(start)) return formatDuration(0);
  return formatDuration(now - start);
}

/** Translation key for the record control's label; while a request runs it says what is happening. */
export function recordLabelKey(recording: boolean, busy: boolean): string {
  if (busy) return recording ? "recording.stopping" : "recording.starting";
  return recording ? "recording.stop" : "recording.start";
}
