// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan 4.3, 7): the steps of «ابدئي من هنا» per role, from the facts.

import { describe, expect, it } from "vitest";
import { buildSteps, yearSetupHref, type FirstSteps } from "./firstSteps";
import type { GuidanceFacts } from "../data/guidance";
import type { Role } from "../types";
import {
  course,
  emptyFacts,
  roleUser,
  zeroPlatform,
  zeroScope,
  zeroStudent,
  zeroTeaching,
} from "../test/guidanceFixture";

const fmt = { day: (d: string) => `day:${d}`, instant: (i: string) => `at:${i}` };

function steps(role: Role, facts: GuidanceFacts): FirstSteps {
  const r = buildSteps(roleUser(role), facts, fmt);
  if (!r) throw new Error("no steps");
  // Invariants of every card (plan D8): at most one next step, at most one button.
  expect(r.steps.filter((s) => s.state === "next").length).toBeLessThanOrEqual(1);
  expect(r.steps.filter((s) => s.state === "next" && s.action).length).toBeLessThanOrEqual(1);
  for (const s of r.steps) {
    if (s.state === "done" || s.state === "locked") expect(s.action).toBeUndefined();
    if (s.state === "locked") expect(s.noteKey).toBeTruthy();
  }
  return r;
}
const states = (r: FirstSteps) => r.steps.map((s) => `${s.id}:${s.state}`);
const byId = (r: FirstSteps, id: string) => r.steps.find((s) => s.id === id)!;

describe("buildSteps: no facts, no user", () => {
  it("returns null so the home page stays as today (D4)", () => {
    expect(buildSteps(roleUser("student"), null, fmt)).toBeNull();
    expect(buildSteps(null, emptyFacts("student"), fmt)).toBeNull();
  });
});

describe("student", () => {
  it("empty platform: account done, choose locked (no مقرر), attend locked; no button, waiting", () => {
    const r = steps("student", emptyFacts("student"));
    expect(states(r)).toEqual(["account:done", "choose:locked", "attend:locked"]);
    expect(byId(r, "choose").noteKey).toBe("guidance.steps.student.choose.noCourse");
    expect(r.waiting).toBeNull();
    expect(r.allDone).toBe(false);
    expect(r.yearKey).toBe("none");
  });

  it("مقرر preparing: choose locked with the opening date and a meanwhile link", () => {
    const r = steps("student", emptyFacts("student", { open_courses: 1, course: course() }));
    const c = byId(r, "choose");
    expect(c.state).toBe("locked");
    expect(c.noteParams).toEqual({ date: "at:2027-01-10T04:00:00Z" });
    expect(r.waiting).toEqual({ labelKey: "guidance.steps.student.choose.browse", to: "/choose-series" });
    expect(r.yearKey).toBe("y1");
  });

  it("registration open: choose is next with its button to /choose-series", () => {
    const r = steps("student", emptyFacts("student", { open_courses: 1, course: course({ state: "registration" }) }));
    expect(states(r)).toEqual(["account:done", "choose:next", "attend:locked"]);
    expect(byId(r, "choose").action).toEqual({ labelKey: "guidance.steps.student.choose.action", to: "/choose-series" });
    expect(byId(r, "choose").helpScreen).toBe("choose-series");
  });

  it("registration closed without a seat: locked with whom to contact", () => {
    const r = steps("student", emptyFacts("student", { open_courses: 1, course: course({ state: "running" }) }));
    expect(byId(r, "choose").noteKey).toBe("guidance.steps.student.choose.closed");
  });

  it("pending seat: locked with the series name", () => {
    const student = { ...zeroStudent(), seat: { status: "pending" as const, room_id: "r1", room_name: "الأحد 16:00", course_id: "c1" } };
    const r = steps("student", emptyFacts("student", { open_courses: 1, course: course({ state: "registration" }), student }));
    expect(byId(r, "choose").state).toBe("locked");
    expect(byId(r, "choose").noteParams).toEqual({ series: "الأحد 16:00" });
  });

  it("approved seat: attend is next and opens her series", () => {
    const student = { ...zeroStudent(), seat: { status: "approved" as const, room_id: "r1", room_name: "s", course_id: "c1" }, rooms: 1 };
    const r = steps("student", emptyFacts("student", { open_courses: 1, course: course({ state: "registration" }), student }));
    expect(states(r)).toEqual(["account:done", "choose:done", "attend:next"]);
    expect(byId(r, "attend").action?.to).toBe("/rooms/r1");
  });

  it("attended once: all done, no card", () => {
    const student = { ...zeroStudent(), seat: { status: "approved" as const, room_id: "r1", room_name: "s", course_id: "c1" }, attended: 1 };
    const r = steps("student", emptyFacts("student", { open_courses: 1, course: course({ state: "running" }), student }));
    expect(r.allDone).toBe(true);
  });

  it("between years: no card for a student who took part; a brand-new one keeps hers (D21)", () => {
    const returning = { ...zeroStudent(), ever_seated: true, rooms: 1 };
    expect(steps("student", emptyFacts("student", { student: returning })).allDone).toBe(true);
    expect(steps("student", emptyFacts("student")).allDone).toBe(false);
  });
});

describe("أميرة", () => {
  it("empty platform: add-series locked (no مقرر) with the demo as meanwhile", () => {
    const r = steps("teacher", emptyFacts("teacher"));
    expect(states(r)).toEqual(["account:done", "series:locked", "students:locked", "first:locked"]);
    expect(r.waiting).toEqual({ labelKey: "guidance.steps.teacher.demo", to: "/demo" });
  });

  it("مقرر preparing: add-series is next with the last day", () => {
    const r = steps("teacher", emptyFacts("teacher", { open_courses: 1, course: course() }));
    const s = byId(r, "series");
    expect(s.state).toBe("next");
    expect(s.action).toEqual({ labelKey: "guidance.steps.teacher.series.action", to: "/my-series" });
    expect(s.noteParams).toEqual({ date: "day:2027-01-09" });
  });

  it("a draft series: next is to confirm it", () => {
    const teaching = { ...zeroTeaching(), series_draft: 1 };
    const r = steps("teacher", emptyFacts("teacher", { open_courses: 1, course: course(), teaching }));
    expect(byId(r, "series").action?.labelKey).toBe("guidance.steps.teacher.series.confirm");
  });

  it("registration started without a series: locked, through her مشرفة", () => {
    const r = steps("teacher", emptyFacts("teacher", { open_courses: 1, course: course({ state: "registration" }) }));
    expect(byId(r, "series").noteKey).toBe("guidance.steps.teacher.series.closed");
  });

  it("approval on: a step of its own; pending waits, returned is next", () => {
    const pending = { ...zeroTeaching(), series_confirmed: 1, series_pending: 1 };
    let r = steps("teacher", emptyFacts("teacher", { open_courses: 1, course: course(), series_approval: true, teaching: pending }));
    expect(states(r)).toEqual(["account:done", "series:done", "approval:locked", "students:locked", "first:locked"]);
    const returned = { ...pending, series_pending: 0, series_returned: 1 };
    r = steps("teacher", emptyFacts("teacher", { open_courses: 1, course: course(), series_approval: true, teaching: returned }));
    expect(byId(r, "approval").state).toBe("next");
    expect(byId(r, "approval").action?.to).toBe("/my-series");
  });

  it("approval off: no approval step", () => {
    const teaching = { ...zeroTeaching(), series_confirmed: 1, series_offered: 1 };
    const r = steps("teacher", emptyFacts("teacher", { open_courses: 1, course: course(), teaching }));
    expect(r.steps.map((s) => s.id)).not.toContain("approval");
    expect(byId(r, "students").noteKey).toBe("guidance.steps.teacher.students.preparing");
  });

  it("students seated, before teaching starts: first locked with the start day; then next", () => {
    const teaching = { ...zeroTeaching(), series_confirmed: 1, series_offered: 1, course_students: 3 };
    let r = steps("teacher", emptyFacts("teacher", { open_courses: 1, course: course({ state: "registration" }), teaching }));
    expect(byId(r, "first").state).toBe("locked");
    expect(byId(r, "first").noteParams).toEqual({ date: "day:2027-01-24" });
    r = steps("teacher", emptyFacts("teacher", { now: "2027-01-25T08:00:00Z", open_courses: 1, course: course({ state: "running" }), teaching }));
    expect(byId(r, "first").state).toBe("next");
    expect(byId(r, "first").action?.to).toBe("/calendar");
  });

  it("a free حلقة ticks nothing (D12): year counts 0, all-time counts above 0", () => {
    const teaching = { ...zeroTeaching(), rooms: 1, students: 2, sessions: 4 };
    const r = steps("teacher", emptyFacts("teacher", { open_courses: 1, course: course(), teaching }));
    expect(byId(r, "series").state).toBe("next");
    expect(byId(r, "students").state).toBe("locked");
  });

  it("a later step can be ticked while an earlier one is open (D9)", () => {
    const teaching = { ...zeroTeaching(), series_confirmed: 1, series_offered: 1, course_sessions_held: 1 };
    const r = steps("teacher", emptyFacts("teacher", { open_courses: 1, course: course({ state: "registration" }), teaching }));
    expect(byId(r, "first").state).toBe("done");
    expect(byId(r, "students").state).toBe("locked");
  });

  it("between years: no card for an أميرة who taught before", () => {
    const teaching = { ...zeroTeaching(), ever_series: true, rooms: 1 };
    expect(steps("teacher", emptyFacts("teacher", { teaching })).allDone).toBe(true);
  });
});

describe("مشرفة الأميرات", () => {
  it("no أميرات: waits on staff", () => {
    const r = steps("supervisor", emptyFacts("supervisor"));
    expect(states(r)).toEqual(["account:done", "teachers:locked", "series:locked", "follow:locked"]);
    expect(byId(r, "teachers").noteKey).toBe("guidance.steps.supervisor.teachers.none");
    expect(r.links.map((l) => l.to)).toEqual(["/supervision/places", "/my-series"]);
  });

  it("pending series: review is next", () => {
    const scope = { ...zeroScope(), teachers: 2, series_pending: 3 };
    const r = steps("supervisor", emptyFacts("supervisor", { open_courses: 1, course: course(), scope }));
    expect(byId(r, "series").state).toBe("next");
    expect(byId(r, "series").noteParams).toEqual({ n: 3 });
    expect(byId(r, "series").action?.to).toBe("/supervision/series");
  });

  it("أميرات adding: a count and a meanwhile link", () => {
    const scope = { ...zeroScope(), teachers: 3, teachers_with_series: 1 };
    const r = steps("supervisor", emptyFacts("supervisor", { open_courses: 1, course: course(), scope }));
    expect(byId(r, "series").noteParams).toEqual({ with: 1, all: 3 });
    expect(r.waiting?.to).toBe("/supervision/series");
  });

  it("one series offered and one waiting: done, with a note of what remains (D9)", () => {
    const scope = { ...zeroScope(), teachers: 2, series_offered: 1, series_pending: 1 };
    const r = steps("supervisor", emptyFacts("supervisor", { open_courses: 1, course: course(), scope }));
    expect(byId(r, "series").state).toBe("done");
    expect(byId(r, "series").noteKey).toBe("guidance.steps.supervisor.series.pending");
  });

  it("between years: no card once she supervised a series", () => {
    const scope = { ...zeroScope(), teachers: 2, ever_series: true };
    expect(steps("supervisor", emptyFacts("supervisor", { scope })).allDone).toBe(true);
  });
});

describe("مشرفة المنصة and the admin", () => {
  for (const role of ["platform_staff", "admin"] as const) {
    it(`${role}: empty platform: set up the year next, invite open, the rest locked`, () => {
      const r = steps(role, emptyFacts(role));
      expect(states(r)).toEqual([
        "account:done",
        "year_setup:next",
        "team:open",
        "series:locked",
        "registration:locked",
      ]);
      // AF-049 (contract 7): no draft → the set-up wizard.
      expect(byId(r, "year_setup").action).toEqual({
        labelKey: "guidance.steps.staff.year.actionCreate",
        to: "/admin/courses/setup",
      });
      expect(yearSetupHref(emptyFacts(role))).toBe("/admin/courses/setup");
      expect(byId(r, "team").action?.to).toBe("/users?invite=1");
    });
  }

  it("links: staff get settings, templates and the empty catalogue; the admin also roles and invite staff", () => {
    const staffLinks = steps("platform_staff", emptyFacts("platform_staff")).links.map((l) => l.to);
    expect(staffLinks).toEqual(["/admin/settings", "/admin/certificates", "/admin/help-videos"]);
    const adminLinks = steps("admin", emptyFacts("admin", { help_videos: 5 })).links.map((l) => l.to);
    expect(adminLinks).toEqual(["/admin/settings", "/admin/certificates", "/admin/roles", "/users?invite=1"]);
  });

  it("a draft: open it and publish (AF-049: a draft keeps its page, not the wizard)", () => {
    const platform = { ...zeroPlatform(), courses_draft: 1, draft_course_id: "d1" };
    const f = emptyFacts("platform_staff", { platform });
    const r = steps("platform_staff", f);
    expect(byId(r, "year_setup").action).toEqual({
      labelKey: "guidance.steps.staff.year.actionPublish",
      to: "/admin/courses/d1",
    });
    expect(yearSetupHref(f)).toBe("/admin/courses/d1");
  });

  it("with مشرفات: an assign step; one assigned and one not is done with a note", () => {
    const platform = { ...zeroPlatform(), teachers: 2, supervisors: 1, teachers_unassigned: 2 };
    let r = steps("platform_staff", emptyFacts("platform_staff", { open_courses: 1, course: course(), platform }));
    expect(byId(r, "assign").state).toBe("next");
    expect(byId(r, "assign").action?.to).toBe("/admin/supervision");
    r = steps("platform_staff", emptyFacts("platform_staff", { open_courses: 1, course: course(), platform: { ...platform, teachers_unassigned: 1 } }));
    expect(byId(r, "assign").state).toBe("done");
    expect(byId(r, "assign").noteParams).toEqual({ n: 1 });
  });

  it("published, أميرات adding: the series step waits with a count, the launch e-mail as meanwhile", () => {
    const platform = { ...zeroPlatform(), teachers: 4 };
    const scope = { ...zeroScope(), teachers: 4, teachers_with_series: 1 };
    const r = steps("platform_staff", emptyFacts("platform_staff", { open_courses: 1, course: course(), platform, scope }));
    expect(states(r)).toEqual(["account:done", "year_setup:done", "team:done", "series:locked", "registration:locked"]);
    expect(byId(r, "series").noteParams).toEqual({ with: 1, all: 4, date: "day:2027-01-09" });
    expect(r.waiting).toEqual({ labelKey: "guidance.steps.staff.series.launch", to: "/admin/courses/c1" });
    expect(byId(r, "registration").noteParams).toEqual({ date: "at:2027-01-10T04:00:00Z" });
  });

  it("set up: series offered and registration open: no card", () => {
    const platform = { ...zeroPlatform(), teachers: 4 };
    const scope = { ...zeroScope(), teachers: 4, series_offered: 3 };
    const r = steps("admin", emptyFacts("admin", { open_courses: 1, course: course({ state: "registration" }), platform, scope }));
    expect(r.allDone).toBe(true);
  });

  it("between years: the card comes back with «جهّزي مقرر العام» next", () => {
    const platform = { ...zeroPlatform(), teachers: 4 };
    const scope = { ...zeroScope(), teachers: 4, ever_series: true, rooms: 12 };
    const r = steps("platform_staff", emptyFacts("platform_staff", { platform, scope }));
    expect(states(r)).toEqual(["account:done", "year_setup:next", "team:done", "series:locked", "registration:locked"]);
  });
});
