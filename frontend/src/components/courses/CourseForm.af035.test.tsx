// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-035 phase W2 (plan 5.9.3): the مقرر's minimum stay in Google Meet,
// `meet_min_presence_percent`, 0..100, default 50, checked before sending.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Course } from "../../data/courses";

type Write = (url: string, body: Record<string, unknown>) => Promise<{ data: unknown }>;
const post = vi.fn<Write>(async (_url, body) => ({ data: { ...course(), ...body, id: "c2" } }));
const put = vi.fn<Write>(async (_url, body) => ({ data: { ...course(), ...body } }));
// AF-046: the year is picked from the list of academic years.
const get = vi.fn(async (url: string) => {
  if (url === "admin/academic-years")
    return { data: [{ id: "y1", name: "1448", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" }] };
  return { data: [] };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: (url: string, body: Record<string, unknown>) => post(url, body),
    put: (url: string, body: Record<string, unknown>) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { CourseForm, parseMinPresence } from "./CourseForm";

function course(over: Partial<Course> = {}): Course {
  return {
    id: "c1",
    name_ar: "مقرر الربيع",
    name_en: null,
    academic_year: "1448",
    timezone: "Asia/Muscat",
    registration_opens_at: "2027-01-20T04:00:00Z",
    registration_closes_at: "2027-01-30T19:59:00Z",
    teaching_starts_on: "2027-02-01",
    teaching_ends_on: "2027-04-30",
    default_capacity: 15,
    default_duration_minutes: 60,
    late_after_minutes: 10,
    attendance_reminder_after_minutes: 60,
    attendance_notice_hour: 8,
    teacher_attendance_edit_days: 7,
    attendance_certificate_percent: 75,
    published_at: null,
    archived_at: null,
    state: "draft",
    last_day_to_add: "2027-01-19",
    breaks: [],
    ...over,
  };
}

function renderForm(c?: Course) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <CourseForm course={c} />
    </QueryClientProvider>,
  );
}

async function fillNew() {
  fireEvent.change(screen.getByLabelText("courses.fields.nameAr"), { target: { value: "مقرر الخريف" } });
  // AF-046: picked from the list (was typed).
  await screen.findByText("1448", { selector: "option" });
  fireEvent.change(screen.getByLabelText("courses.fields.year"), { target: { value: "y1" } });
  fireEvent.change(screen.getByLabelText("courses.fields.registrationOpens"), { target: { value: "2027-08-01T08:00" } });
  fireEvent.change(screen.getByLabelText("courses.fields.registrationCloses"), { target: { value: "2027-08-15T23:59" } });
  fireEvent.change(screen.getByLabelText("courses.fields.teachingFrom"), { target: { value: "2027-09-01" } });
  fireEvent.change(screen.getByLabelText("courses.fields.teachingTo"), { target: { value: "2027-12-31" } });
}

describe("AF-035 course.minPresence", () => {
  beforeEach(() => {
    post.mockClear();
    put.mockClear();
  });

  it("parses whole numbers 0..100 only", () => {
    expect(parseMinPresence("0")).toBe(0);
    expect(parseMinPresence("50")).toBe(50);
    expect(parseMinPresence(" 100 ")).toBe(100);
    for (const bad of ["", "101", "-1", "4.5", "abc", "1e2"]) expect(parseMinPresence(bad), bad).toBeNull();
  });

  it("a new مقرر starts at 50, labelled with the plan's words, and sends it", async () => {
    renderForm();
    const input = screen.getByLabelText("course.minPresence");
    expect(input).toHaveValue(50);
    expect(input).toHaveAttribute("min", "0");
    expect(input).toHaveAttribute("max", "100");
    await fillNew();
    fireEvent.submit(screen.getByTestId("course-form"));
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    expect(post.mock.calls[0]![1]).toMatchObject({ meet_min_presence_percent: 50 });
  });

  it("0 is accepted (any stay counts)", async () => {
    renderForm();
    await fillNew();
    fireEvent.change(screen.getByLabelText("course.minPresence"), { target: { value: "0" } });
    fireEvent.submit(screen.getByTestId("course-form"));
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    expect(post.mock.calls[0]![1]).toMatchObject({ meet_min_presence_percent: 0 });
  });

  it("refuses 101, -1, 4.5 and empty before sending", async () => {
    renderForm();
    await fillNew();
    for (const bad of ["101", "-1", "4.5", ""]) {
      fireEvent.change(screen.getByLabelText("course.minPresence"), { target: { value: bad } });
      fireEvent.submit(screen.getByTestId("course-form"));
      expect(await screen.findByRole("alert")).toHaveTextContent("course.minPresenceInvalid");
    }
    expect(post).not.toHaveBeenCalled();
  });

  it("editing shows the stored value and sends a change; an older server's مقرر shows 50", async () => {
    renderForm(course({ meet_min_presence_percent: 70 }));
    const input = screen.getByLabelText("course.minPresence");
    expect(input).toHaveValue(70);
    fireEvent.change(input, { target: { value: "60" } });
    fireEvent.submit(screen.getByTestId("course-form"));
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put.mock.calls[0]![0]).toBe("admin/courses/c1");
    expect(put.mock.calls[0]![1]).toMatchObject({ meet_min_presence_percent: 60 });
  });

  it("a course without the field (older server) reads 50", () => {
    renderForm(course());
    expect(screen.getByLabelText("course.minPresence")).toHaveValue(50);
  });
});
