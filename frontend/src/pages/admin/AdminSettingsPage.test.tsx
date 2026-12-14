// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020: the admin settings page (male registration switch).

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

const EMPTY = { male_registration_open: false, support_enabled: false, support_whatsapp: "", support_email: "" };
let stored = { ...EMPTY };
const get = vi.fn<(url: string, opts?: unknown) => Promise<{ data: typeof stored }>>(async () => ({
  data: { ...stored },
}));
type Body = Partial<typeof stored>;
const put = vi.fn(async (_url: string, body: Body) => {
  if (body.support_whatsapp === "0123") {
    throw { response: { status: 400, data: { error: "invalid_whatsapp" } } };
  }
  stored = { ...stored, ...body };
  if (body.support_whatsapp) stored.support_whatsapp = body.support_whatsapp.replace(/\D/g, "");
  return { data: { ...stored } };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    put: (url: string, body: Body) => put(url, body),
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
    stored = { ...EMPTY };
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
    get.mockImplementationOnce(async () => {
      throw new Error("down");
    });
    renderPage();
    expect(await screen.findByRole("alert")).toHaveTextContent("adminSettings.loadError");
  });
});
