// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020: the admin settings page (male registration switch).

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

type Stored = { male_registration_open: boolean; university_email_check?: boolean };
let stored: Stored = { male_registration_open: false };
// AF-008: the page also shows the recordings usage card.
const usage = { used_bytes: 5 * 1024 * 1024 * 1024, limit_bytes: 40 * 1024 * 1024 * 1024, count: 7, running: 1 };
const defaultGet = async (url: string) =>
  url === "admin/recordings/usage" ? { data: usage as unknown } : { data: { ...stored } as unknown };
const get = vi.fn<(url: string, opts?: unknown) => Promise<{ data: unknown }>>(defaultGet);
const put = vi.fn(async (_url: string, body: Partial<Stored>) => {
  if (typeof body.male_registration_open === "boolean") {
    stored = { ...stored, male_registration_open: body.male_registration_open };
  }
  if (typeof body.university_email_check === "boolean") {
    stored = { ...stored, university_email_check: body.university_email_check };
  }
  return { data: { ...stored } };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    put: (url: string, body: Partial<Stored>) => put(url, body),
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
    get.mockImplementation(defaultGet);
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

  it("AF-024: switches the university e-mail check, with its explanation", async () => {
    stored = { male_registration_open: false, university_email_check: true };
    renderPage();
    const sw = await screen.findByTestId("university-email-switch");
    await waitFor(() => expect(sw).not.toBeDisabled());
    expect(sw).toHaveAttribute("aria-checked", "true");
    expect(screen.getByText("adminSettings.universitySwitch")).toBeInTheDocument();
    expect(screen.getByText("adminSettings.universitySwitchHelp")).toBeInTheDocument();
    fireEvent.click(sw);
    await waitFor(() => expect(sw).toHaveAttribute("aria-checked", "false"));
    expect(put).toHaveBeenCalledWith("admin/settings", { university_email_check: false });
    // The other switch is untouched.
    expect(screen.getByTestId("male-registration-switch")).toHaveAttribute("aria-checked", "false");
  });

  it("AF-024: an older server without the switch shows it on and does not send it", async () => {
    renderPage();
    const sw = await screen.findByTestId("university-email-switch");
    await waitFor(() => expect(screen.getByTestId("male-registration-switch")).not.toBeDisabled());
    expect(sw).toBeDisabled();
  });

  it("shows an error when the settings cannot be loaded", async () => {
    get.mockImplementation(async (url: string) => {
      if (url === "admin/settings") throw new Error("down");
      return { data: usage };
    });
    renderPage();
    expect(await screen.findByRole("alert")).toHaveTextContent("adminSettings.loadError");
  });

  it("shows the recordings usage", async () => {
    renderPage();
    const line = await screen.findByTestId("recording-usage-line");
    expect(line).toHaveTextContent("recording.usageLine");
    expect(get).toHaveBeenCalledWith("admin/recordings/usage", expect.anything());
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "13");
  });
});
