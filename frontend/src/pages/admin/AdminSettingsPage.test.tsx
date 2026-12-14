// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020: the admin settings page (male registration switch).
// AF-026: the support contact card.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

type Stored = {
  male_registration_open: boolean;
  university_email_check?: boolean;
  support_enabled: boolean;
  support_whatsapp: string;
  support_email: string;
};
const EMPTY: Stored = { male_registration_open: false, support_enabled: false, support_whatsapp: "", support_email: "" };
let stored: Stored = { ...EMPTY };
// AF-008: the page also shows the recordings usage card.
const usage = { used_bytes: 5 * 1024 * 1024 * 1024, limit_bytes: 40 * 1024 * 1024 * 1024, count: 7, running: 1 };
const defaultGet = async (url: string) =>
  url === "admin/recordings/usage" ? { data: usage as unknown } : { data: { ...stored } as unknown };
const get = vi.fn<(url: string, opts?: unknown) => Promise<{ data: unknown }>>(defaultGet);
const put = vi.fn(async (_url: string, body: Partial<Stored>) => {
  if (body.support_whatsapp === "0123") {
    throw { response: { status: 400, data: { error: "invalid_whatsapp" } } };
  }
  if (typeof body.support_enabled === "boolean") stored = { ...stored, support_enabled: body.support_enabled };
  if (typeof body.support_whatsapp === "string") stored = { ...stored, support_whatsapp: body.support_whatsapp.replace(/\D/g, "") };
  if (typeof body.support_email === "string") stored = { ...stored, support_email: body.support_email };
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
let recordingEnabled = true;
vi.mock("../../lib/publicConfig", () => ({
  clearPublicConfigCache: () => clearCache(),
  usePublicConfig: () => ({ recording_enabled: recordingEnabled }),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));
// AF-023: the institutions card has its own tests (InstitutionsCard.test.tsx).
vi.mock("../../components/admin/InstitutionsCard", () => ({ InstitutionsCard: () => null }));
vi.mock("../../components/courses/PlacesCard", () => ({ PlacesCard: () => null }));

import { AdminSettingsPage } from "./AdminSettingsPage";
import { useAuthStore } from "../../stores/authStore";
import { superAdmin } from "../../test/af031Users";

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
    // AF-031: the platform switches and the recordings usage need `app_settings`.
    useAuthStore.setState({ user: superAdmin(), isLoading: false });
    stored = { ...EMPTY };
    recordingEnabled = true;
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
    stored = { ...EMPTY, university_email_check: true };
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

  it("AF-026: saves the support contact and shows a refused number on its field", async () => {
    renderPage();
    const sw = await screen.findByTestId("support-switch");
    expect(sw).toHaveAttribute("aria-checked", "false");
    fireEvent.click(sw);
    expect(sw).toHaveAttribute("aria-checked", "true");
    fireEvent.change(screen.getByLabelText("adminSettings.supportWhatsapp"), { target: { value: "0123" } });
    fireEvent.change(screen.getByLabelText("adminSettings.supportEmail"), { target: { value: "support@example.org" } });
    fireEvent.click(screen.getByTestId("support-save"));
    expect(await screen.findByText("adminSettings.invalidWhatsapp")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("adminSettings.supportWhatsapp"), { target: { value: "+968 9000 0000" } });
    fireEvent.click(screen.getByTestId("support-save"));
    await waitFor(() =>
      expect(put).toHaveBeenLastCalledWith("admin/settings", {
        support_enabled: true,
        support_whatsapp: "+968 9000 0000",
        support_email: "support@example.org",
      }),
    );
    await waitFor(() => expect(screen.getByLabelText("adminSettings.supportWhatsapp")).toHaveValue("+96890000000"));
    expect(screen.queryByText("adminSettings.invalidWhatsapp")).toBeNull();
  });

  it("shows an error when the settings cannot be loaded", async () => {
    get.mockImplementation(async (url: string) => {
      if (url === "admin/settings") throw new Error("down");
      return { data: usage };
    });
    renderPage();
    expect(await screen.findByRole("alert")).toHaveTextContent("adminSettings.loadError");
  });

  it("AF-027: no recordings card while recording is switched off", async () => {
    recordingEnabled = false;
    renderPage();
    await screen.findByTestId("male-registration-switch");
    expect(screen.queryByTestId("recording-usage-card")).toBeNull();
    expect(get).not.toHaveBeenCalledWith("admin/recordings/usage", expect.anything());
  });

  it("shows the recordings usage", async () => {
    renderPage();
    const line = await screen.findByTestId("recording-usage-line");
    expect(line).toHaveTextContent("recording.usageLine");
    expect(get).toHaveBeenCalledWith("admin/recordings/usage", expect.anything());
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "13");
  });
});
