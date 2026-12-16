// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan 4.5, addendum 5.1): shown, greyed with a reason, or hidden.

import { describe, expect, it } from "vitest";
import { menuState, type MenuEntryId } from "./menuGuidance";
import { emptyFacts, roleUser, zeroPlatform, zeroScope, zeroStudent, zeroTeaching } from "../test/guidanceFixture";

const ALL: MenuEntryId[] = [
  "home", "myTeachers", "seriesOverview", "attendanceOpen", "chooseSeries", "mySeries", "places",
  "changeRequests", "myChangeRequests", "calendar", "rooms", "recitations", "myCertificates", "help", "users",
  "courses", "supervision", "certificatesAdmin", "analytics", "funnel", "invites", "settings", "helpAdmin",
  "roles", "audit",
];
const reason = (s: ReturnType<typeof menuState>) => (s.kind === "muted" ? s.reasonKey.replace("guidance.menu.", "") : s.kind);

describe("menuState", () => {
  it("no facts or no user: every entry shown (fail open, D4)", () => {
    for (const id of ALL) {
      expect(menuState(id, roleUser("student"), null)).toEqual({ kind: "shown" });
      expect(menuState(id, null, emptyFacts("admin"))).toEqual({ kind: "shown" });
    }
  });

  it("student on an empty platform: her five pages greyed, videos hidden", () => {
    const u = roleUser("student");
    const f = emptyFacts("student");
    expect(reason(menuState("home", u, f))).toBe("shown");
    expect(reason(menuState("chooseSeries", u, f))).toBe("noCourse");
    expect(reason(menuState("calendar", u, f))).toBe("noSessions");
    expect(reason(menuState("rooms", u, f))).toBe("noSeries");
    expect(reason(menuState("recitations", u, f))).toBe("noRecitations");
    expect(reason(menuState("myCertificates", u, f))).toBe("noCertificates");
    expect(reason(menuState("help", u, f))).toBe("hidden");
  });

  it("student set up: lit, except «شهاداتي» until one is handed over; a badge forces it lit", () => {
    const u = roleUser("student");
    const student = { ...zeroStudent(), rooms: 1, recitations: 2 };
    const f = emptyFacts("student", { student, help_videos: 10, course: null });
    for (const id of ["calendar", "rooms", "recitations", "help"] as const) expect(reason(menuState(id, u, f))).toBe("shown");
    expect(reason(menuState("myCertificates", u, f))).toBe("noCertificates");
    expect(reason(menuState("myCertificates", u, f, 1))).toBe("shown");
    expect(reason(menuState("myCertificates", u, { ...f, student: { ...student, certificates: 1 } }))).toBe("shown");
  });

  it("أميرة: «طلباتي» lit with a coming حلقة or a past request; «سلاسل حلقاتي» lit while a مقرر is open", () => {
    const u = roleUser("teacher");
    const f = emptyFacts("teacher");
    expect(reason(menuState("myChangeRequests", u, f))).toBe("afterSeries");
    expect(reason(menuState("mySeries", u, f))).toBe("noCourse");
    const teaching = { ...zeroTeaching(), sessions_upcoming: 3, sessions: 3, rooms: 1 };
    const g = emptyFacts("teacher", { teaching, open_courses: 1, course: emptyFacts("teacher").course });
    expect(reason(menuState("myChangeRequests", u, g))).toBe("shown");
    expect(reason(menuState("calendar", u, g))).toBe("shown");
    expect(reason(menuState("rooms", u, g))).toBe("shown");
  });

  it("مشرفة: greyed until أميرات and series; «الأماكن» always lit (her own institution counts)", () => {
    const u = roleUser("supervisor");
    const f = emptyFacts("supervisor");
    expect(reason(menuState("myTeachers", u, f))).toBe("noTeachers");
    expect(reason(menuState("seriesOverview", u, f))).toBe("noSeries");
    expect(reason(menuState("attendanceOpen", u, f))).toBe("afterFirstSession");
    expect(reason(menuState("changeRequests", u, f))).toBe("noRequests");
    expect(reason(menuState("places", u, f))).toBe("shown");
    expect(reason(menuState("myCertificates", u, f))).toBe("afterStudents");
    const scope = { ...zeroScope(), teachers: 2, series_pending: 1, sessions_completed: 1, change_requests: 1, students: 5 };
    const g = emptyFacts("supervisor", { scope });
    for (const id of ["myTeachers", "seriesOverview", "attendanceOpen", "changeRequests", "myCertificates"] as const)
      expect(reason(menuState(id, u, g))).toBe("shown");
  });

  it("staff on an empty platform: set-up pages lit; supervision, certificates, analytics greyed", () => {
    for (const role of ["platform_staff", "admin"] as const) {
      const u = roleUser(role);
      const f = emptyFacts(role);
      for (const id of ["users", "courses", "invites", "settings", "helpAdmin", "roles", "audit"] as const)
        expect(reason(menuState(id, u, f))).toBe("shown");
      expect(reason(menuState("supervision", u, f))).toBe("afterTeam");
      expect(reason(menuState("certificatesAdmin", u, f))).toBe("noTemplates");
      expect(reason(menuState("analytics", u, f))).toBe("noData");
      expect(reason(menuState("funnel", u, f))).toBe("noData");
      const platform = { ...zeroPlatform(), teachers: 1, certificate_templates: 1, students: 3 };
      const g = emptyFacts(role, { platform });
      for (const id of ["supervision", "certificatesAdmin", "analytics", "funnel"] as const)
        expect(reason(menuState(id, u, g))).toBe("shown");
    }
  });
});
