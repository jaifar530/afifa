// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020: the admin settings page (male registration switch).

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

let stored = { male_registration_open: false };
const get = vi.fn<(url: string, opts?: unknown) => Promise<{ data: typeof stored }>>(async () => ({
  data: { ...stored },
}));
const put = vi.fn(async (_url: string, body: { male_registration_open?: boolean }) => {
  if (typeof body.male_registration_open === "boolean") {
    stored = { male_registration_open: body.male_registration_open };
  }
  return { data: { ...stored } };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    put: (url: string, body: { male_registration_open?: boolean }) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
const clearCache = vi.fn();
vi.mock("../../lib/publicConfig", () => ({
  clearPublicConfigCache: () => clearCache(),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));
// AF-023: the institutions card has its own tests (InstitutionsCard.test.tsx).
vi.mock("../../components/admin/InstitutionsCard", () => ({ InstitutionsCard: () => null }));
vi.mock("../../components/courses/PlacesCard", () => ({ PlacesCard: () => null }));

import { AdminSettingsPage } from "./AdminSettingsPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <AdminSettingsPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("AdminSettingsPage", () => {
  beforeEach(() => {
    stored = { male_registration_open: false };
    get.mockClear();
    put.mockClear();
    clearCache.mockClear();
  });

  it("shows the switch off by default and turns it on and off again", async () => {
    renderPage();
    const sw = await screen.findByTestId("male-registration-switch");
    await waitFor(() => expect(sw).not.toBeDisabled());
    expect(sw).toHaveAttribute("aria-checked", "false");
    expect(sw).toHaveTextContent("adminSettings.off");
    expect(get).toHaveBeenCalledWith("admin/settings", expect.anything());

    fireEvent.click(sw);
    await waitFor(() => expect(sw).toHaveAttribute("aria-checked", "true"));
    expect(put).toHaveBeenCalledWith("admin/settings", { male_registration_open: true });
    expect(sw).toHaveTextContent("adminSettings.on");
    expect(screen.getByRole("status")).toHaveTextContent("adminSettings.saved");
    expect(clearCache).toHaveBeenCalled();

    await waitFor(() => expect(sw).not.toBeDisabled());
    fireEvent.click(sw);
    await waitFor(() => expect(sw).toHaveAttribute("aria-checked", "false"));
    expect(put).toHaveBeenLastCalledWith("admin/settings", { male_registration_open: false });
  });

  it("shows an error when the settings cannot be loaded", async () => {
    get.mockImplementationOnce(async () => {
      throw new Error("down");
    });
    renderPage();
    expect(await screen.findByRole("alert")).toHaveTextContent("adminSettings.loadError");
  });
});
