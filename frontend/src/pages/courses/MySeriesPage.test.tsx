// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: «أضيفي حلقاتك». The أميرة sees the current مقرر and the last
// day to add, adds a series (online or حضوري with a place of her
// institution), and after registration opens sees the closed message and no
// add button.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

const course = {
  id: "c1",
  name_ar: "مقرر الربيع",
  name_en: null,
  academic_year: "1448",
  timezone: "Asia/Muscat",
  registration_opens_at: "2027-01-20T04:00:00Z",
  registration_closes_at: "2027-01-30T19:59:00Z",
  teaching_starts_on: "2027-02-01",
  teaching_ends_on: "2027-04-30",
  default_capacity: 15,
  default_duration_minutes: 60,
  published_at: "2027-01-01T00:00:00Z",
  archived_at: null,
  state: "preparing",
  last_day_to_add: "2027-01-19",
  breaks: [],
};

const mine = {
  id: "r9",
  name: "حلقة الأحد 20:00",
  teacher_id: "t1",
  teacher_name: "Amal",
  course_id: "c1",
  delivery_mode: "online",
  institution_code: "X",
  institution_name: "X",
  place_id: null,
  place_name: null,
  series_state: "draft",
  weekday: 6,
  start_minute: 1200,
  duration_minutes: 60,
  max_students: 15,
  timezone: "Asia/Muscat",
  enrolled_count: 0,
  pending_count: 0,
  sessions_count: 0,
  untitled_count: 0,
  first_session_at: null,
  last_session_at: null,
  can_edit: true,
  can_delete: true,
  can_confirm: true,
  can_edit_capacity: false,
  can_change_place: false,
  can_edit_titles: true,
};

let current: { course: typeof course | null; teacher_add_closed: boolean } = { course, teacher_add_closed: false };
let series: (typeof mine)[] = [];

const get = vi.fn<(url: string, opts?: unknown) => Promise<unknown>>(async (url) => {
  if (url === "courses/current") return { data: current };
  if (url === "courses/c1/series") return { data: series };
  if (url === "places")
    return {
      data: {
        places: [
          { id: "p1", institution_code: "X", institution_name: "X", name_ar: "قاعة ١", enabled: true, used_by: 0, updated_at: "" },
          { id: "p2", institution_code: "X", institution_name: "X", name_ar: "قاعة مغلقة", enabled: false, used_by: 0, updated_at: "" },
        ],
        institutions: [],
        can_manage: false,
      },
    };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn(async (url: string, body: unknown) => {
  if (url === "courses/c1/series/preview")
    return {
      data: {
        weeks: [
          { sequence_no: 1, local_date: "2027-02-07", starts_at: "2027-02-07T16:00:00Z" },
          { sequence_no: 2, local_date: "2027-02-14", starts_at: "2027-02-14T16:00:00Z" },
        ],
        count: 2,
        timezone: "Asia/Muscat",
        duration_minutes: 60,
      },
    };
  if (url === "courses/c1/series") return { data: { ...mine, ...(body as object) } };
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    post: (url: string, body: unknown) => post(url, body),
    delete: vi.fn(),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { MySeriesPage } from "./MySeriesPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <MySeriesPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("MySeriesPage", () => {
  beforeEach(() => {
    current = { course, teacher_add_closed: false };
    series = [];
    get.mockClear();
    post.mockClear();
    useAuthStore.setState({ user: { id: "t1", name: "Amal", role: "teacher", permissions: ["series_manage"] } as User });
  });

  it("shows the current course and the last day to add, and adds an online series", async () => {
    renderPage();
    const card = await screen.findByTestId("current-course");
    expect(card).toHaveTextContent("مقرر الربيع");
    expect(card).toHaveTextContent("courses.mySeries.lastDay");
    expect(get).toHaveBeenCalledWith("courses/c1/series", expect.objectContaining({ params: { teacher_id: "t1" } }));
    expect(await screen.findByText("courses.mySeries.none")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "courses.series.addNew" }));
    const form = screen.getByTestId("series-form");
    fireEvent.change(within(form).getByLabelText("courses.series.time"), { target: { value: "20:30" } });
    fireEvent.click(within(form).getByRole("button", { name: "courses.series.preview" }));
    const preview = await screen.findByTestId("series-preview");
    expect(preview).toHaveTextContent("courses.series.previewCount 2");
    expect(post).toHaveBeenCalledWith("courses/c1/series/preview", { weekday: 6, start_minute: 1230, duration_minutes: 60 });

    fireEvent.click(within(form).getByRole("button", { name: "courses.series.add" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("courses/c1/series", expect.anything()));
    const body = post.mock.calls.find(([u]) => u === "courses/c1/series")![1];
    expect(body).toMatchObject({ weekday: 6, start_minute: 1230, delivery_mode: "online", place_id: null, draft: false });
    expect((body as { teacher_id?: string }).teacher_id).toBeUndefined();
  });

  it("asks for a place of her institution for an in-person series (enabled places only)", async () => {
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "courses.series.addNew" }));
    const form = screen.getByTestId("series-form");
    fireEvent.click(within(form).getByLabelText("courses.mode.in_person"));
    const place = (await within(form).findByLabelText("courses.series.place")) as HTMLSelectElement;
    await waitFor(() => expect(within(place).getAllByRole("option")).toHaveLength(2));
    expect(within(place).queryByText("قاعة مغلقة")).toBeNull();
    const add = within(form).getByRole("button", { name: "courses.series.add" });
    expect(add).toBeDisabled();
    fireEvent.change(place, { target: { value: "p1" } });
    expect(add).toBeEnabled();
    fireEvent.click(add);
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("courses/c1/series", expect.objectContaining({ delivery_mode: "in_person", place_id: "p1" })),
    );
  });

  it("lists her series with confirm and delete on a draft", async () => {
    series = [mine];
    renderPage();
    const card = await screen.findByTestId("series-card");
    expect(card).toHaveTextContent("حلقة الأحد 20:00");
    expect(card).toHaveTextContent("courses.series.stateDraft");
    expect(within(card).getByRole("button", { name: "courses.series.confirm" })).toBeInTheDocument();
    expect(within(card).getByRole("button", { name: "common.delete" })).toBeInTheDocument();
    // A draft has no حلقات, so no titles link yet; the أميرة cannot edit seats.
    expect(within(card).queryByRole("link", { name: "courses.series.titles" })).toBeNull();
    expect(within(card).queryByRole("button", { name: "courses.series.editCapacity" })).toBeNull();
  });

  it("after registration opens: the closed message and no add button", async () => {
    current = { course: { ...course, state: "registration" }, teacher_add_closed: true };
    renderPage();
    expect(await screen.findByTestId("add-closed")).toHaveTextContent("courses.mySeries.closed");
    expect(screen.queryByRole("button", { name: "courses.series.addNew" })).toBeNull();
  });

  it("a supervisor adding her own series is not bound by the أميرة's lock", async () => {
    useAuthStore.setState({
      user: { id: "t1", name: "S", role: "supervisor", permissions: ["series_manage"] } as User,
    });
    current = { course: { ...course, state: "registration" }, teacher_add_closed: true };
    renderPage();
    expect(await screen.findByRole("button", { name: "courses.series.addNew" })).toBeInTheDocument();
    expect(screen.queryByTestId("add-closed")).toBeNull();
  });

  it("says so when no course is open", async () => {
    current = { course: null, teacher_add_closed: false };
    renderPage();
    expect(await screen.findByText("courses.mySeries.noCourse")).toBeInTheDocument();
  });
});
