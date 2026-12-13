// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: «عناوين الحلقات». Each حلقة shows «الحلقة N» until titled;
// saving sends only the changed rows; a حضوري series changes the place of
// all upcoming حلقات or of one (past ones keep theirs).

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";

const DAY = 24 * 60 * 60 * 1000;
const at = (days: number) => new Date(Date.now() + days * DAY).toISOString();

let data = {
  room_id: "r1",
  name: "حلقة الأحد",
  timezone: "Asia/Muscat",
  delivery_mode: "online",
  institution_code: "X",
  place_id: null as string | null,
  can_edit_titles: true,
  can_change_place: false,
  sessions: [
    { id: "s1", sequence_no: 1, scheduled_at: at(-7), duration_minutes: 60, title: "الفاتحة", status: "completed", place_id: null, place_name: null as string | null },
    { id: "s2", sequence_no: 2, scheduled_at: at(7), duration_minutes: 60, title: null, status: "scheduled", place_id: null, place_name: null as string | null },
    { id: "s3", sequence_no: 3, scheduled_at: at(14), duration_minutes: 60, title: null, status: "scheduled", place_id: null, place_name: null as string | null },
  ],
};
const original = structuredClone(data);

const get = vi.fn<(url: string, opts?: unknown) => Promise<unknown>>(async (url) => {
  if (url === "series/r1/sessions") return { data };
  if (url === "places")
    return {
      data: {
        places: [
          { id: "p1", institution_code: "X", institution_name: "X", name_ar: "قاعة ١", enabled: true, used_by: 1, updated_at: "" },
          { id: "p2", institution_code: "X", institution_name: "X", name_ar: "قاعة ٢", enabled: true, used_by: 0, updated_at: "" },
        ],
        institutions: [],
        can_manage: false,
      },
    };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const put = vi.fn<(url: string, body: unknown) => Promise<unknown>>(async (url) => {
  if (url === "series/r1/titles") return { data };
  return { data: { notified: 3, place_id: "p2", place_name: "قاعة ٢", changed: true } };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    put: (url: string, body: unknown) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { SeriesTitlesPage } from "./SeriesTitlesPage";

function renderPage(from?: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[from ? { pathname: "/series/r1/titles", state: { from } } : "/series/r1/titles"]}>
        <Routes>
          <Route path="/series/:id/titles" element={<SeriesTitlesPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("SeriesTitlesPage", () => {
  beforeEach(() => {
    data = structuredClone(original);
    get.mockClear();
    put.mockClear();
  });

  it("lists every حلقة with «الحلقة N» and saves only the changed titles", async () => {
    renderPage();
    const rows = await screen.findAllByTestId("title-row");
    expect(rows).toHaveLength(3);
    expect(rows[1]).toHaveTextContent("courses.sessionN 2");
    const second = within(rows[1]!).getByLabelText("courses.titles.titleFor 2") as HTMLInputElement;
    await waitFor(() => expect((within(rows[0]!).getByLabelText("courses.titles.titleFor 1") as HTMLInputElement).value).toBe("الفاتحة"));
    expect(second.placeholder).toBe("courses.sessionN 2");
    const save = screen.getByRole("button", { name: "courses.titles.save 0" });
    expect(save).toBeDisabled();
    fireEvent.change(second, { target: { value: "  البقرة ١-٥  " } });
    fireEvent.click(screen.getByRole("button", { name: "courses.titles.save 1" }));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("series/r1/titles", { titles: [{ session_id: "s2", title: "البقرة ١-٥" }] }),
    );
    expect(await screen.findByRole("status")).toHaveTextContent("courses.titles.saved");
  });

  it("goes back to the page that opened it, else to her series", async () => {
    renderPage("/supervision/teachers/t-1");
    await screen.findAllByTestId("title-row");
    expect(screen.getByRole("link", { name: /common.back/ })).toHaveAttribute("href", "/supervision/teachers/t-1");
  });

  it("without an origin goes back to «سلاسل حلقاتي»", async () => {
    renderPage();
    await screen.findAllByTestId("title-row");
    expect(screen.getByRole("link", { name: /courses.nav.mySeries/ })).toHaveAttribute("href", "/my-series");
  });

  it("is read-only without the titles right", async () => {
    data = { ...structuredClone(original), can_edit_titles: false };
    renderPage();
    await screen.findAllByTestId("title-row");
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.queryByRole("button", { name: /courses.titles.save/ })).toBeNull();
  });

  it("changes the place of all upcoming حلقات, or of one; past ones keep theirs", async () => {
    data = {
      ...structuredClone(original),
      delivery_mode: "in_person",
      place_id: "p1",
      can_change_place: true,
      sessions: original.sessions.map((s) => ({ ...s, place_name: "قاعة ١" })),
    };
    renderPage();
    const all = await screen.findByTestId("place-all");
    const select = within(all).getByRole("combobox") as HTMLSelectElement;
    await waitFor(() => expect(within(select).getAllByRole("option")).toHaveLength(3));
    fireEvent.change(select, { target: { value: "p2" } });
    fireEvent.click(within(all).getByRole("button", { name: "courses.titles.applyPlace" }));
    await waitFor(() => expect(put).toHaveBeenCalledWith("series/r1/place", { place_id: "p2" }));
    expect(await screen.findByRole("status")).toHaveTextContent("courses.titles.placeChanged 3");

    // The past حلقة shows its place as text; an upcoming one has a picker.
    const rows = screen.getAllByTestId("title-row");
    expect(within(rows[0]!).queryByLabelText("courses.titles.placeOf 1")).toBeNull();
    const one = within(rows[2]!).getByLabelText("courses.titles.placeOf 3") as HTMLSelectElement;
    fireEvent.change(one, { target: { value: "p2" } });
    await waitFor(() => expect(put).toHaveBeenCalledWith("sessions/s3/place", { place_id: "p2" }));
  });
});
