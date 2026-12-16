// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042 (plan 2.4.5): the coverage tab's lists from a fixture.

import { describe, expect, it } from "vitest";
import type { HelpScreen } from "../../data/helpScreens";
import { adminHv } from "../../test/helpVideosFixture";
import { coverage } from "./helpCoverage";

const screens: HelpScreen[] = [
  { key: "home", route: "/", ar: "", en: "", roles: ["student", "teacher", "supervisor", "staff"] },
  { key: "session", route: "/sessions/:id", ar: "", en: "", roles: ["student", "teacher"] },
  { key: "users", route: "/users", ar: "", en: "", roles: ["staff"] },
];

describe("coverage", () => {
  const videos = [
    // A teacher video on home covers teacher, supervisor and staff, not students.
    adminHv({ code: "T02", audience: "teacher", screens: [{ key: "home", start: 12, order: 10 }] }),
    // A student video on session covers both roles there.
    adminHv({ code: "ST07", audience: "student", screens: [{ key: "session", start: 20, order: 10 }] }),
    // No file yet: maps users, but covers nothing.
    adminHv({ code: "P13", audience: "staff", file_key: null, file_present: false, status: "hidden", screens: [{ key: "users", start: 0, order: 10 }] }),
    // Published, but its file is not on the server: covers nothing either.
    adminHv({ code: "P14", audience: "staff", file_present: false, screens: [{ key: "users", start: 0, order: 10 }] }),
    // A mapping to a screen a release removed.
    adminHv({ code: "P99", audience: "staff", screens: [{ key: "old-page", start: 5, order: 10 }, { key: "home", start: 0, order: 20 }] }),
    // Mapped to nothing.
    adminHv({ code: "S01", audience: "supervisor", screens: [] }),
  ];

  it("lists bare screens per role that reaches them", () => {
    const c = coverage(screens, videos);
    expect(c.bare.map((b) => [b.screen.key, b.roles])).toEqual([
      ["home", ["student"]],
      ["users", ["staff"]],
    ]);
    expect(c.bare.find((b) => b.screen.key === "users")?.pending).toEqual(["P13", "P14"]);
  });

  it("lists mappings to keys that no longer exist", () => {
    expect(coverage(screens, videos).orphans).toEqual([{ key: "old-page", videos: [{ id: "id-P99", code: "P99", start: 5 }] }]);
  });

  it("lists unmapped videos and mapped videos that are not shown", () => {
    const c = coverage(screens, videos);
    expect(c.unmapped.map((v) => v.code)).toEqual(["S01"]);
    expect(c.notShown.map((v) => v.code)).toEqual(["P13", "P14"]);
  });

  it("a hidden video with a file covers nothing either", () => {
    const c = coverage(screens, [adminHv({ code: "T02", audience: "teacher", status: "hidden", screens: [{ key: "home", start: 0, order: 10 }] })]);
    expect(c.bare.find((b) => b.screen.key === "home")?.roles).toEqual(["student", "teacher", "supervisor", "staff"]);
  });
});
