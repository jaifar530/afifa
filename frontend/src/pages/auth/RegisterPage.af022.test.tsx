// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-019 phase 0 (S7): while teacher sign-up is closed the register page offers
// no role choice and says that teachers are added by the admin.

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../i18n";
import ar from "../../i18n/locales/ar.json";

const config = vi.hoisted(() => ({
  value: {
    google_client_id: null as string | null,
    password_login: "staff_only" as const,
    password_registration: false,
    teacher_signup: false,
  },
}));

vi.mock("../../lib/publicConfig", () => ({
  usePublicConfig: () => config.value,
  loadPublicConfig: () => Promise.resolve(config.value),
  passwordLoginAllowed: () => false,
}));

import { RegisterPage } from "./RegisterPage";

function renderPage() {
  return render(
    <MemoryRouter initialEntries={["/register"]}>
      <RegisterPage />
    </MemoryRouter>,
  );
}

describe("RegisterPage and teacher sign-up (AF-019 S7)", () => {
  afterEach(() => cleanup());

  it("shows no role choice and the staff note while teacher sign-up is closed", async () => {
    await i18n.changeLanguage("ar");
    config.value = { ...config.value, teacher_signup: false };
    renderPage();
    expect(screen.queryByText(ar.auth.accountType)).not.toBeInTheDocument();
    expect(screen.getByTestId("staff-invite-note")).toHaveTextContent(ar.auth.staffAddedByAdmin);
  });

  it("shows the role choice again when the switch is on", async () => {
    await i18n.changeLanguage("ar");
    config.value = { ...config.value, teacher_signup: true };
    renderPage();
    expect(screen.getByText(ar.auth.accountType)).toBeInTheDocument();
    expect(screen.queryByTestId("staff-invite-note")).not.toBeInTheDocument();
  });
});
