// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { describe, expect, it } from "vitest";
import { formatSessionTime, zonedWallTimeToUtc } from "./sessionTime";

describe("formatSessionTime", () => {
  it("returns secondary time when room and user timezones differ", () => {
    // 2026-08-30 20:00 Africa/Algiers = 19:00 UTC (Algiers is UTC+1 in summer? actually Algeria is UTC+1 year-round)
    const utc = zonedWallTimeToUtc(2026, 8, 30, 20, 0, "Africa/Algiers").toISOString();
    const f = formatSessionTime(utc, "Africa/Algiers", "Europe/Paris", "ar");
    expect(f.sameZone).toBe(false);
    expect(f.city).toBe("الجزائر");
    expect(f.secondaryTime).toBeTruthy();
    expect(f.primary).toBeTruthy();
  });

  it("omits secondary when timezones match", () => {
    const utc = zonedWallTimeToUtc(2026, 8, 30, 20, 0, "Europe/Paris").toISOString();
    const f = formatSessionTime(utc, "Europe/Paris", "Europe/Paris", "en");
    expect(f.sameZone).toBe(true);
    expect(f.secondaryTime).toBeNull();
  });
});

// AF-024 (study 5, gaps 1-3).
import {
  DEFAULT_TIMEZONE,
  PINNED_TIMEZONES,
  localDateEndToUtc,
  localInputToUtc,
  localInputWeekday,
  tzCityLabel,
  utcToLocalInput,
} from "./sessionTime";

describe("AF-024 time zones", () => {
  it("defaults to Muscat and labels it مسقط", () => {
    expect(DEFAULT_TIMEZONE).toBe("Asia/Muscat");
    expect(PINNED_TIMEZONES[0]).toBe("Asia/Muscat");
    expect(tzCityLabel("Asia/Muscat", "ar")).toBe("مسقط");
    expect(tzCityLabel("Asia/Muscat", "en")).toBe("Muscat");
    expect(tzCityLabel("Asia/Muscat", "fr")).toBe("Mascate");
    // An empty room zone falls back to Muscat (not Riyadh).
    const f = formatSessionTime("2027-01-10T16:00:00Z", "", "Asia/Muscat", "ar");
    expect(f.roomTz).toBe("Asia/Muscat");
    expect(f.sameZone).toBe(true);
  });

  it("reads the typed date and time in the room's zone, whatever the browser's", () => {
    // Two room zones that cannot both be the test machine's zone: the result
    // must still be exact for each.
    expect(localInputToUtc("2027-01-10T20:00", "Asia/Muscat")?.toISOString()).toBe("2027-01-10T16:00:00.000Z");
    expect(localInputToUtc("2027-01-10T20:00", "Asia/Riyadh")?.toISOString()).toBe("2027-01-10T17:00:00.000Z");
    expect(localInputToUtc("2027-01-10T20:00", "America/New_York")?.toISOString()).toBe("2027-01-11T01:00:00.000Z");
    // The old reading (`new Date(local)`, the browser's zone) cannot be right
    // for all three; ours is.
    const browser = new Date("2027-01-10T20:00").toISOString();
    const right = ["2027-01-10T16:00:00.000Z", "2027-01-10T17:00:00.000Z", "2027-01-11T01:00:00.000Z"];
    expect(right.filter((r) => r === browser).length).toBeLessThanOrEqual(1);
    expect(localInputToUtc("not a date", "Asia/Muscat")).toBeNull();
  });

  it("shows an instant in the room's zone and round-trips", () => {
    expect(utcToLocalInput("2027-01-10T16:00:00Z", "Asia/Muscat")).toBe("2027-01-10T20:00");
    expect(utcToLocalInput("2027-01-10T16:00:00Z", "Asia/Riyadh")).toBe("2027-01-10T19:00");
    expect(utcToLocalInput("2027-01-10T20:15:00Z", "Asia/Muscat")).toBe("2027-01-11T00:15");
    for (const tz of ["Asia/Muscat", "Asia/Riyadh", "Europe/Paris", "America/New_York"]) {
      const v = "2027-03-20T23:30";
      expect(utcToLocalInput(localInputToUtc(v, tz)!, tz)).toBe(v);
    }
  });

  it("weekday of the typed date (0 = Monday) and the end of a day", () => {
    expect(localInputWeekday("2027-01-10T20:00")).toBe(6); // a Sunday
    expect(localInputWeekday("2027-01-11")).toBe(0);
    expect(localDateEndToUtc("2027-01-10", "Asia/Muscat")?.toISOString()).toBe("2027-01-10T19:59:00.000Z");
  });
});
