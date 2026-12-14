// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 6.4, 7.2 row 14): the browser never holds the raw Meet link
// before the join link hands it out. No component or page reads
// `SessionPublic.meet_url`, and nothing calls the removed `join-meet`.

import { describe, expect, it } from "vitest";

// `import.meta.glob` needs its options written inline (Vite reads them at build time).

/** Every component and page source (tests excluded), as text. */
const uiSources = {
  ...import.meta.glob<string>(["../components/**/*.{ts,tsx}", "!../components/**/*.test.{ts,tsx}"], { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob<string>(["../pages/**/*.{ts,tsx}", "!../pages/**/*.test.{ts,tsx}"], { query: "?raw", import: "default", eager: true }),
};

/** Every website source outside the tests. */
const allSources = import.meta.glob<string>(["../**/*.{ts,tsx}", "!../**/*.test.{ts,tsx}"], { query: "?raw", import: "default", eager: true });

describe("no raw Meet link in the website", () => {
  it("scans the components and pages", () => {
    expect(Object.keys(uiSources).length).toBeGreaterThan(100);
  });

  it("no component or page reads meet_url", () => {
    const offenders = Object.entries(uiSources)
      .filter(([, text]) => /\bmeet_url\b/.test(text))
      .map(([file]) => file);
    expect(offenders).toEqual([]);
  });

  it("nothing in the website calls join-meet any more", () => {
    // The endpoint path (`sessions/{id}/join-meet`), not test ids such as "join-meet-link".
    const offenders = Object.entries(allSources)
      .filter(([, text]) => /\/join-meet\b/.test(text))
      .map(([file]) => file);
    expect(offenders).toEqual([]);
  });

  it("MeetJoinButton is gone", () => {
    expect(Object.keys(allSources).some((file) => file.includes("MeetJoinButton"))).toBe(false);
  });
});
