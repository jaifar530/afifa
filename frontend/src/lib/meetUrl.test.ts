// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import { isMeetUrl } from "./meetUrl";

describe("Meet links", () => {
  it("accepts Google Meet addresses", () => {
    expect(isMeetUrl("https://meet.google.com/abc-defg-hij")).toBe(true);
    expect(isMeetUrl("https://meet.google.com/abc-defg-hij?authuser=1")).toBe(true);
  });

  it("refuses anything else", () => {
    for (const bad of [
      null,
      undefined,
      "",
      "http://meet.google.com/abc-defg-hij",
      "https://meet.google.com/",
      "https://meet.google.com.evil.example/abc",
      "https://evil.example/meet.google.com/abc",
      "https://user@meet.google.com/abc",
      "https://meet.google.com:8443/abc",
      "javascript:alert(1)",
      "not a url",
    ]) {
      expect(isMeetUrl(bad), String(bad)).toBe(false);
    }
  });
});
