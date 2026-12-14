// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-030: the pasted Meet link normaliser (plan 5.3, tests of plan 11).

import { describe, expect, it } from "vitest";
import { isValidMeetLink, normalizeMeetLink } from "./meetLink";

const CANON = "https://meet.google.com/abc-defg-hij";

describe("normalizeMeetLink", () => {
  it("keeps the canonical form", () => {
    expect(normalizeMeetLink(CANON)).toBe(CANON);
  });

  it("forgives spaces, capitals, a missing scheme, a query and a fragment", () => {
    expect(normalizeMeetLink("  https://meet.google.com/abc-defg-hij  ")).toBe(CANON);
    expect(normalizeMeetLink("HTTPS://Meet.Google.com/ABC-DEFG-HIJ")).toBe(CANON);
    expect(normalizeMeetLink("meet.google.com/abc-defg-hij")).toBe(CANON);
    expect(normalizeMeetLink("https://meet.google.com/abc-defg-hij?authuser=0&hs=122")).toBe(CANON);
    expect(normalizeMeetLink("https://meet.google.com/abc-defg-hij#x")).toBe(CANON);
  });

  it("takes the first Meet address of a pasted joining-info text", () => {
    const text =
      "Weekly class\nWednesday, 4:00 – 5:00pm\nGoogle Meet joining info\nVideo call link: https://meet.google.com/abc-defg-hij\nOr dial: (US) +1 555 0100";
    expect(normalizeMeetLink(text)).toBe(CANON);
    expect(normalizeMeetLink("رابط الحلقة: meet.google.com/abc-defg-hij شكرًا")).toBe(CANON);
  });

  it("accepts codes of other lengths that follow the pattern", () => {
    expect(normalizeMeetLink("https://meet.google.com/ab-cd-ef")).toBe("https://meet.google.com/ab-cd-ef");
    expect(normalizeMeetLink(`https://meet.google.com/${"a".repeat(40)}-b-c`)).toBe(
      `https://meet.google.com/${"a".repeat(40)}-b-c`,
    );
  });

  it("refuses everything else", () => {
    for (const bad of [
      "",
      "   ",
      null,
      undefined,
      "http://meet.google.com/abc-defg-hij",
      "ftp://meet.google.com/abc-defg-hij",
      "https://zoom.us/j/123",
      "https://meet.google.com.evil.example/abc-defg-hij",
      "https://evil.example/meet.google.com/abc-defg-hij",
      "https://meet.google.com/new",
      "https://meet.google.com/landing",
      "https://meet.google.com/lookup/abc",
      "https://meet.google.com/",
      "https://meet.google.com",
      "https://meet.google.com:443/abc-defg-hij",
      "https://user@meet.google.com/abc-defg-hij",
      "https://meet.google.com/abc-defg-hij/extra",
      "https://meet.google.com/abc_defg_hij",
      "https://meet.google.com/abc-defg",
      "https://meet.google.com/abc-123-hij",
      `https://meet.google.com/${"a".repeat(126)}-b-c`,
      "just some text",
    ]) {
      expect(normalizeMeetLink(bad), String(bad)).toBeNull();
      expect(isValidMeetLink(bad)).toBe(false);
    }
  });
});
