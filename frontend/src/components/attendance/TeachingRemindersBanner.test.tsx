// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: the home-page banners (open attendance with «أُبلغت
// مشرفتكِ», untitled حلقات of the next 7 days per series).

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { TeachingReminders } from "../../data/attendance";

let body: TeachingReminders;
const get = vi.fn(async (url: string) => {
  expect(url).toBe("me/teaching-reminders");
  return { data: body };
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key} ${Object.values(opts).join(" | ")}` : key,
    i18n: { language: "ar" },
  }),
}));

import { TeachingRemindersBanner } from "./TeachingRemindersBanner";

function renderBanner(role: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <TeachingRemindersBanner role={role} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const open = (id: string, told: boolean) => ({
  session_id: id,
  room_id: "r1",
  room_name: "Series A",
  teacher_id: "t1",
  teacher_name: "T1",
  teacher_full_name: "Teacher One",
  sequence_no: 2,
  title: null,
  scheduled_at: "2030-02-02T14:00:00Z",
  due_at: "2030-02-02T15:00:00Z",
  timezone: "Asia/Muscat",
  students: 4,
  age_minutes: 90,
  reminder_sent_at: "2030-02-02T16:00:00Z",
  supervisor_told_at: told ? "2030-02-03T04:00:00Z" : null,
});

describe("TeachingRemindersBanner", () => {
  beforeEach(() => {
    get.mockClear();
  });

  it("lists open attendance with a link to the sheet, and says when her مشرفة was told", async () => {
    body = {
      untitled: [],
      open_attendance: [open("s1", true), open("s2", false), { ...open("s3", true), notice_to: "admins" as const }],
    };
    renderBanner("teacher");
    const banner = await screen.findByTestId("banner-open-attendance");
    expect(banner).toHaveTextContent("attendance.banner.openTitle 3");
    const links = within(banner).getAllByRole("link");
    expect(links.map((a) => a.getAttribute("href"))).toEqual([
      "/sessions/s1/attendance",
      "/sessions/s2/attendance",
      "/sessions/s3/attendance",
    ]);
    const told = within(banner).getAllByTestId("banner-told");
    expect(told.map((x) => x.textContent)).toEqual(["attendance.banner.supervisorTold", "attendance.banner.adminsTold"]);
    expect(screen.queryByTestId("banner-untitled")).toBeNull();
  });

  it("groups untitled حلقات by series and links to the titles page", async () => {
    const u = (id: string, room: string, n: number) => ({
      session_id: id,
      room_id: room,
      room_name: room === "r1" ? "Series A" : "Series B",
      sequence_no: n,
      scheduled_at: "2030-02-04T14:00:00Z",
      timezone: "Asia/Muscat",
    });
    body = { untitled: [u("a", "r1", 3), u("b", "r1", 4), u("c", "r2", 1)], open_attendance: [] };
    renderBanner("supervisor");
    const banner = await screen.findByTestId("banner-untitled");
    expect(banner).toHaveTextContent("attendance.banner.untitledTitle 3");
    expect(within(banner).getAllByRole("link").map((a) => a.getAttribute("href"))).toEqual([
      "/series/r1/titles",
      "/series/r2/titles",
    ]);
  });

  it("asks nothing for a student and draws nothing when there is nothing to do", async () => {
    body = { untitled: [], open_attendance: [] };
    const { container } = renderBanner("student");
    expect(get).not.toHaveBeenCalled();
    expect(container).toBeEmptyDOMElement();
  });
});
