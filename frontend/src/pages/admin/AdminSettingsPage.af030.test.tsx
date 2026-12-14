// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-030: «السماح بعقد الحلقات على Google Meet» on /admin/settings (on by default).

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
  meet_delivery_enabled?: boolean;
};
let stored: Stored;
const get = vi.fn(async (url: string) =>
  url === "admin/recordings/usage" ? { data: { used_bytes: 0, limit_bytes: 1, count: 0, running: 0 } } : { data: { ...stored } },
);
const put = vi.fn(async (_url: string, body: Partial<Stored>) => {
  stored = { ...stored, ...body };
  return { data: { ...stored } };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    put: (url: string, body: Partial<Stored>) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("../../lib/publicConfig", () => ({
  clearPublicConfigCache: () => undefined,
  usePublicConfig: () => ({ recording_enabled: false }),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));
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

describe("AdminSettingsPage: Meet switch", () => {
  beforeEach(() => {
    stored = {
      male_registration_open: false,
      university_email_check: true,
      support_enabled: false,
      support_whatsapp: "",
      support_email: "",
      meet_delivery_enabled: true,
    };
    put.mockClear();
  });

  it("shows the switch on and turns it off", async () => {
    renderPage();
    const sw = await screen.findByTestId("meet-delivery-switch");
    expect(screen.getByText("adminSettings.meetSwitch")).toBeInTheDocument();
    await waitFor(() => expect(sw).not.toBeDisabled());
    expect(sw).toHaveAttribute("aria-checked", "true");
    fireEvent.click(sw);
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/settings", { meet_delivery_enabled: false }));
    await waitFor(() => expect(screen.getByTestId("meet-delivery-switch")).toHaveAttribute("aria-checked", "false"));
  });

  it("an older server without the field: shown on, not sent", async () => {
    delete stored.meet_delivery_enabled;
    renderPage();
    const sw = await screen.findByTestId("meet-delivery-switch");
    await waitFor(() => expect(screen.getByTestId("male-registration-switch")).not.toBeDisabled());
    expect(sw).toHaveAttribute("aria-checked", "true");
    expect(sw).toBeDisabled();
  });
});
