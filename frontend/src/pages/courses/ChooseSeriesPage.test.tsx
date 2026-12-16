// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase C: «اختاري حلقتك». Filters go to the server as query
// parameters; a full series is greyed «مكتملة» with no button; her own series
// is pinned on top; while registration is open the other rows offer the
// switch (or the subscribe when she has none) behind a confirmation; before
// the window the list is read-only with the opening date; after it only her
// series is shown.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { ChoiceSeries, SeriesChoice } from "../../data/seriesChoice";
import { SEAT_ERROR_CODES } from "../../data/seriesChoice";

const course = {
  id: "c1",
  name_ar: "سورة مريم",
  name_en: null,
  academic_year: "2026/2027",
  timezone: "Asia/Muscat",
  registration_opens_at: "2027-01-10T04:00:00Z",
  registration_closes_at: "2027-01-20T04:00:00Z",
  teaching_starts_on: "2027-01-24",
  teaching_ends_on: "2027-05-30",
  state: "registration" as const,
};

function row(id: string, over: Partial<ChoiceSeries> = {}): ChoiceSeries {
  return {
    id,
    name: `سلسلة ${id}`,
    teacher_id: `t-${id}`,
    teacher_name: `أميرة ${id}`,
    weekday: 6,
    start_minute: 20 * 60,
    duration_minutes: 60,
    timezone: "Asia/Muscat",
    delivery_mode: "online",
    institution_code: "x",
    institution_name: "جامعة س",
    place_name: null,
    max_students: 15,
    enrolled_count: 3,
    next_session_at: "2027-01-24T16:00:00Z",
    first_session_at: "2027-01-24T16:00:00Z",
    seats_left: 12,
    full: false,
    ...over,
  };
}

const openRow = row("a");
const fullRow = row("b", { enrolled_count: 15, seats_left: 0, full: true });
const inPersonRow = row("c", { delivery_mode: "in_person", place_name: "القاعة ٣", weekday: 1, start_minute: 13 * 60 });

let answer: SeriesChoice;

function base(over: Partial<SeriesChoice> = {}): SeriesChoice {
  return {
    course,
    window: "open",
    is_student: true,
    university_email_required: false,
    mine: null,
    my_status: null,
    can_subscribe: true,
    can_switch: false,
    can_leave: false,
    series: [openRow, fullRow, inPersonRow],
    total: 3,
    institutions: [{ code: "x", name_ar: "جامعة س", name_en: null }],
    now: "2027-01-12T00:00:00Z",
    ...over,
  };
}

const get = vi.fn<(url: string, opts?: { params?: Record<string, string> }) => Promise<unknown>>(async (url) => {
  if (url === "courses/current/series-choice") return { data: answer };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn<(url: string, body: unknown) => Promise<unknown>>(async () => ({ data: {} }));
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: { params?: Record<string, string> }) => get(url, opts),
    post: (url: string, body: unknown) => post(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { ChooseSeriesPage } from "./ChooseSeriesPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <ChooseSeriesPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

function lastParams(): Record<string, string> {
  const calls = get.mock.calls.filter((c) => c[0] === "courses/current/series-choice");
  return calls[calls.length - 1]?.[1]?.params ?? {};
}

describe("ChooseSeriesPage", () => {
  beforeEach(() => {
    answer = base();
    get.mockClear();
    post.mockClear();
    useAuthStore.setState({
      user: { id: "s1", name: "Sara", role: "student", timezone: "Asia/Muscat", permissions: ["room_join"] } as User,
    });
  });

  it("lists the series with time and city, place, seats left, and greys a full one without a button", async () => {
    renderPage();
    const rows = await screen.findAllByTestId("series-row");
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent("أميرة a");
    expect(rows[0]).toHaveTextContent("courses.choose.slot");
    expect(rows[0]).toHaveTextContent("مسقط");
    expect(rows[0]).toHaveTextContent("courses.choose.seatsLeft 12 | 15");
    expect(within(rows[0]).getByRole("button", { name: "courses.choose.subscribe" })).toBeInTheDocument();
    // Full: greyed «مكتملة», no button.
    expect(rows[1]).toHaveAttribute("data-full", "true");
    expect(rows[1]).toHaveAttribute("aria-disabled", "true");
    expect(rows[1]).toHaveTextContent("courses.choose.full");
    expect(within(rows[1]).queryByRole("button")).toBeNull();
    // In person: the place and the institution.
    expect(rows[2]).toHaveTextContent("courses.choose.inPersonAt القاعة ٣ | جامعة س");
    expect(screen.getByTestId("choose-window")).toHaveTextContent("courses.choose.window.open");
  });

  it("sends each filter to the server and combines them", async () => {
    renderPage();
    await screen.findAllByTestId("series-row");
    expect(lastParams()).toEqual({});
    fireEvent.click(screen.getByRole("button", { name: "courses.weekdays.sun" }));
    await waitFor(() => expect(lastParams()).toEqual({ days: "6" }));
    fireEvent.click(screen.getByRole("button", { name: "courses.weekdays.mon" }));
    await waitFor(() => expect(lastParams()).toEqual({ days: "0,6" }));
    fireEvent.change(screen.getByTestId("filter-time"), { target: { value: "evening" } });
    await waitFor(() => expect(lastParams()).toEqual({ days: "0,6", band: "evening" }));
    fireEvent.change(screen.getByTestId("filter-mode"), { target: { value: "in_person" } });
    fireEvent.change(screen.getByTestId("filter-institution"), { target: { value: "x" } });
    fireEvent.click(screen.getByTestId("filter-hide-full"));
    await waitFor(() =>
      expect(lastParams()).toEqual({ days: "0,6", band: "evening", mode: "in_person", institution: "x", hide_full: "true" }),
    );
    // From-to replaces the band.
    fireEvent.change(screen.getByTestId("filter-time"), { target: { value: "range" } });
    fireEvent.change(screen.getByTestId("filter-from"), { target: { value: "22:00" } });
    fireEvent.change(screen.getByTestId("filter-to"), { target: { value: "00:30" } });
    await waitFor(() => expect(lastParams()).toMatchObject({ from: "22:00", to: "00:30" }));
    expect(lastParams().band).toBeUndefined();
    // The name search is debounced.
    fireEvent.change(screen.getByTestId("filter-q"), { target: { value: "آمنة" } });
    await waitFor(() => expect(lastParams().q).toBe("آمنة"), { timeout: 2000 });
    // Clear: every control back to «all» (the unfiltered answer comes from the cache).
    fireEvent.click(screen.getByRole("button", { name: "courses.choose.filters.clear" }));
    expect(screen.getByTestId("filter-time")).toHaveValue("");
    expect(screen.getByTestId("filter-mode")).toHaveValue("");
    expect(screen.getByTestId("filter-q")).toHaveValue("");
    expect(screen.getByRole("button", { name: "courses.weekdays.sun" })).toHaveAttribute("aria-pressed", "false");
    expect(screen.queryByRole("button", { name: "courses.choose.filters.clear" })).toBeNull();
  });

  it("subscribes after the confirmation", async () => {
    renderPage();
    const rows = await screen.findAllByTestId("series-row");
    fireEvent.click(within(rows[0]).getByRole("button", { name: "courses.choose.subscribe" }));
    const dialog = await screen.findByTestId("choose-confirm");
    expect(dialog).toHaveTextContent("courses.choose.confirm.subscribeBody");
    expect(post).not.toHaveBeenCalled();
    fireEvent.click(screen.getByTestId("choose-confirm-yes"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("series/a/subscribe", {}));
    expect(await screen.findByTestId("choose-notice")).toHaveTextContent("courses.choose.done.subscribed");
  });

  it("pins her series on top and offers the switch while registration is open", async () => {
    answer = base({
      mine: row("m", { teacher_name: "أميرتي" }),
      my_status: "approved",
      can_subscribe: false,
      can_switch: true,
      can_leave: true,
    });
    renderPage();
    const mine = await screen.findByTestId("series-mine");
    expect(mine).toHaveTextContent("أميرتي");
    expect(mine).toHaveTextContent("courses.choose.statusApproved");
    expect(within(mine).getByRole("link", { name: "courses.choose.open" })).toHaveAttribute("href", "/rooms/m");
    expect(within(mine).getByRole("button", { name: "courses.choose.leave" })).toBeInTheDocument();
    const rows = screen.getAllByTestId("series-row");
    expect(within(rows[0]).getByRole("button", { name: "courses.choose.switch" })).toBeInTheDocument();
    expect(within(rows[0]).queryByRole("button", { name: "courses.choose.subscribe" })).toBeNull();
    expect(within(rows[1]).queryByRole("button")).toBeNull();
    fireEvent.click(within(rows[2]).getByRole("button", { name: "courses.choose.switch" }));
    expect(await screen.findByTestId("choose-confirm")).toHaveTextContent("سلسلة m | سلسلة c");
    fireEvent.click(screen.getByTestId("choose-confirm-yes"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("series/c/switch", {}));
  });

  it("shows a refusal in words (the seat was taken meanwhile)", async () => {
    post.mockRejectedValueOnce({ isAxiosError: true, response: { status: 409, data: { code: "series_full" } } });
    renderPage();
    const rows = await screen.findAllByTestId("series-row");
    fireEvent.click(within(rows[0]).getByRole("button", { name: "courses.choose.subscribe" }));
    fireEvent.click(await screen.findByTestId("choose-confirm-yes"));
    expect(await screen.findByTestId("choose-notice")).toHaveTextContent("courses.choose.errors.series_full");
  });

  it("before the window: read-only with the opening date", async () => {
    answer = base({ window: "not_open", can_subscribe: false, course: { ...course, state: "preparing" } });
    renderPage();
    const rows = await screen.findAllByTestId("series-row");
    for (const r of rows) expect(within(r).queryByRole("button")).toBeNull();
    expect(screen.getByTestId("choose-window")).toHaveTextContent("courses.choose.window.notOpen");
  });

  it("after the window: her series only, no switch, no leave", async () => {
    answer = base({
      window: "closed",
      mine: row("m"),
      my_status: "approved",
      can_subscribe: false,
      can_switch: false,
      can_leave: false,
      series: [],
      total: 0,
      course: { ...course, state: "running" },
    });
    renderPage();
    const mine = await screen.findByTestId("series-mine");
    expect(within(mine).queryByRole("button", { name: "courses.choose.leave" })).toBeNull();
    expect(screen.queryAllByTestId("series-row")).toHaveLength(0);
    expect(screen.queryByTestId("choose-filters")).toBeNull();
    expect(screen.getByTestId("choose-window")).toHaveTextContent("courses.choose.window.closed");
  });

  it("asks for the university e-mail first when the check is pending", async () => {
    answer = base({ university_email_required: true, can_subscribe: false });
    renderPage();
    const note = await screen.findByTestId("email-required");
    expect(within(note).getByRole("link")).toHaveAttribute("href", "/profile/university-email");
    for (const r of screen.getAllByTestId("series-row")) expect(within(r).queryByRole("button")).toBeNull();
  });

  it("sends a student with no institution to her profile (check on)", async () => {
    answer = base({ institution_required: true, can_subscribe: false });
    renderPage();
    const note = await screen.findByTestId("institution-required");
    expect(note).toHaveTextContent("courses.choose.institutionRequired");
    expect(within(note).getByRole("link")).toHaveAttribute("href", "/profile");
    for (const r of screen.getAllByTestId("series-row")) expect(within(r).queryByRole("button")).toBeNull();
    expect(SEAT_ERROR_CODES).toContain("institution_required");
  });

  it("says so when there is no current course", async () => {
    answer = base({ course: null, window: null, series: [], total: 0 });
    renderPage();
    expect(await screen.findByText("courses.choose.noCourse")).toBeInTheDocument();
  });

  it("AF-050: no current course: nothing is asked of her now, and a way back home", async () => {
    answer = base({ course: null, window: null, series: [], total: 0 });
    renderPage();
    expect(await screen.findByText("guidance.empty.chooseNoCourse")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "guidance.empty.backHome" })).toHaveAttribute("href", "/");
  });
});
