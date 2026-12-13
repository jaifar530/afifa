// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E on the series card: before the lock the أميرة changes her
// series' day, time and length in «أضيفي حلقاتك»; after it, with the admin's
// switch on, she asks her مشرفة to move the whole series (and sees her
// pending request with «سحب الطلب»); with the switch off there is no button.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { Series } from "../../data/courses";

const base: Series = {
  id: "r1",
  name: "حلقة الأحد 20:00",
  teacher_id: "t1",
  teacher_name: "Amal",
  course_id: "c1",
  delivery_mode: "online",
  institution_code: "X",
  institution_name: "X",
  place_id: null,
  place_name: null,
  series_state: "confirmed",
  weekday: 6,
  start_minute: 1200,
  duration_minutes: 60,
  max_students: 15,
  timezone: "Asia/Muscat",
  enrolled_count: 3,
  pending_count: 0,
  sessions_count: 12,
  untitled_count: 12,
  first_session_at: null,
  last_session_at: null,
  can_edit: true,
  can_delete: false,
  can_confirm: false,
  can_edit_capacity: false,
  can_change_place: false,
  can_edit_titles: true,
};

let mine: unknown[] = [];
const get = vi.fn<(url: string, opts?: unknown) => Promise<unknown>>(async (url) => {
  if (url === "me/change-requests") return { data: mine };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn<(url: string, body?: unknown) => Promise<unknown>>(async (url) => {
  if (url === "series/r1/change-requests") return { data: {} };
  if (url === "change-requests/q9/withdraw") return { data: {} };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const put = vi.fn<(url: string, body?: unknown) => Promise<unknown>>(async () => ({ data: base }));
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    post: (url: string, body?: unknown) => post(url, body),
    put: (url: string, body?: unknown) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { SeriesCard } from "./SeriesCard";

function renderCard(series: Series) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <ul>
          <SeriesCard series={series} />
        </ul>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

function teacher(permissions: string[]) {
  useAuthStore.setState({ user: { id: "t1", name: "Amal", role: "teacher", permissions } as User });
}

describe("SeriesCard (phase E)", () => {
  beforeEach(() => {
    mine = [];
    get.mockClear();
    post.mockClear();
    put.mockClear();
    teacher(["series_manage", "change_request_create"]);
  });

  it("changes the day, time and length before the lock", async () => {
    renderCard(base);
    fireEvent.click(screen.getByRole("button", { name: "courses.series.editSlot" }));
    const form = screen.getByTestId("series-slot-form");
    fireEvent.change(within(form).getByLabelText("courses.series.weekday"), { target: { value: "0" } });
    fireEvent.change(within(form).getByLabelText("courses.series.time"), { target: { value: "18:30" } });
    fireEvent.change(within(form).getByLabelText("courses.series.duration"), { target: { value: "45" } });
    fireEvent.click(within(form).getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("series/r1", { weekday: 0, start_minute: 1110, duration_minutes: 45 }),
    );
    // No series-wide request while she may still change it herself.
    expect(screen.queryByRole("button", { name: "changeRequests.askSeries" })).toBeNull();
  });

  it("refuses a length out of range without asking the server", () => {
    renderCard(base);
    fireEvent.click(screen.getByRole("button", { name: "courses.series.editSlot" }));
    const form = screen.getByTestId("series-slot-form");
    fireEvent.change(within(form).getByLabelText("courses.series.duration"), { target: { value: "5" } });
    fireEvent.submit(form);
    expect(screen.getByRole("alert")).toHaveTextContent("courses.errors.invalid_slot");
    expect(put).not.toHaveBeenCalled();
  });

  it("after the lock, with the switch on, asks to move the whole series", async () => {
    teacher(["series_manage", "change_request_create", "change_request_series"]);
    renderCard({ ...base, can_edit: false });
    expect(screen.queryByRole("button", { name: "courses.series.editSlot" })).toBeNull();
    fireEvent.click(await screen.findByRole("button", { name: "changeRequests.askSeries" }));
    const form = screen.getByTestId("series-change-form");
    fireEvent.change(within(form).getByLabelText("courses.series.weekday"), { target: { value: "1" } });
    fireEvent.change(within(form).getByLabelText("courses.series.time"), { target: { value: "17:00" } });
    fireEvent.change(within(form).getByLabelText("changeRequests.reason"), { target: { value: "تغيّر جدول الجامعة" } });
    fireEvent.click(within(form).getByRole("button", { name: "changeRequests.send" }));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("series/r1/change-requests", {
        proposed_weekday: 1,
        proposed_start_minute: 1020,
        reason: "تغيّر جدول الجامعة",
      }),
    );
  });

  it("shows her pending series request with «سحب الطلب»", async () => {
    teacher(["series_manage", "change_request_create", "change_request_series"]);
    mine = [
      {
        id: "q9",
        room_id: "r1",
        room_name: base.name,
        teacher_id: "t1",
        teacher_name: "Amal",
        timezone: "Asia/Muscat",
        course_id: "c1",
        session_id: null,
        sequence_no: null,
        session_title: null,
        session_at: null,
        session_status: null,
        scope: "series",
        kind: "time",
        proposed_date: null,
        proposed_weekday: 1,
        proposed_start_minute: 1020,
        proposed_at: null,
        original_at: null,
        original_weekday: 6,
        original_start_minute: 1200,
        reason: "تغيّر جدول الجامعة",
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
      },
    ];
    renderCard({ ...base, can_edit: false });
    const summary = await screen.findByTestId("change-request");
    expect(summary).toHaveTextContent("changeRequests.what.series courses.weekdays.sun 20:00 | courses.weekdays.tue 17:00");
    fireEvent.click(within(summary).getByRole("button", { name: "changeRequests.withdraw" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("change-requests/q9/withdraw", {}));
  });

  it("with the switch off (the default) there is no series-wide request", () => {
    renderCard({ ...base, can_edit: false });
    expect(screen.queryByTestId("series-change-request")).toBeNull();
    expect(get).not.toHaveBeenCalled();
  });
});
