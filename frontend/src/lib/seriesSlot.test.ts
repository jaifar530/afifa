// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { seriesSlotText } from "./seriesSlot";

const row = {
  start_minute: 23 * 60 + 30,
  timezone: "Asia/Muscat",
  // Sunday 23:30 Muscat = Sunday 19:30 UTC.
  next_session_at: "2027-02-07T19:30:00Z",
  first_session_at: "2027-02-07T19:30:00Z",
};

describe("seriesSlotText (AF-024 D22)", () => {
  it("gives the clock in the series' zone with its city", () => {
    const s = seriesSlotText(row, "Asia/Muscat", "en");
    expect(s.time).toBe("11:30 PM");
    expect(s.city).toBe("Muscat");
    expect(s.yours).toBeNull();
  });

  it("adds her own weekday and time when her zone differs (around midnight)", () => {
    const s = seriesSlotText(row, "Asia/Kolkata", "en");
    // 19:30 UTC = 01:00 Monday in Kolkata.
    expect(s.yours).toBe("Monday 1:00 AM");
    const riyadh = seriesSlotText(row, "Asia/Riyadh", "en");
    expect(riyadh.yours).toBe("Sunday 10:30 PM");
  });

  it("uses the Arabic clock (as the rest of the app's Intl) and the Arabic city", () => {
    const s = seriesSlotText({ ...row, start_minute: 20 * 60 }, "Asia/Muscat", "ar");
    expect(s.time).toMatch(/[8٨]:[0٠][0٠]/);
    expect(s.time).toContain("م");
    expect(s.city).toBe("مسقط");
  });
});
