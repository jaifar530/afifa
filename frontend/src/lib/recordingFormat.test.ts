// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import { elapsedSince, formatBytes, formatDuration, recordLabelKey } from "./recordingFormat";

describe("recordingFormat", () => {
  it("formats lengths as m:ss and h:mm:ss", () => {
    expect(formatDuration(0)).toBe("0:00");
    expect(formatDuration(61_000)).toBe("1:01");
    expect(formatDuration(59 * 60_000 + 59_999)).toBe("59:59");
    expect(formatDuration(3_600_000 + 5 * 60_000 + 7_000)).toBe("1:05:07");
    expect(formatDuration(-5)).toBe("0:00");
  });

  it("formats sizes in binary units", () => {
    expect(formatBytes(512, "en")).toMatch(/^512\s?byte/);
    expect(formatBytes(45 * 1024 * 1024, "en")).toBe("45 MB");
    expect(formatBytes(1.25 * 1024 * 1024 * 1024, "en")).toBe("1.3 GB");
    // Arabic UI keeps Western digits.
    expect(formatBytes(45 * 1024 * 1024, "ar")).toContain("45");
  });

  it("counts the time since a start", () => {
    const start = "2026-12-13T10:00:00Z";
    expect(elapsedSince(start, Date.parse("2026-12-13T10:12:04Z"))).toBe("12:04");
    expect(elapsedSince("not a date", 0)).toBe("0:00");
  });

  it("labels the record control, with the in-flight text while busy", () => {
    expect(recordLabelKey(false, false)).toBe("recording.start");
    expect(recordLabelKey(true, false)).toBe("recording.stop");
    expect(recordLabelKey(false, true)).toBe("recording.starting");
    expect(recordLabelKey(true, true)).toBe("recording.stopping");
  });
});
