// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 SM5: which open مقرر a screen leads with when two years are open.

import { describe, expect, it } from "vitest";
import type { OpenCourse } from "../data/courses";
import { offersRegistration, orderForAdding, otherYearCourse, preferredOpenCourse } from "./twoYearsOpen";

function c(id: string, over: Partial<OpenCourse> = {}): OpenCourse {
  return {
    id,
    name_ar: id,
    name_en: null,
    academic_year_id: `y-${id}`,
    academic_year: id,
    state: "running",
    registration_opens_at: "2027-01-10T04:00:00Z",
    registration_closes_at: "2027-01-20T04:00:00Z",
    teaching_starts_on: "2027-01-24",
    teaching_ends_on: "2027-05-30",
    last_day_to_add: "2027-01-09",
    teacher_add_closed: true,
    series_count: 0,
    seats_free: 0,
    ...over,
  };
}

const seat = { room_id: "r", room_name: "s", status: "pending" as const };

describe("preferredOpenCourse (the server's order, phase B2)", () => {
  it("her seat's first, pending or approved", () => {
    expect(preferredOpenCourse([c("a", { state: "registration" }), c("b", { my_seat: seat })])?.id).toBe("b");
  });

  it("else the one in registration", () => {
    expect(preferredOpenCourse([c("a"), c("b", { state: "preparing" }), c("r", { state: "registration" })])?.id).toBe("r");
  });

  it("else the preparing one that opens soonest", () => {
    const later = c("late", { state: "preparing", registration_opens_at: "2027-09-01T04:00:00Z" });
    const sooner = c("soon", { state: "preparing", registration_opens_at: "2027-06-01T04:00:00Z" });
    expect(preferredOpenCourse([c("a"), later, sooner])?.id).toBe("soon");
  });

  it("else the first; nothing for an empty list", () => {
    expect(preferredOpenCourse([c("a"), c("b")])?.id).toBe("a");
    expect(preferredOpenCourse([])).toBeNull();
  });
});

describe("otherYearCourse", () => {
  it("the other مقرر while registration is open or to come; never the one shown nor a teaching one", () => {
    const a = c("a");
    const b = c("b", { state: "preparing" });
    expect(otherYearCourse([a, b], "a")?.id).toBe("b");
    expect(otherYearCourse([a, b], "b")).toBeNull();
    expect(otherYearCourse([a, c("r", { state: "registration" })], "a")?.id).toBe("r");
    expect(offersRegistration({ state: "finished" })).toBe(false);
  });
});

describe("orderForAdding", () => {
  it("the أميرة: where she can add first, the list order kept otherwise", () => {
    const closed = c("closed");
    const open = c("open", { state: "preparing", teacher_add_closed: false });
    const open2 = c("open2", { state: "preparing", teacher_add_closed: false });
    expect(orderForAdding([closed, open, open2], true).map((x) => x.id)).toEqual(["open", "open2", "closed"]);
  });

  it("a مشرفة who teaches is not locked: the list order", () => {
    const closed = c("closed", { state: "registration" });
    const open = c("open", { state: "preparing", teacher_add_closed: false });
    expect(orderForAdding([closed, open], false).map((x) => x.id)).toEqual(["closed", "open"]);
  });
});
