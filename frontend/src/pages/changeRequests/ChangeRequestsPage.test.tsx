// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: «طلبات التغيير» (the مشرفة, the admin) and «طلباتي» (the
// أميرة). The decider sees who asks and what, approves with an optional note
// and rejects only with one; the filter asks the server for decided ones.
// The أميرة sees each state, the decision and its note, and withdraws a
// pending one.
//
// Fix pass 2: a series move is previewed before «موافقة» (finding 5);
// «موافقة» is hidden when approving is not possible now (findings 4, 7); a
// مشرفة whose organising is off sees the list read-only (finding 4); an
// expired request says so (finding 7).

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
    can_approve: true,
    can_withdraw: false,
    ...over,
  };
}

let preview: Record<string, unknown> = {};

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
  if (url.endsWith("/preview")) return { data: preview };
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
    preview = {
      request_id: "q2",
      scope: "series",
      kind: "time",
      timezone: "Asia/Muscat",
      moves: [
        { session_id: "s7", sequence_no: 1, title: null, at: "2027-02-14T16:00:00Z", to: "2027-02-15T14:00:00Z", reason: null },
      ],
      unchanged: [
        { session_id: "s8", sequence_no: 4, title: null, at: "2027-03-07T16:00:00Z", to: null, reason: "in_break" },
      ],
      cancels: [],
      refusal: null,
    };
    get.mockClear();
    post.mockClear();
    useAuthStore.setState({
      user: { id: "s1", name: "Sup", role: "supervisor", permissions: ["change_request_decide", "supervision_manage"] } as User,
    });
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

  it("f05: previews a series move (what moves, what stays and why) before «موافقة»", async () => {
    renderWith(<ChangeRequestsPage />);
    const series = (await screen.findAllByTestId("change-request"))[1];
    const box = await within(series).findByTestId("series-preview");
    expect(get).toHaveBeenCalledWith("change-requests/q2/preview", expect.anything());
    expect(within(box).getByText("changeRequests.preview.moves 1")).toBeInTheDocument();
    expect(within(box).getByTestId("preview-moves")).toHaveTextContent("changeRequests.preview.moveLine");
    expect(within(box).getByTestId("preview-kept")).toHaveTextContent("changeRequests.preview.reason.in_break");
    // The one-time request needs no preview.
    expect(within(screen.getAllByTestId("change-request")[0]).queryByTestId("series-preview")).toBeNull();
    const approve = within(series).getByRole("button", { name: "changeRequests.approve" });
    await waitFor(() => expect(approve).toBeEnabled());
    fireEvent.click(approve);
    await waitFor(() => expect(post).toHaveBeenCalledWith("change-requests/q2/approve", { note: undefined }));
  });

  it("f03: a preview that would be refused keeps «موافقة» disabled and says why", async () => {
    preview = { ...preview, refusal: "proposed_collides" };
    renderWith(<ChangeRequestsPage />);
    const series = (await screen.findAllByTestId("change-request"))[1];
    expect(await within(series).findByTestId("preview-refusal")).toHaveTextContent(
      "changeRequests.errors.proposed_collides",
    );
    expect(within(series).getByRole("button", { name: "changeRequests.approve" })).toBeDisabled();
    expect(within(series).getByRole("button", { name: "changeRequests.reject" })).toBeEnabled();
  });

  it("AF-046 phase R: a preview refused for the أميرة's hour says so and keeps «موافقة» disabled", async () => {
    preview = { ...preview, refusal: "teacher_time_clash" };
    renderWith(<ChangeRequestsPage />);
    const series = (await screen.findAllByTestId("change-request"))[1];
    expect(await within(series).findByTestId("preview-refusal")).toHaveTextContent(
      "changeRequests.errors.teacher_time_clash",
    );
    expect(within(series).getByRole("button", { name: "changeRequests.approve" })).toBeDisabled();
  });

  it("f07/f04: without can_approve only «رفض» shows, with the reason", async () => {
    toDecide = [request({ can_approve: false })];
    renderWith(<ChangeRequestsPage />);
    const item = await screen.findByTestId("change-request");
    expect(within(item).queryByRole("button", { name: "changeRequests.approve" })).toBeNull();
    expect(within(item).getByTestId("approve-closed")).toHaveTextContent("changeRequests.approveClosed");
    fireEvent.change(within(item).getByLabelText("changeRequests.note"), { target: { value: "انتهى المقرر" } });
    fireEvent.click(within(item).getByRole("button", { name: "changeRequests.reject" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("change-requests/q1/reject", { note: "انتهى المقرر" }));
  });

  it("f04: a مشرفة whose organising is off reads the list, decided by the administration", async () => {
    useAuthStore.setState({ user: { id: "s1", name: "Sup", role: "supervisor", permissions: ["change_request_decide"] } as User });
    toDecide = [request({ can_decide: false, can_approve: false, decider: "admins" })];
    renderWith(<ChangeRequestsPage />);
    expect(await screen.findByTestId("decide-read-only")).toHaveTextContent("changeRequests.supervisorReadOnly");
    const item = await screen.findByTestId("change-request");
    expect(within(item).queryByRole("button")).toBeNull();
    expect(item).toHaveTextContent("changeRequests.decidedByAdmins");
  });

  it("f04: the admin sees no read-only note", async () => {
    useAuthStore.setState({ user: { id: "a1", name: "Admin", role: "admin", permissions: ["change_request_decide"] } as User });
    renderWith(<ChangeRequestsPage />);
    await screen.findByTestId("requests-to-decide");
    expect(screen.queryByTestId("decide-read-only")).toBeNull();
  });
});

describe("MyChangeRequestsPage (the أميرة)", () => {
  beforeEach(() => {
    mine = [
      request({ can_decide: false, can_withdraw: true }),
      request({ id: "q4", status: "rejected", can_decide: false, decided_by_name: "Sup", decided_at: "2027-02-10T08:00:00Z", decision_note: "الموعد مزدحم" }),
      request({ id: "q5", status: "withdrawn", can_decide: false }),
      request({ id: "q7", status: "expired", can_decide: false, decided_at: "2027-02-15T08:00:00Z" }),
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
      "changeRequests.status.expired",
      "changeRequests.status.approved",
    ]);
    // Fix pass 2 (finding 7): an expired request says why, with no button.
    expect(within(items[3]).getByTestId("request-expired")).toHaveTextContent("changeRequests.expiredNote");
    expect(within(items[3]).queryByRole("button")).toBeNull();
    expect(items[1]).toHaveTextContent("الموعد مزدحم");
    expect(items[4]).toHaveTextContent("changeRequests.moved 9");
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
