// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: the supervisor's home. Totals over her teachers, a card per
// teacher with a warning mark (no session in 14 days, or requests waiting),
// her own halaqat, and no listening.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";

const DAY = 24 * 60 * 60 * 1000;
const ago = (days: number) => new Date(Date.now() - days * DAY).toISOString();

const card = (id: string, name: string, extra: Record<string, unknown> = {}) => ({
  id,
  name,
  full_name: `${name} Full`,
  email: `${id}@example.com`,
  phone: null,
  country_code: null,
  qiraat_taught: [],
  last_seen_at: null,
  calendar_connected: false,
  supervisor: { id: "s-1", name: "Supervisor One" },
  rooms_count: 1,
  students_count: 4,
  pending_count: 0,
  sessions_held_30d: 6,
  sessions_cancelled_30d: 1,
  attendance_rate_30d: 87.5,
  last_session_at: ago(2),
  next_session_at: null,
  ...extra,
});

let teachers: unknown[] = [];
const get = vi.fn(async (url: string) => {
  if (url === "supervision/teachers") {
    return {
      data: { teachers, totals: { teachers: teachers.length, rooms: 3, students: 12, pending: 2, sessions_week: 5 } },
    };
  }
  if (url === "rooms") {
    return {
      data: {
        items: [
          { id: "r-own", name: "Her Own Halaqah", teacher_id: "s-1", enrolled_count: 3 },
          { id: "r-t1", name: "Teacher Halaqah", teacher_id: "t-ok", enrolled_count: 5 },
        ],
        total: 2,
        limit: 100,
        offset: 0,
      },
    };
  }
  return { data: {} };
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "en" },
  }),
}));

import { SupervisorHome } from "./SupervisorHome";

const supervisor = { id: "s-1", name: "Supervisor One", role: "supervisor", permissions: ["supervision_view"] } as User;

function renderHome() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <SupervisorHome user={supervisor} homeGreeting="Welcome" />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("SupervisorHome", () => {
  beforeEach(() => {
    get.mockClear();
    teachers = [
      card("t-ok", "Amal"),
      card("t-quiet", "Basma", { last_session_at: ago(20) }),
      card("t-pending", "Huda", { pending_count: 2 }),
    ];
  });

  it("shows the totals over her teachers", async () => {
    renderHome();
    const totals = await screen.findByTestId("supervision-totals");
    expect(within(totals).getByTestId("total-teachers")).toHaveTextContent("3");
    expect(within(totals).getByTestId("total-rooms")).toHaveTextContent("3");
    expect(within(totals).getByTestId("total-students")).toHaveTextContent("12");
    expect(within(totals).getByTestId("total-sessions_week")).toHaveTextContent("5");
  });

  it("marks the teachers that need a look, and lists them first", async () => {
    renderHome();
    const quiet = await screen.findByTestId("teacher-card-t-quiet");
    expect(within(quiet).getByTestId("teacher-needs-look")).toHaveAccessibleName("supervision.card.needsLook");
    expect(quiet).toHaveTextContent("supervision.card.quiet 14");
    const pending = screen.getByTestId("teacher-card-t-pending");
    expect(within(pending).getByTestId("teacher-needs-look")).toBeInTheDocument();
    expect(pending).toHaveTextContent("supervision.card.pending 2");
    const ok = screen.getByTestId("teacher-card-t-ok");
    expect(within(ok).queryByTestId("teacher-needs-look")).toBeNull();
    expect(ok).toHaveTextContent("88%");

    const order = screen.getAllByTestId(/^teacher-card-/).map((el) => el.dataset.testid);
    expect(order).toEqual(["teacher-card-t-quiet", "teacher-card-t-pending", "teacher-card-t-ok"]);
    expect(within(ok).getByRole("link", { name: "supervision.card.openAria Amal Full" })).toHaveAttribute(
      "href",
      "/supervision/teachers/t-ok",
    );
  });

  it("lists her own halaqat only, and offers no listening", async () => {
    renderHome();
    const own = await screen.findByTestId("supervisor-own-rooms");
    expect(within(own).getByText("Her Own Halaqah")).toBeInTheDocument();
    expect(within(own).queryByText("Teacher Halaqah")).toBeNull();
    expect(screen.queryByText(/استماع|liveSession|listen/i)).toBeNull();
    expect(screen.queryByRole("button", { name: /listen|join|observe/i })).toBeNull();
  });

  it("says when no teacher is assigned to her yet", async () => {
    teachers = [];
    renderHome();
    expect(await screen.findByText("supervision.home.noTeachers")).toBeInTheDocument();
  });
});
