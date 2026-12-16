// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W2 (build notes 1.8 W2): the change-request lists name the
// مقرر on each row and offer a filter chip per مقرر only when the requests
// span more than one; with one مقرر the lists are today's.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

function request(over: Record<string, unknown>) {
  return {
    id: "q1",
    room_id: "r1",
    room_name: "حلقة الأحد 20:00",
    teacher_id: "t1",
    teacher_name: "Amal",
    timezone: "Asia/Muscat",
    course_id: "maryam",
    course_name: "سورة مريم",
    session_id: "s1",
    sequence_no: 2,
    session_title: null,
    session_at: "2027-02-14T16:00:00Z",
    session_status: "scheduled",
    scope: "one",
    kind: "cancel",
    proposed_date: null,
    proposed_weekday: null,
    proposed_start_minute: null,
    proposed_at: null,
    original_at: "2027-02-14T16:00:00Z",
    original_weekday: null,
    original_start_minute: null,
    reason: "سفر",
    status: "pending",
    decided_by_name: null,
    decided_at: null,
    decision_note: null,
    applied_count: null,
    created_at: "2027-02-09T08:00:00Z",
    supervisor_name: "Sup",
    decider: "supervisor",
    can_decide: false,
    can_approve: false,
    can_withdraw: false,
    ...over,
  };
}

let rows: ReturnType<typeof request>[] = [];
const get = vi.fn<(url: string, opts?: { params?: { status?: string } }) => Promise<unknown>>(async (url, opts) => {
  if (url === "me/change-requests") return { data: rows };
  if (url === "change-requests") {
    const status = opts?.params?.status;
    if (status === "pending") return { data: rows.filter((r) => r.status === "pending") };
    if (status === "decided") return { data: rows.filter((r) => r.status === "approved" || r.status === "rejected") };
    return { data: rows };
  }
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string, opts?: { params?: { status?: string } }) => get(url, opts), post: vi.fn() },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { ChangeRequestsPage } from "./ChangeRequestsPage";
import { MyChangeRequestsPage } from "./MyChangeRequestsPage";

function renderPage(page: "decide" | "mine") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>{page === "decide" ? <ChangeRequestsPage /> : <MyChangeRequestsPage />}</MemoryRouter>
    </QueryClientProvider>,
  );
}

const roomsOf = () => screen.getAllByTestId("change-request").map((el) => el.textContent ?? "");

describe("change-request lists (AF-046)", () => {
  beforeEach(() => {
    useAuthStore.setState({
      user: { id: "s1", name: "Huda", role: "supervisor", permissions: ["supervision_view", "supervision_manage", "change_request_decide"] } as User,
    });
  });

  it("decide: a course chosen on one tab does not empty another tab's list", async () => {
    rows = [
      request({ id: "q1", room_name: "حلقة مريم" }),
      request({ id: "q2", room_name: "حلقة الحج", course_id: "hajj", course_name: "سورة الحج" }),
      request({ id: "q3", room_name: "حلقة الأنبياء", course_id: "anbiya", course_name: "سورة الأنبياء", status: "approved" }),
      request({ id: "q4", room_name: "حلقة مريم ٢", status: "approved" }),
    ];
    renderPage("decide");
    await screen.findAllByTestId("change-request");
    fireEvent.click(within(screen.getByTestId("course-filter")).getByRole("button", { name: "سورة الحج" }));
    expect(roomsOf()).toHaveLength(1);
    // «decided»: rows of مريم and الأنبياء only; the الحج choice no longer applies.
    fireEvent.click(screen.getByRole("tab", { name: "changeRequests.filter.decided" }));
    await waitFor(() => expect(roomsOf()).toHaveLength(2));
    expect(within(screen.getByTestId("course-filter")).getByRole("button", { name: "changeRequests.allCourses" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  for (const page of ["decide", "mine"] as const) {
    it(`${page}: no مقرر chip or filter when every request is in one مقرر`, async () => {
      rows = [request({ id: "q1" }), request({ id: "q2", room_name: "حلقة الاثنين" })];
      renderPage(page);
      expect(await screen.findAllByTestId("change-request")).toHaveLength(2);
      expect(screen.queryByTestId("course-chip")).toBeNull();
      expect(screen.queryByTestId("course-filter")).toBeNull();
    });

    it(`${page}: names the مقرر on each row and filters by it when they span several`, async () => {
      rows = [
        request({ id: "q1", room_name: "حلقة مريم" }),
        request({ id: "q2", room_name: "حلقة الحج", course_id: "hajj", course_name: "سورة الحج" }),
      ];
      renderPage(page);
      const cards = await screen.findAllByTestId("change-request");
      expect(within(cards[0]!).getByTestId("course-chip")).toHaveTextContent("سورة مريم");
      expect(within(cards[1]!).getByTestId("course-chip")).toHaveTextContent("سورة الحج");
      const filter = screen.getByTestId("course-filter");
      expect(within(filter).getByRole("button", { name: "changeRequests.allCourses" })).toHaveAttribute("aria-pressed", "true");
      fireEvent.click(within(filter).getByRole("button", { name: "سورة الحج" }));
      expect(roomsOf()).toHaveLength(1);
      expect(roomsOf()[0]).toContain("حلقة الحج");
      fireEvent.click(within(filter).getByRole("button", { name: "changeRequests.allCourses" }));
      expect(roomsOf()).toHaveLength(2);
    });
  }
});
