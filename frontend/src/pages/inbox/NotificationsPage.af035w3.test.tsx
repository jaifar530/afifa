// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-035 phase W3, item 2: the in-app notices B2 and B3 write, with their real
// payloads (`google/meet_life.rs`, `attendance/meet.rs`): a room replaced or
// made for a new أميرة, and the three Meet attendance notices with «مراجعة».

import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../i18n";
import { useAuthStore } from "../../stores/authStore";
import type { User } from "../../types";
import { entryActions, entryLink, type InboxEntry } from "../../data/inbox";

let items: InboxEntry[] = [];
const get = vi.fn(async (url: string) => {
  if (url === "me/notifications") return { data: { items, unread: items.length } };
  if (url === "me/notifications/unread") return { data: { unread: items.length } };
  throw new Error(`unexpected ${url}`);
});
const post = vi.fn(async (url: string) => {
  void url;
  return { data: { unread: 0 } };
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: (url: string) => post(url) },
  userFacingApiError: () => "generic error",
}));

import { NotificationsPage } from "./NotificationsPage";

function entry(kind: string, payload: Record<string, unknown>, id = kind): InboxEntry {
  return { id, kind, payload, created_at: "2026-12-14T10:00:00Z", read_at: null };
}

// B2: `replace_lost` (a حلقة's check found the room gone) and `after_teacher_changed`.
const lost = {
  room_id: "r1",
  room_name: "سلسلة الفجر",
  session_id: "s1",
  scheduled_at: "2026-12-15T12:00:00Z",
  timezone: "Asia/Muscat",
  scope: "room",
  reason: "not_found",
  made: true,
};
const teacherChanged = {
  room_id: "r1",
  room_name: "سلسلة الفجر",
  session_id: null,
  scheduled_at: null,
  timezone: "Asia/Muscat",
  scope: "room",
  reason: "teacher_changed",
};

function signIn(permissions: string[]) {
  useAuthStore.setState({
    user: { id: "t1", name: "Amal", role: "teacher", permissions, timezone: "Asia/Muscat" } as User,
  });
}

function renderList() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/notifications"]}>
        <Routes>
          <Route path="/notifications" element={<NotificationsPage />} />
          <Route path="/sessions/:id/attendance" element={<p>sheet page</p>} />
          <Route path="/sessions/:id" element={<p>session page</p>} />
          <Route path="/rooms/:id" element={<p>series page</p>} />
          <Route path="/profile" element={<p>profile page</p>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  signIn(["room_edit", "meet_connect"]);
  post.mockClear();
});

describe("W3: meet_space_replaced (B2)", () => {
  it("a lost room: Afifa made a new one, the Afifa link is unchanged; opens the series", async () => {
    items = [entry("meet_space_replaced", lost)];
    const { container } = renderList();
    const row = await screen.findByTestId("inbox-entry-meet_space_replaced");
    expect(row).toHaveTextContent("لم يعد Google يجد غرفة Meet لسلسلة «سلسلة الفجر»، فأنشأت عفيفة غرفة جديدة. رابط عفيفة لم يتغيّر");
    expect(container.innerHTML).not.toContain("meet.google.com");
    expect(screen.queryByTestId("inbox-actions-meet_space_replaced")).toBeNull();
    fireEvent.click(row);
    expect(await screen.findByText("series page")).toBeInTheDocument();
  });

  it("no permission has its own words; any other reason reads as lost", async () => {
    items = [
      entry("meet_space_replaced", { ...lost, reason: "no_permission" }, "a"),
      entry("meet_space_replaced", { ...lost, reason: "something_else" }, "b"),
    ];
    renderList();
    expect(await screen.findByTestId("inbox-entry-a")).toHaveTextContent("لم يعد Google يسمح لعفيفة بغرفة Meet");
    expect(screen.getByTestId("inbox-entry-b")).toHaveTextContent("لم يعد Google يجد غرفة Meet");
  });

  it("a room made for one حلقة names its time and opens that حلقة", async () => {
    items = [entry("meet_space_replaced", { ...lost, scope: "session" })];
    renderList();
    const row = await screen.findByTestId("inbox-entry-meet_space_replaced");
    expect(row).toHaveTextContent("لحلقة");
    fireEvent.click(row);
    expect(await screen.findByText("session page")).toBeInTheDocument();
  });

  it("a new أميرة with her room made: opens the series", async () => {
    items = [entry("meet_space_replaced", { ...teacherChanged, made: true })];
    renderList();
    const row = await screen.findByTestId("inbox-entry-meet_space_replaced");
    expect(row).toHaveTextContent("أصبحتِ أميرة سلسلة «سلسلة الفجر»، وأنشأت عفيفة لها غرفة Meet في حسابكِ على Google");
    fireEvent.click(row);
    expect(await screen.findByText("series page")).toBeInTheDocument();
  });

  it("a new أميرة with no room made: she must connect (opens her profile), «طريقة الحلقة» beside it", async () => {
    items = [entry("meet_space_replaced", { ...teacherChanged, made: false })];
    renderList();
    const row = await screen.findByTestId("inbox-entry-meet_space_replaced");
    expect(row).toHaveTextContent("اربطي Google من ملفكِ");
    const series = screen.getByTestId("inbox-action-series-meet_space_replaced");
    expect(series).toHaveTextContent("طريقة الحلقة");
    expect(entryLink(items[0])).toBe("/profile");
    fireEvent.click(row);
    expect(await screen.findByText("profile page")).toBeInTheDocument();
  });
});

describe("W3: Meet attendance notices (B3)", () => {
  it("auto-confirmed: the counts, «مراجعة» to the sheet (marks it read)", async () => {
    items = [entry("meet_attendance_auto_confirmed", { session_id: "s9", room_id: "r1", present: 12, absent: 3 })];
    renderList();
    const row = await screen.findByTestId("inbox-entry-meet_attendance_auto_confirmed");
    expect(row).toHaveTextContent("اعتُمد حضور حلقة اليوم تلقائيًا. الحاضرات: 12، الغائبات: 3.");
    const review = screen.getByTestId("inbox-action-review-meet_attendance_auto_confirmed");
    expect(review).toHaveTextContent("مراجعة");
    // «مراجعة» is a sibling of the entry's button, never inside it.
    expect(within(row).queryByRole("button")).toBeNull();
    fireEvent.click(review);
    expect(await screen.findByText("sheet page")).toBeInTheDocument();
    expect(post).toHaveBeenCalledWith("me/notifications/meet_attendance_auto_confirmed/read");
  });

  it("students left: the count from `left`; opens the sheet", async () => {
    items = [entry("meet_attendance_left", { session_id: "s9", room_id: "r1", left: 3 })];
    renderList();
    const row = await screen.findByTestId("inbox-entry-meet_attendance_left");
    expect(row).toHaveTextContent("بقيت 3 طالبات يحتجن قراركِ في حضور حلقة اليوم.");
    expect(screen.getByTestId("inbox-action-review-meet_attendance_left")).toBeInTheDocument();
    fireEvent.click(row);
    expect(await screen.findByText("sheet page")).toBeInTheDocument();
  });

  it("an unregistered participant: the plan's note, «مراجعة», and «أنشئي رابطًا جديدًا» to the series where she may change it", async () => {
    items = [entry("meet_attendance_unregistered", { session_id: "s9", room_id: "r1" })];
    const { container } = renderList();
    const row = await screen.findByTestId("inbox-entry-meet_attendance_unregistered");
    expect(row).toHaveTextContent("دخلت حلقتكِ مشاركة غير مسجّلة. إن لم تعرفيها فأنشئي رابطًا جديدًا.");
    expect(container.innerHTML).not.toContain("meet.google.com");
    const newLink = screen.getByTestId("inbox-action-new-link-meet_attendance_unregistered");
    expect(newLink).toHaveTextContent("أنشئي رابطًا جديدًا");
    fireEvent.click(newLink);
    // The series' «طريقة الحلقة» card, where «رابط جديد» asks first; nothing is replaced from the list.
    expect(await screen.findByText("series page")).toBeInTheDocument();
    expect(post.mock.calls.map((c) => c[0])).toEqual(["me/notifications/meet_attendance_unregistered/read"]);
  });

  it("no «أنشئي رابطًا جديدًا» for someone who may not change the series", async () => {
    signIn([]);
    items = [entry("meet_attendance_unregistered", { session_id: "s9", room_id: "r1" })];
    renderList();
    await screen.findByTestId("inbox-entry-meet_attendance_unregistered");
    expect(screen.queryByTestId("inbox-action-new-link-meet_attendance_unregistered")).toBeNull();
    expect(screen.getByTestId("inbox-action-review-meet_attendance_unregistered")).toBeInTheDocument();
    expect(entryActions(items[0], false).map((a) => a.key)).toEqual(["review"]);
  });

  it("older entries without these fields still read (zeros, no crash)", async () => {
    items = [entry("meet_attendance_auto_confirmed", { session_id: "s9" })];
    renderList();
    expect(await screen.findByTestId("inbox-entry-meet_attendance_auto_confirmed")).toHaveTextContent("الحاضرات: 0، الغائبات: 0");
  });
});
