// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: «طلبات التغيير» (the مشرفة, the admin) and «طلباتي» (the
// أميرة). The decider sees who asks and what, approves with an optional note
// and rejects only with one; the filter asks the server for decided ones.
// The أميرة sees each state, the decision and its note, and withdraws a
// pending one.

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
    course_id: "c1",
    session_id: "s1",
    sequence_no: 2,
    session_title: null,
    session_at: "2027-02-14T16:00:00Z",
    session_status: "scheduled",
    scope: "one",
    kind: "time",
    proposed_date: "2027-02-16",
    proposed_weekday: null,
    proposed_start_minute: 1140,
    proposed_at: "2027-02-16T15:00:00Z",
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
    can_decide: true,
    can_withdraw: false,
    ...over,
  };
}

let toDecide: ReturnType<typeof request>[] = [];
let mine: ReturnType<typeof request>[] = [];

const get = vi.fn<(url: string, opts?: { params?: { status?: string } }) => Promise<unknown>>(async (url, opts) => {
  if (url === "change-requests") {
    const status = opts?.params?.status;
    const list =
      status === "pending"
        ? toDecide.filter((r) => r.status === "pending")
        : status === "decided"
          ? toDecide.filter((r) => r.status === "approved" || r.status === "rejected")
          : toDecide;
    return { data: list };
  }
  if (url === "me/change-requests") return { data: mine };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn<(url: string, body?: unknown) => Promise<unknown>>(async (url) => {
  if (url.startsWith("change-requests/")) return { data: request({ status: "approved" }) };
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: { params?: { status?: string } }) => get(url, opts),
    post: (url: string, body?: unknown) => post(url, body),
  },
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

function renderWith(node: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>{node}</MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("ChangeRequestsPage (deciders)", () => {
  beforeEach(() => {
    toDecide = [
      request({}),
      request({
        id: "q2",
        teacher_name: "Huda",
        scope: "series",
        session_id: null,
        sequence_no: null,
        original_weekday: 6,
        original_start_minute: 1200,
        proposed_weekday: 0,
        proposed_start_minute: 1080,
        decider: "admins",
        supervisor_name: null,
      }),
      request({ id: "q3", status: "approved", decided_by_name: "Sup", decided_at: "2027-02-10T08:00:00Z", decision_note: "تمام" }),
    ];
    get.mockClear();
    post.mockClear();
    useAuthStore.setState({ user: { id: "s1", name: "Sup", role: "supervisor", permissions: ["change_request_decide"] } as User });
  });

  it("lists the pending requests with who asks and what", async () => {
    renderWith(<ChangeRequestsPage />);
    const list = await screen.findByTestId("requests-to-decide");
    const items = within(list).getAllByTestId("change-request");
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveTextContent("changeRequests.fromTeacher Amal");
    expect(within(items[0]).getByTestId("request-what")).toHaveTextContent("changeRequests.what.time");
    expect(within(items[0]).getByRole("link")).toHaveAttribute("href", "/sessions/s1");
    expect(items[1]).toHaveTextContent("changeRequests.wholeSeries");
    expect(within(items[1]).getByTestId("request-what")).toHaveTextContent(
      "changeRequests.what.series courses.weekdays.sun 20:00 | courses.weekdays.mon 18:00",
    );
    expect(items[1]).toHaveTextContent("changeRequests.decidedByAdmins");
    expect(get).toHaveBeenCalledWith("change-requests", expect.objectContaining({ params: { status: "pending" } }));
  });

  it("approves with an optional note and rejects only with one", async () => {
    renderWith(<ChangeRequestsPage />);
    const first = (await screen.findAllByTestId("change-request"))[0];
    fireEvent.click(within(first).getByRole("button", { name: "changeRequests.approve" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("change-requests/q1/approve", { note: undefined }));

    post.mockClear();
    const second = screen.getAllByTestId("change-request")[1];
    fireEvent.click(within(second).getByRole("button", { name: "changeRequests.reject" }));
    expect(within(second).getByRole("alert")).toHaveTextContent("changeRequests.errors.note_required");
    expect(post).not.toHaveBeenCalled();
    fireEvent.change(within(second).getByLabelText("changeRequests.note"), { target: { value: "لا يناسب الطالبات" } });
    fireEvent.click(within(second).getByRole("button", { name: "changeRequests.reject" }));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("change-requests/q2/reject", { note: "لا يناسب الطالبات" }),
    );
  });

  it("shows the decided ones with the decision and no buttons", async () => {
    renderWith(<ChangeRequestsPage />);
    await screen.findByTestId("requests-to-decide");
    fireEvent.click(screen.getByRole("tab", { name: "changeRequests.filter.decided" }));
    await waitFor(() =>
      expect(get).toHaveBeenCalledWith("change-requests", expect.objectContaining({ params: { status: "decided" } })),
    );
    const item = await screen.findByTestId("request-decision");
    expect(item).toHaveTextContent("changeRequests.decidedBy Sup");
    expect(item).toHaveTextContent("تمام");
    expect(screen.queryByRole("button", { name: "changeRequests.approve" })).toBeNull();
  });

  it("says so when nothing waits", async () => {
    toDecide = [];
    renderWith(<ChangeRequestsPage />);
    expect(await screen.findByText("changeRequests.emptyPending")).toBeInTheDocument();
  });
});

describe("MyChangeRequestsPage (the أميرة)", () => {
  beforeEach(() => {
    mine = [
      request({ can_decide: false, can_withdraw: true }),
      request({ id: "q4", status: "rejected", can_decide: false, decided_by_name: "Sup", decided_at: "2027-02-10T08:00:00Z", decision_note: "الموعد مزدحم" }),
      request({ id: "q5", status: "withdrawn", can_decide: false }),
      request({
        id: "q6",
        status: "approved",
        scope: "series",
        session_id: null,
        original_weekday: 6,
        original_start_minute: 1200,
        proposed_weekday: 0,
        proposed_start_minute: 1080,
        applied_count: 9,
        can_decide: false,
        decided_by_name: "Sup",
        decided_at: "2027-02-10T08:00:00Z",
      }),
    ];
    get.mockClear();
    post.mockClear();
    useAuthStore.setState({ user: { id: "t1", name: "Amal", role: "teacher", permissions: ["change_request_create"] } as User });
  });

  it("lists every state with the decision, and withdraws a pending one", async () => {
    renderWith(<MyChangeRequestsPage />);
    const list = await screen.findByTestId("my-requests");
    const items = within(list).getAllByTestId("change-request");
    expect(items.map((i) => within(i).getByTestId("request-status").textContent)).toEqual([
      "changeRequests.status.pending",
      "changeRequests.status.rejected",
      "changeRequests.status.withdrawn",
      "changeRequests.status.approved",
    ]);
    expect(items[1]).toHaveTextContent("الموعد مزدحم");
    expect(items[3]).toHaveTextContent("changeRequests.moved 9");
    expect(within(items[1]).queryByRole("button")).toBeNull();
    expect(items[0]).not.toHaveTextContent("changeRequests.fromTeacher");

    fireEvent.click(within(items[0]).getByRole("button", { name: "changeRequests.withdraw" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("change-requests/q1/withdraw", {}));
  });

  it("explains where requests start when she has none", async () => {
    mine = [];
    renderWith(<MyChangeRequestsPage />);
    expect(await screen.findByText("changeRequests.emptyMine")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "courses.mySeries.title" })).toHaveAttribute("href", "/my-series");
  });
});
