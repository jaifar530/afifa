// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-036 / AF-035: the new in-app notice kinds in «الإشعارات» (payloads as
// the backend branches write them: reminders with `link: "/j/<code>"`, the
// forecast and the month's e-mail for the super admins, Google grants).

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { InboxEntry } from "../../data/inbox";
import { entryLink } from "../../data/inbox";

let items: InboxEntry[] = [];
const get = vi.fn(async (url: string) => {
  if (url === "me/notifications") return { data: { items, unread: items.length } };
  if (url === "me/notifications/unread") return { data: { unread: items.length } };
  throw new Error(`unexpected ${url}`);
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: async () => ({ data: { unread: 0 } }) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "en" },
  }),
}));

import { NotificationsPage } from "./NotificationsPage";

function entry(kind: string, payload: Record<string, unknown>, id = kind): InboxEntry {
  return { id, kind, payload, created_at: "2026-12-14T10:00:00Z", read_at: null };
}

const reminder = {
  session_id: "s1",
  room_id: "r1",
  room_name: "Series A",
  title: null,
  sequence_no: 3,
  scheduled_at: "2026-12-14T14:30:00Z",
  timezone: "Asia/Muscat",
  link: "/j/k7m2-p9xd",
  audience: "student",
};

function renderList() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/notifications"]}>
        <Routes>
          <Route path="/notifications" element={<NotificationsPage />} />
          <Route path="/j/:code" element={<p>join page</p>} />
          <Route path="/admin/settings" element={<p>settings page</p>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("AF-036 / AF-035 notice kinds", () => {
  it("stage A: title with the time in the حلقة's zone; opens the join link", async () => {
    items = [entry("session_reminder_a", { ...reminder, stage: "a" })];
    renderList();
    const row = await screen.findByTestId("inbox-entry-session_reminder_a");
    expect(row).toHaveTextContent("inbox.kinds.session_reminder_a_time 6:30");
    expect(row).toHaveTextContent("Series A");
    fireEvent.click(row);
    expect(await screen.findByText("join page")).toBeInTheDocument();
  });

  it("renders no meet.google.com address even if a payload carried one", async () => {
    items = [entry("session_reminder_b", { ...reminder, minutes: 15, join_url: "https://meet.google.com/abc-defg-hij" })];
    const { container } = renderList();
    await screen.findByTestId("inbox-entry-session_reminder_b");
    expect(container.innerHTML).not.toContain("meet.google.com");
  });

  it("stage B: minutes before", async () => {
    items = [entry("session_reminder_b", { ...reminder, stage: "b", minutes: 15 })];
    renderList();
    expect(await screen.findByTestId("inbox-entry-session_reminder_b")).toHaveTextContent(
      "inbox.kinds.session_reminder_b_minutes 15",
    );
  });

  it("forecast, month at 80% and Google grants lead to the settings page", async () => {
    items = [
      entry("reminder_forecast", { date: "2026-12-15", total: 140, allowance: 100 }),
      entry("email_month_80", { month: "2026-12", sent: 2400, budget: 3000 }),
      entry("google_grants", { count: 80, threshold: 80, cap: 100, guard: true }),
    ];
    renderList();
    expect(await screen.findByTestId("inbox-entry-reminder_forecast")).toHaveTextContent(
      "inbox.kinds.reminder_forecast_detail 140 | 100",
    );
    expect(screen.getByTestId("inbox-entry-email_month_80")).toHaveTextContent("inbox.kinds.email_month_80_detail 2400 | 3000");
    expect(screen.getByTestId("inbox-entry-google_grants")).toHaveTextContent("inbox.kinds.google_grants_guard 80 | 100");
    fireEvent.click(screen.getByTestId("inbox-entry-google_grants"));
    expect(await screen.findByText("settings page")).toBeInTheDocument();
  });

  it("a reminder never links to anything but the join link or the حلقة", () => {
    expect(entryLink(entry("session_reminder_a", { ...reminder, link: "https://meet.google.com/abc-defg-hij" }))).toBe(
      "/sessions/s1",
    );
    expect(entryLink(entry("session_reminder_b", reminder))).toBe("/j/k7m2-p9xd");
  });
});
