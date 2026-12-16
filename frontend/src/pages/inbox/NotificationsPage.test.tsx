// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: the bell with the unread count, and «الإشعارات».

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { InboxEntry } from "../../data/inbox";

let items: InboxEntry[] = [];
let unread = 0;
const get = vi.fn(async (url: string) => {
  if (url === "me/notifications") return { data: { items, unread } };
  if (url === "me/notifications/unread") return { data: { unread } };
  throw new Error(`unexpected ${url}`);
});
const post = vi.fn<(url: string) => Promise<{ data: { unread: number } }>>(async () => ({ data: { unread: 0 } }));
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: (url: string) => post(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key} ${Object.values(opts).join(" | ")}` : key,
    i18n: { language: "ar" },
  }),
}));

import { NotificationsPage } from "./NotificationsPage";
import { NotificationBell } from "../../components/inbox/NotificationBell";

const session = {
  session_id: "s1",
  room_id: "r1",
  room_name: "Series A",
  title: null,
  sequence_no: 4,
  scheduled_at: "2030-02-02T14:00:00Z",
  timezone: "Asia/Muscat",
  teacher_id: "t1",
  teacher_name: "T1",
};

function renderAt(path: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>
        <NotificationBell />
        <Routes>
          <Route path="/notifications" element={<NotificationsPage />} />
          <Route path="/sessions/:id/attendance" element={<p>sheet page</p>} />
          <Route path="/series/:id/titles" element={<p>titles page</p>} />
          <Route path="/change-requests" element={<p>requests to decide</p>} />
          <Route path="/my-change-requests" element={<p>my requests</p>} />
          <Route path="/rooms/:id" element={<p>room page</p>} />
          <Route path="/certificates" element={<p>certificates page</p>} />
          <Route path="/" element={<p>home</p>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("in-app notifications", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
    items = [
      { id: "n1", kind: "attendance_notice", payload: session, created_at: new Date().toISOString(), read_at: null },
      {
        id: "n2",
        kind: "title_reminder",
        payload: { date: "2030-02-01", sessions: [{ ...session, days_left: 2 }] },
        created_at: new Date().toISOString(),
        read_at: "2030-02-01T06:00:00Z",
      },
    ];
    unread = 1;
  });

  it("shows the unread count on the bell", async () => {
    renderAt("/");
    expect(await screen.findByTestId("notification-bell-count")).toHaveTextContent("1");
    expect(screen.getByTestId("notification-bell")).toHaveAttribute("href", "/notifications");
  });

  it("hides the count when everything is read", async () => {
    unread = 0;
    renderAt("/");
    await waitFor(() => expect(get).toHaveBeenCalledWith("me/notifications/unread"));
    expect(screen.queryByTestId("notification-bell-count")).toBeNull();
  });

  it("lists the entries, marks one read when opened and goes to its sheet", async () => {
    renderAt("/notifications");
    const notice = await screen.findByTestId("inbox-entry-n1");
    expect(notice).toHaveAttribute("data-unread", "true");
    expect(notice).toHaveTextContent("inbox.kinds.attendance_notice T1");
    expect(screen.getByTestId("inbox-entry-n2")).toHaveTextContent("inbox.kinds.title_reminder 1");
    expect(screen.getByTestId("inbox-entry-n2")).not.toHaveAttribute("data-unread");
    fireEvent.click(notice);
    await waitFor(() => expect(post).toHaveBeenCalledWith("me/notifications/n1/read"));
    expect(await screen.findByText("sheet page")).toBeInTheDocument();
  });

  it("marks everything read", async () => {
    renderAt("/notifications");
    fireEvent.click(await screen.findByRole("button", { name: "inbox.markAllRead" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("me/notifications/read-all"));
  });

  it("sends a title reminder of one series to its titles page", async () => {
    renderAt("/notifications");
    fireEvent.click(await screen.findByTestId("inbox-entry-n2"));
    expect(await screen.findByText("titles page")).toBeInTheDocument();
    expect(post).not.toHaveBeenCalled();
  });

  // AF-024 phase E: a new request for its deciders, the decision for her.
  it("says who asks for what, and leads to the requests lists", async () => {
    const request = {
      request_id: "q1",
      room_id: "r1",
      room_name: "Series A",
      session_id: "s1",
      sequence_no: 4,
      title: null,
      teacher_name: "T1",
      timezone: "Asia/Muscat",
      original_at: "2030-02-02T14:00:00Z",
    };
    items = [
      { id: "n3", kind: "change_request", payload: { ...request, scope: "one", kind: "cancel", status: "pending" }, created_at: new Date().toISOString(), read_at: null },
      { id: "n4", kind: "change_request_decided", payload: { ...request, scope: "one", kind: "time", status: "rejected" }, created_at: new Date().toISOString(), read_at: null },
      { id: "n5", kind: "change_request", payload: { ...request, session_id: null, scope: "series", kind: "time", status: "pending" }, created_at: new Date().toISOString(), read_at: null },
    ];
    renderAt("/notifications");
    const asked = await screen.findByTestId("inbox-entry-n3");
    expect(asked).toHaveTextContent("inbox.kinds.change_request_cancel T1");
    expect(asked).toHaveTextContent("courses.sessionN 4");
    expect(screen.getByTestId("inbox-entry-n4")).toHaveTextContent("inbox.kinds.change_request_rejected");
    expect(screen.getByTestId("inbox-entry-n5")).toHaveTextContent("inbox.kinds.change_request_series T1");
    expect(screen.getByTestId("inbox-entry-n5")).not.toHaveTextContent("courses.sessionN");
    fireEvent.click(asked);
    expect(await screen.findByText("requests to decide")).toBeInTheDocument();
  });

  it("sends a decision to her own list", async () => {
    items = [
      {
        id: "n4",
        kind: "change_request_decided",
        payload: { request_id: "q1", room_name: "Series A", scope: "one", kind: "time", status: "approved", sequence_no: 4, title: null },
        created_at: new Date().toISOString(),
        read_at: null,
      },
    ];
    renderAt("/notifications");
    const decided = await screen.findByTestId("inbox-entry-n4");
    expect(decided).toHaveTextContent("inbox.kinds.change_request_approved");
    fireEvent.click(decided);
    expect(await screen.findByText("my requests")).toBeInTheDocument();
  });

  // Fix pass 2 (finding 7): a request nobody could act on any more expired.
  it("f07 says a request expired and leads to her list", async () => {
    items = [
      {
        id: "n6",
        kind: "change_request_decided",
        payload: { request_id: "q1", room_name: "Series A", scope: "one", kind: "cancel", status: "expired", sequence_no: 4, title: null },
        created_at: new Date().toISOString(),
        read_at: null,
      },
    ];
    renderAt("/notifications");
    const expired = await screen.findByTestId("inbox-entry-n6");
    expect(expired).toHaveTextContent("inbox.kinds.change_request_expired");
    expect(expired).not.toHaveTextContent("inbox.kinds.change_request_rejected");
    fireEvent.click(expired);
    expect(await screen.findByText("my requests")).toBeInTheDocument();
  });

  // Fix pass 1 (finding 2): the seat and place mails are throttled, so the
  // in-app entry carries every change and leads to the series.
  it("f02 shows a seat change and the latest place, and opens the series", async () => {
    items = [
      {
        id: "n3",
        kind: "series_seat",
        payload: { room_id: "r9", room_name: "Series B", teacher_name: "T2", change: "switched", left_room_name: "Series A" },
        created_at: new Date().toISOString(),
        read_at: null,
      },
      {
        id: "n4",
        kind: "place_changed",
        payload: {
          room_id: "r9",
          room_name: "Series B",
          place_name: "Hall 2",
          timezone: "Asia/Muscat",
          scope: "one",
          title: null,
          sequence_no: 3,
          scheduled_at: "2030-02-02T14:00:00Z",
        },
        created_at: new Date().toISOString(),
        read_at: "2030-02-01T06:00:00Z",
      },
    ];
    renderAt("/notifications");
    const seat = await screen.findByTestId("inbox-entry-n3");
    expect(seat).toHaveTextContent("inbox.kinds.series_seat_switched Series B");
    expect(seat).toHaveTextContent("T2");
    const place = screen.getByTestId("inbox-entry-n4");
    expect(place).toHaveTextContent("inbox.kinds.place_changed_one Series B | Hall 2");
    expect(place).toHaveTextContent("courses.sessionN 3");
    fireEvent.click(seat);
    await waitFor(() => expect(post).toHaveBeenCalledWith("me/notifications/n3/read"));
    expect(await screen.findByText("room page")).toBeInTheDocument();
  });
  // AF-047: a certificate handed over to her: its title, and «شهاداتي».
  it("says a certificate was handed over and opens «شهاداتي»", async () => {
    items = [
      {
        id: "n5",
        kind: "certificate_released",
        payload: { certificate_id: "c1", kind: "completion", template_name: "شهادة إتمام" },
        created_at: new Date().toISOString(),
        read_at: null,
      },
      {
        id: "n6",
        kind: "certificate_released",
        payload: { certificate_id: "c2", kind: "attendance", template_name: null },
        created_at: new Date().toISOString(),
        read_at: "2030-02-01T06:00:00Z",
      },
    ];
    renderAt("/notifications");
    const entry = await screen.findByTestId("inbox-entry-n5");
    expect(entry).toHaveTextContent("inbox.kinds.certificate_released شهادة إتمام");
    // Without a template name, the kind's label.
    expect(screen.getByTestId("inbox-entry-n6")).toHaveTextContent("inbox.kinds.certificate_released certificates.kinds.attendance");
    fireEvent.click(entry);
    await waitFor(() => expect(post).toHaveBeenCalledWith("me/notifications/n5/read"));
    expect(await screen.findByText("certificates page")).toBeInTheDocument();
  });
});
