// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (S2): on the مشرفة's page of an أميرة, each student row adds
// «التقدّم في السورة» beside «آخر تلاوة»: «الآية 12 من 30», «لم تبدأ بعد» when
// seated with nothing counted, «—» for a student with no such مقرر. With no
// student in a مقرر that has a سورة, the cell is not there at all.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

const detail = {
  id: "t-1",
  name: "Amal",
  full_name: "Amal Bint Said",
  email: "amal@example.com",
  phone: null,
  country_code: "OM",
  qiraat_taught: [],
  last_seen_at: null,
  calendar_connected: false,
  supervisor: null,
  rooms_count: 1,
  students_count: 3,
  pending_count: 0,
  sessions_held_30d: 0,
  sessions_cancelled_30d: 0,
  attendance_rate_30d: null,
  last_session_at: null,
  next_session_at: null,
  rooms: [],
  sessions: [],
};

const student = (id: string, name: string, extra: Record<string, unknown>) => ({
  id,
  name,
  full_name: name,
  email: `${id}@example.com`,
  phone: null,
  country_code: null,
  country: null,
  rooms: [{ id: "r-1", name: "Al-Nour", since: "2027-01-20T00:00:00Z" }],
  since: "2027-01-20T00:00:00Z",
  attendance_rate: null,
  last_recitation_at: "2027-02-10T00:00:00Z",
  ...extra,
});

let students: ReturnType<typeof student>[] = [];

const get = vi.fn(async (url: string) => {
  if (url === "supervision/teachers/t-1") return { data: detail };
  if (url === "supervision/teachers/t-1/students") return { data: students };
  if (url === "courses/current") return { data: { course: null, teacher_add_closed: false } };
  return Promise.reject({ isAxiosError: true, response: { status: 404, data: { code: "not_found" } } });
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { TeacherDetailPage } from "./TeacherDetailPage";

async function openStudents() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/supervision/teachers/t-1"]}>
        <Routes>
          <Route path="/supervision/teachers/:id" element={<TeacherDetailPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await screen.findByRole("heading", { name: "Amal Bint Said" });
  const tab = screen.getByRole("tab", { name: /supervision.teacher.tabs.students/ });
  fireEvent.mouseDown(tab, { button: 0 });
  fireEvent.click(tab);
  return screen.findByTestId("teacher-students");
}

const rowOf = (list: HTMLElement, name: string) =>
  within(list).getByRole("link", { name: `supervision.teacher.students.openProgress ${name}` }).closest("li")!;

describe("TeacherDetailPage, the furthest آية per student (AF-049 S2)", () => {
  beforeEach(() => {
    get.mockClear();
    useAuthStore.setState({
      user: { id: "s-1", name: "Supervisor One", role: "supervisor", permissions: ["supervision_view"] } as User,
    });
  });

  it("«الآية 12 من 30», «لم تبدأ بعد» and «—» beside «آخر تلاوة»", async () => {
    students = [
      student("st-1", "Sara", { surah_furthest_ayah: 12, surah_ayahs_total: 30 }),
      student("st-2", "Huda", { surah_furthest_ayah: null, surah_ayahs_total: 30 }),
      student("st-3", "Mona", { surah_furthest_ayah: null, surah_ayahs_total: null }),
    ];
    const list = await openStudents();
    const sara = within(rowOf(list, "Sara")).getByTestId("student-surah-progress");
    expect(sara).toHaveTextContent("supervision.teacher.students.surahProgress");
    expect(sara).toHaveTextContent("recitations.reachedAyahHers 12 | 30");
    expect(within(rowOf(list, "Huda")).getByTestId("student-surah-progress")).toHaveTextContent(
      "supervision.teacher.students.surahNotStarted",
    );
    expect(within(rowOf(list, "Mona")).getByTestId("student-surah-progress")).toHaveTextContent("supervision.card.none");
    // «آخر تلاوة» keeps its place, just before.
    const terms = within(rowOf(list, "Sara"))
      .getAllByRole("term")
      .map((d) => d.textContent);
    expect(terms.slice(-2)).toEqual(["supervision.teacher.students.lastRecitation", "supervision.teacher.students.surahProgress"]);
  });

  it("no student in a مقرر with a سورة (null keys, or an older server): no cell", async () => {
    students = [
      student("st-1", "Sara", { surah_furthest_ayah: null, surah_ayahs_total: null }),
      student("st-2", "Huda", {}),
    ];
    const list = await openStudents();
    expect(within(list).queryAllByTestId("student-surah-progress")).toHaveLength(0);
    expect(within(rowOf(list, "Sara")).getAllByRole("term")).toHaveLength(4);
  });
});
