// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: the places card (admin settings, supervisor's «الأماكن»):
// grouped by institution, add, disable, delete only when unused.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

let canManage = true;
const get = vi.fn<(url: string, opts?: unknown) => Promise<unknown>>(async () => ({
  data: {
    places: [
      { id: "p1", institution_code: "X", institution_name: "جامعة س", name_ar: "قاعة ١", enabled: true, used_by: 2, updated_at: "" },
      { id: "p2", institution_code: "X", institution_name: "جامعة س", name_ar: "قاعة ٢", enabled: false, used_by: 0, updated_at: "" },
    ],
    institutions: [
      { code: "X", name_ar: "جامعة س" },
      { code: "Y", name_ar: "كلية ص" },
    ],
    can_manage: canManage,
  },
}));
const post = vi.fn(async (_url: string, body: unknown) => ({ data: body }));
const put = vi.fn(async (_url: string, body: unknown) => ({ data: body }));
const del = vi.fn<(url: string) => Promise<unknown>>(async () => ({ data: null }));
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    post: (url: string, body: unknown) => post(url, body),
    put: (url: string, body: unknown) => put(url, body),
    delete: (url: string) => del(url),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { PlacesCard } from "./PlacesCard";

function renderCard() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <PlacesCard />
    </QueryClientProvider>,
  );
}

describe("PlacesCard", () => {
  beforeEach(() => {
    canManage = true;
    get.mockClear();
    post.mockClear();
    put.mockClear();
    del.mockClear();
    vi.spyOn(window, "confirm").mockReturnValue(true);
  });

  it("groups the places by institution; a used place cannot be deleted", async () => {
    renderCard();
    const rows = await screen.findAllByTestId("place-row");
    expect(rows).toHaveLength(2);
    expect(screen.getByRole("heading", { name: "كلية ص" })).toBeInTheDocument();
    expect(screen.getByText("courses.places.noneYet")).toBeInTheDocument();
    expect(within(rows[0]!).queryByRole("button", { name: "common.delete" })).toBeNull();
    expect(within(rows[0]!).getByText("courses.places.usedBy 2")).toBeInTheDocument();
    fireEvent.click(within(rows[1]!).getByRole("button", { name: "common.delete" }));
    await waitFor(() => expect(del).toHaveBeenCalledWith("places/p2"));
  });

  it("adds a place to the chosen institution and disables one", async () => {
    renderCard();
    const rows = await screen.findAllByTestId("place-row");
    fireEvent.change(screen.getByLabelText("courses.places.institution"), { target: { value: "Y" } });
    fireEvent.change(screen.getByLabelText("courses.places.name"), { target: { value: "مسجد الكلية" } });
    fireEvent.click(screen.getByRole("button", { name: "courses.places.add" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("places", { institution_code: "Y", name_ar: "مسجد الكلية" }));
    fireEvent.click(within(rows[0]!).getByRole("button", { name: "courses.places.disable" }));
    await waitFor(() => expect(put).toHaveBeenCalledWith("places/p1", { name_ar: undefined, enabled: false }));
  });

  it("is read-only without the manage right", async () => {
    canManage = false;
    renderCard();
    await screen.findAllByTestId("place-row");
    expect(screen.queryByRole("button", { name: "courses.places.add" })).toBeNull();
    expect(screen.queryByRole("button", { name: "common.edit" })).toBeNull();
  });
});
