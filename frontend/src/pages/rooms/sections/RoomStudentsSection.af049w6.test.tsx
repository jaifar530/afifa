// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (S2): on the series page («الطالبات»), a series of a مقرر with a
// سورة reads the series' student memory once and shows, under each student,
// «التقدّم في السورة: الآية 12 من 30» (or «… لم تبدأ بعد»). A free حلقة, or a
// مقرر with no سورة, sends no request and shows nothing new.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { Room, User } from "../../../types";

let memory: unknown[] = [];
const get = vi.fn(async (url: string) => {
  if (url === "rooms/r-1/student-memory") return { data: memory };
  return { data: { items: [], total: 0, limit: 100, offset: 0 } };
});
vi.mock("../../../lib/api", () => ({
  api: { get: (url: string) => get(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { RoomStudentsSection } from "./RoomStudentsSection";

const teacher = { id: "t-1", role: "teacher", permissions: ["records_write"] } as unknown as User;

const room = (courseSurah: number | null) =>
  ({
    id: "r-1",
    name: "سلسلة الأحد",
    teacher_id: "t-1",
    max_students: 10,
    enrolled_count: 2,
    pending_count: 0,
    is_active: true,
    course_id: courseSurah === null ? null : "c1",
    course_surah: courseSurah,
    capabilities: ["room_edit", "enrollments_view", "enrollments_manage", "invite"],
  }) as unknown as Room;

const enrollments = [
  { id: "e-1", student_id: "st-1", student_name: "Sara", enrolled_at: "2027-01-20T00:00:00Z" },
  { id: "e-2", student_id: "st-2", student_name: "Huda", enrolled_at: "2027-01-21T00:00:00Z" },
];

function draw(r: Room) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <RoomStudentsSection
          room={r}
          user={teacher}
          enrollments={enrollments}
          enrolledCount={2}
          showActions
          isArchived={false}
          onRefresh={() => {}}
          onInviteOpen={() => {}}
          onRemoveEnrollment={() => {}}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("RoomStudentsSection, the furthest آية per student (AF-049 S2)", () => {
  beforeEach(() => {
    get.mockClear();
    memory = [];
  });

  it("a series of سورة الملك: «الآية 12 من 30» and «لم تبدأ بعد» under the students", async () => {
    memory = [
      { student_id: "st-1", student_name: "Sara", last_stop: null, recurring_error: null, next_target: null, surah_furthest_ayah: 12, surah_ayahs_total: 30 },
      { student_id: "st-2", student_name: "Huda", last_stop: null, recurring_error: null, next_target: null, surah_furthest_ayah: null, surah_ayahs_total: 30 },
    ];
    draw(room(67));
    expect(await screen.findByTestId("student-surah-progress-st-1")).toHaveTextContent("recitations.surahProgressLine 12 | 30");
    expect(screen.getByTestId("student-surah-progress-st-2")).toHaveTextContent("recitations.surahProgressNotStarted");
    expect(get).toHaveBeenCalledWith("rooms/r-1/student-memory");
  });

  it("an answer with null totals (an older server or a مقرر without a سورة now): no line", async () => {
    memory = [{ student_id: "st-1", student_name: "Sara", last_stop: null, recurring_error: null, next_target: null }];
    draw(room(67));
    await vi.waitFor(() => expect(get).toHaveBeenCalledWith("rooms/r-1/student-memory"));
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId("student-surah-progress-st-1")).toBeNull();
    expect(screen.getByText("Sara")).toBeInTheDocument();
  });

  it("a free حلقة: no request, no line", async () => {
    draw(room(null));
    expect(await screen.findByText("Sara")).toBeInTheDocument();
    await new Promise((r) => setTimeout(r, 20));
    expect(get).not.toHaveBeenCalledWith("rooms/r-1/student-memory");
    expect(screen.queryByTestId("student-surah-progress-st-1")).toBeNull();
  });
});
