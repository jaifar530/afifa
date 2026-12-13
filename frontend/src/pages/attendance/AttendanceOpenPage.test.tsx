// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D (D35): «حضور لم يؤخذ», grouped by أميرة, with the age of
// each حلقة, and the course overview.

import { describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const item = (id: string, teacher: string, age: number, told: boolean) => ({
  session_id: id,
  room_id: `room-${teacher}`,
  room_name: `Series ${teacher}`,
  teacher_id: teacher,
  teacher_name: teacher,
  teacher_full_name: `Teacher ${teacher}`,
  sequence_no: 1,
  title: null,
  scheduled_at: "2030-02-02T14:00:00Z",
  due_at: "2030-02-02T15:00:00Z",
  timezone: "Asia/Muscat",
  students: 5,
  age_minutes: age,
  reminder_sent_at: "2030-02-02T16:00:00Z",
  supervisor_told_at: told ? "2030-02-03T04:00:00Z" : null,
});

const get = vi.fn(async (url: string) => {
  if (url === "attendance/open") {
    return { data: { items: [item("s1", "t1", 3000, true), item("s2", "t2", 70, false), item("s3", "t1", 40, false)] } };
  }
  if (url === "attendance/overview") {
    return {
      data: {
        course: { id: "c1", name_ar: "مقرر", timezone: "Asia/Muscat", attendance_certificate_percent: 75 },
        teachers: [{ teacher_id: "t1", name: "t1", full_name: "Teacher t1", on_time: 4, late: 1, open: 2, not_held: 1 }],
        series: [
          { room_id: "r1", name: "Series t1", teacher_id: "t1", teacher_name: "t1", held: 6, attended: 18, counted: 24, percent: 75 },
        ],
        absences: [
          { student_id: "st1", name: "St", full_name: "Student One", room_id: "r1", room_name: "Series t1", teacher_name: "t1", streak: 3, last_at: "2030-02-02T14:00:00Z" },
        ],
      },
    };
  }
  throw new Error(`unexpected ${url}`);
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key} ${Object.values(opts).join(" | ")}` : key,
    i18n: { language: "en" },
  }),
}));

import { AttendanceOpenPage } from "./AttendanceOpenPage";

describe("AttendanceOpenPage", () => {
  it("groups the open حلقات by أميرة with their age and the notices, then the overview", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <AttendanceOpenPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    const t1 = await screen.findByTestId("open-group-t1");
    expect(t1).toHaveTextContent("Teacher t1");
    expect(within(t1).getAllByRole("link").map((a) => a.getAttribute("href"))).toEqual([
      "/sessions/s1/attendance",
      "/sessions/s3/attendance",
    ]);
    // 3000 minutes is two days; Intl words it in the page's language.
    expect(t1).toHaveTextContent("attendance.open.age 2 days ago");
    expect(t1).toHaveTextContent("attendance.open.told");
    const t2 = screen.getByTestId("open-group-t2");
    expect(t2).toHaveTextContent("attendance.open.age 1 hour ago");
    expect(t2).not.toHaveTextContent("attendance.open.told");

    const teachers = await screen.findByTestId("overview-teachers");
    expect(teachers).toHaveTextContent("Teacher t1");
    expect(screen.getByTestId("overview-series")).toHaveTextContent("attendance.overview.percent 75");
    expect(screen.getByTestId("overview-absences")).toHaveTextContent("Student One");
  });
});
