// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: «طلب تغيير» on her own حلقة. She asks for another date and
// time (filled in from the حلقة, in the course zone) or a cancellation, with a
// reason; a refusal shows its message; a pending request is shown with
// «سحب الطلب»; nobody else sees the card, nor she on a past حلقة.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { AxiosError, AxiosHeaders } from "axios";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

function refusal(status: number, code: string) {
  return new AxiosError("x", "ERR", undefined, undefined, {
    status,
    statusText: "",
    headers: {},
    config: { headers: new AxiosHeaders() },
    data: { error: code, code },
  });
}

const NOW = new Date("2027-02-10T08:00:00Z");
// Sunday 14 Feb 2027, 20:00 in Muscat.
const session = {
  id: "s1",
  teacher_id: "t1",
  course_id: "c1",
  status: "scheduled",
  scheduled_at: "2027-02-14T16:00:00Z",
  room_timezone: "Asia/Muscat",
};

const pendingRequest = {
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
  can_decide: false,
  can_withdraw: true,
};

let mine: (typeof pendingRequest)[] = [];
let askResult: () => Promise<unknown> = async () => ({ data: pendingRequest });

const get = vi.fn<(url: string, opts?: unknown) => Promise<unknown>>(async (url) => {
  if (url === "me/change-requests") return { data: mine };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn<(url: string, body?: unknown) => Promise<unknown>>(async (url) => {
  if (url === "sessions/s1/change-requests") return askResult();
  if (url === "change-requests/q1/withdraw") return { data: { ...pendingRequest, status: "withdrawn" } };
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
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

import { SessionChangeRequestCard } from "./SessionChangeRequestCard";

function renderCard(s = session) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <SessionChangeRequestCard session={s} now={NOW} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const teacher = { id: "t1", name: "Amal", role: "teacher", permissions: ["change_request_create"] } as User;

describe("SessionChangeRequestCard", () => {
  beforeEach(() => {
    mine = [];
    askResult = async () => ({ data: pendingRequest });
    get.mockClear();
    post.mockClear();
    useAuthStore.setState({ user: teacher });
  });

  it("asks for another date and time, filled in from the حلقة in the course zone", async () => {
    renderCard();
    fireEvent.click(await screen.findByRole("button", { name: "changeRequests.ask" }));
    const form = screen.getByTestId("change-request-form");
    const date = within(form).getByLabelText("changeRequests.newDate") as HTMLInputElement;
    const time = within(form).getByLabelText("changeRequests.newTime") as HTMLInputElement;
    expect(date.value).toBe("2027-02-14");
    expect(time.value).toBe("20:00");
    expect(form).toHaveTextContent("changeRequests.zoneNote");

    fireEvent.change(date, { target: { value: "2027-02-16" } });
    fireEvent.change(time, { target: { value: "19:00" } });
    fireEvent.change(within(form).getByLabelText(/changeRequests.reason/), { target: { value: " سفر " } });
    fireEvent.click(within(form).getByRole("button", { name: "changeRequests.send" }));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("sessions/s1/change-requests", {
        kind: "time",
        proposed_date: "2027-02-16",
        proposed_start_minute: 1140,
        reason: "سفر",
      }),
    );
    expect(await screen.findByRole("status")).toHaveTextContent("changeRequests.sentToSupervisor");
  });

  it("asks to cancel the حلقة with a reason only", async () => {
    askResult = async () => ({ data: { ...pendingRequest, kind: "cancel", decider: "admins" } });
    renderCard();
    fireEvent.click(await screen.findByRole("button", { name: "changeRequests.ask" }));
    const form = screen.getByTestId("change-request-form");
    fireEvent.click(within(form).getByLabelText("changeRequests.kind.cancel"));
    expect(within(form).queryByLabelText("changeRequests.newDate")).toBeNull();
    expect(form).toHaveTextContent("changeRequests.cancelHint");
    fireEvent.change(within(form).getByLabelText(/changeRequests.reason/), { target: { value: "مرض" } });
    fireEvent.click(within(form).getByRole("button", { name: "changeRequests.send" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("sessions/s1/change-requests", { kind: "cancel", reason: "مرض" }));
    expect(await screen.findByRole("status")).toHaveTextContent("changeRequests.sentToAdmins");
  });

  it("needs a reason, and shows the server's refusal in words", async () => {
    askResult = () => Promise.reject(refusal(400, "proposed_in_break"));
    renderCard();
    fireEvent.click(await screen.findByRole("button", { name: "changeRequests.ask" }));
    const form = screen.getByTestId("change-request-form");
    fireEvent.submit(form);
    expect(await within(form).findByRole("alert")).toHaveTextContent("changeRequests.errors.reason_required");
    expect(post).not.toHaveBeenCalled();

    fireEvent.change(within(form).getByLabelText(/changeRequests.reason/), { target: { value: "سفر" } });
    fireEvent.click(within(form).getByRole("button", { name: "changeRequests.send" }));
    await waitFor(() =>
      expect(within(form).getByRole("alert")).toHaveTextContent("changeRequests.errors.proposed_in_break"),
    );
  });

  // Fix pass 2 (findings 1, 2, 9): the form says the new time stays in the
  // حلقة's week, and the new refusals are shown in words.
  it.each(["proposed_outside_week", "proposed_collides", "too_many_requests"])(
    "shows the %s refusal in words, with the same-week hint",
    async (codeName) => {
      askResult = () => Promise.reject(refusal(codeName === "too_many_requests" ? 429 : 400, codeName));
      renderCard();
      fireEvent.click(await screen.findByRole("button", { name: "changeRequests.ask" }));
      const form = screen.getByTestId("change-request-form");
      expect(within(form).getByTestId("same-week-hint")).toHaveTextContent("changeRequests.sameWeekHint");
      fireEvent.change(within(form).getByLabelText(/changeRequests.reason/), { target: { value: "سفر" } });
      fireEvent.click(within(form).getByRole("button", { name: "changeRequests.send" }));
      await waitFor(() =>
        expect(within(form).getByRole("alert")).toHaveTextContent(`changeRequests.errors.${codeName}`),
      );
    },
  );

  it("shows her pending request with «سحب الطلب» instead of the form", async () => {
    mine = [pendingRequest];
    renderCard();
    const summary = await screen.findByTestId("change-request");
    expect(within(summary).getByTestId("request-status")).toHaveTextContent("changeRequests.status.pending");
    expect(summary).toHaveTextContent("changeRequests.decidedBySupervisor Sup");
    expect(summary).toHaveTextContent("سفر");
    expect(screen.queryByRole("button", { name: "changeRequests.ask" })).toBeNull();
    fireEvent.click(within(summary).getByRole("button", { name: "changeRequests.withdraw" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("change-requests/q1/withdraw", {}));
  });

  it("is not shown on a past حلقة, to another أميرة, or without the right", async () => {
    const { unmount } = renderCard({ ...session, scheduled_at: "2027-02-07T16:00:00Z" });
    await waitFor(() => expect(get).toHaveBeenCalled());
    expect(screen.queryByTestId("session-change-request")).toBeNull();
    unmount();

    useAuthStore.setState({ user: { ...teacher, id: "t2" } });
    const second = renderCard();
    expect(screen.queryByTestId("session-change-request")).toBeNull();
    second.unmount();

    useAuthStore.setState({ user: { ...teacher, permissions: [] } });
    renderCard();
    expect(screen.queryByTestId("session-change-request")).toBeNull();
  });
});
