// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W2 (build notes 1.6, 1.8 W2) on the series card: the approval
// badge shows only on a series ever under approval; a returned one carries its
// note; staff with `can_approve` approve or return a pending one (a return asks
// for a note); a slot change refused for her hour names the series and the
// مقرر holding it, «سلسلتكِ» for her and «سلسلتها» for staff.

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
  enrolled_count: 0,
  pending_count: 0,
  sessions_count: 12,
  untitled_count: 0,
  first_session_at: null,
  last_session_at: null,
  can_edit: true,
  can_delete: false,
  can_confirm: false,
  can_edit_capacity: false,
  can_change_place: false,
  can_edit_titles: false,
};

const clash = {
  isAxiosError: true,
  response: {
    status: 409,
    data: { error: "teacher_time_clash", code: "teacher_time_clash", series_id: "r2", series_name: "حلقة الحج", course_id: "c2", course_name: "سورة الحج" },
  },
};

const get = vi.fn<(url: string) => Promise<unknown>>(async (url) => Promise.reject(new Error(`unexpected ${url}`)));
const limit = {
  isAxiosError: true,
  response: {
    status: 409,
    data: { error: "teacher_course_limit", code: "teacher_course_limit", limit: 1, courses: [{ id: "c2", name_ar: "سورة الحج" }] },
  },
};
const post = vi.fn<(url: string, body?: unknown) => Promise<unknown>>(async (url) =>
  url.endsWith("/confirm") ? Promise.reject(limit) : { data: base },
);
const put = vi.fn<(url: string, body?: unknown) => Promise<unknown>>(async () => Promise.reject(clash));
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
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

function as(id: string, role: User["role"]) {
  useAuthStore.setState({ user: { id, name: "x", role, permissions: ["series_manage"] } as User });
}

describe("SeriesCard (AF-046 approval)", () => {
  beforeEach(() => {
    post.mockClear();
    put.mockClear();
    as("t1", "teacher");
  });

  it("shows no approval badge on a series never under approval (today's card)", () => {
    renderCard(base);
    expect(screen.queryByTestId("approval-badge")).toBeNull();
    renderCard({ ...base, approval: null });
    expect(screen.queryByTestId("approval-badge")).toBeNull();
  });

  it("shows «بانتظار موافقة…» and her hint on a pending series of hers, without the staff buttons", () => {
    renderCard({ ...base, approval: "pending", can_approve: false });
    expect(screen.getByTestId("approval-badge")).toHaveTextContent("courses.approval.pending");
    expect(screen.getByTestId("approval-own-hint")).toHaveTextContent("courses.approval.ownPending");
    expect(screen.queryByTestId("approval-actions")).toBeNull();
  });

  it("shows «أُعيدت للتعديل» with the note, and «معتمدة»", () => {
    renderCard({ ...base, approval: "returned", approval_note: "غيّري الوقت" });
    expect(screen.getByTestId("approval-badge")).toHaveTextContent("courses.approval.returned");
    expect(screen.getByTestId("approval-note")).toHaveTextContent("غيّري الوقت");
    expect(screen.getByTestId("approval-own-hint")).toHaveTextContent("courses.approval.ownReturned");
  });

  it("tells her to ask her مشرفة when a returned series can no longer be edited (phase R)", () => {
    renderCard({ ...base, approval: "returned", approval_note: "غيّري الوقت", can_edit: false });
    expect(screen.getByTestId("approval-own-hint")).toHaveTextContent("courses.approval.ownReturnedLocked");
  });

  it("shows «معتمدة» on an approved series and nothing on a draft", () => {
    renderCard({ ...base, id: "a", approval: "approved" });
    expect(screen.getByTestId("approval-badge")).toHaveTextContent("courses.approval.approved");
    expect(screen.queryByTestId("approval-own-hint")).toBeNull();
  });

  it("hides the approval state of a draft", () => {
    renderCard({ ...base, series_state: "draft", approval: "pending" });
    expect(screen.queryByTestId("approval-badge")).toBeNull();
  });

  it("lets staff approve a pending series", async () => {
    as("s1", "supervisor");
    renderCard({ ...base, approval: "pending", can_approve: true });
    const actions = screen.getByTestId("approval-actions");
    fireEvent.click(within(actions).getByRole("button", { name: "courses.approval.approve" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("series/r1/approval", { decision: "approve" }));
  });

  it("asks for a note before returning a series", async () => {
    as("s1", "supervisor");
    renderCard({ ...base, approval: "pending", can_approve: true });
    const actions = screen.getByTestId("approval-actions");
    fireEvent.click(within(actions).getByRole("button", { name: "courses.approval.return" }));
    fireEvent.click(within(actions).getByRole("button", { name: "courses.approval.returnSend" }));
    expect(await within(actions).findByRole("alert")).toHaveTextContent("courses.approval.noteRequired");
    expect(post).not.toHaveBeenCalled();
    fireEvent.change(within(actions).getByLabelText("courses.approval.returnNote"), { target: { value: "  غيّري الوقت " } });
    fireEvent.click(within(actions).getByRole("button", { name: "courses.approval.returnSend" }));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("series/r1/approval", { decision: "return", note: "غيّري الوقت" }),
    );
  });

  it("offers no approval buttons on a series that is not pending", () => {
    as("s1", "supervisor");
    renderCard({ ...base, approval: "returned", can_approve: true });
    expect(screen.queryByTestId("approval-actions")).toBeNull();
  });

  it("names the series and the مقرر holding her hour on a refused slot change", async () => {
    renderCard(base);
    fireEvent.click(screen.getByRole("button", { name: "courses.series.editSlot" }));
    fireEvent.click(within(screen.getByTestId("series-slot-form")).getByRole("button", { name: "common.save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("courses.refusal.timeClashOwn حلقة الحج | سورة الحج");
  });

  it("explains a confirm refused by the limit (a copied draft)", async () => {
    renderCard({ ...base, series_state: "draft", can_confirm: true });
    fireEvent.click(screen.getByRole("button", { name: "courses.series.confirm" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("series/r1/confirm", {}));
    expect(await screen.findByRole("alert")).toHaveTextContent("courses.refusal.courseLimitOwn 1 | سورة الحج");
  });

  it("says «سلسلتها» when staff change the slot", async () => {
    as("s1", "supervisor");
    renderCard(base);
    fireEvent.click(screen.getByRole("button", { name: "courses.series.editSlot" }));
    fireEvent.click(within(screen.getByTestId("series-slot-form")).getByRole("button", { name: "common.save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("courses.refusal.timeClashHer حلقة الحج | سورة الحج");
  });
});
