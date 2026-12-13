// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase C: the weekly time of a series in words (D22): the clock in the
// series' zone with that zone's city, and her own weekday and time when her
// zone differs (from the next حلقة's instant, so a slot near midnight lands on
// the right day for her).

import { resolveUserTimezone, tzCityLabel } from "./sessionTime";

function tag(locale: string): string {
  if (locale.startsWith("ar")) return "ar";
  if (locale.startsWith("fr")) return "fr";
  return "en";
}

export interface SlotInput {
  start_minute: number;
  timezone: string;
  next_session_at: string | null;
  first_session_at: string | null;
}

export interface SlotText {
  /** The clock in the series' zone, e.g. «٨:٠٠ م». */
  time: string;
  /** That zone's city, e.g. «مسقط». */
  city: string;
  /** Her weekday and clock when her zone differs, else null. */
  yours: string | null;
}

export function seriesSlotText(row: SlotInput, userTz: string | null | undefined, locale: string): SlotText {
  const loc = tag(locale);
  const clock: Intl.DateTimeFormatOptions = { hour: "numeric", minute: "2-digit", hour12: true };
  // The clock from the minute of the day (no zone involved).
  const h = Math.floor(row.start_minute / 60);
  const m = row.start_minute % 60;
  const time = new Intl.DateTimeFormat(loc, { ...clock, timeZone: "UTC" }).format(new Date(Date.UTC(2000, 0, 2, h, m)));
  const user = resolveUserTimezone(userTz);
  const at = row.next_session_at ?? row.first_session_at;
  const yours =
    at && user !== row.timezone
      ? new Intl.DateTimeFormat(loc, { weekday: "long", ...clock, timeZone: user }).format(new Date(at))
      : null;
  return { time, city: tzCityLabel(row.timezone, locale), yours };
}
