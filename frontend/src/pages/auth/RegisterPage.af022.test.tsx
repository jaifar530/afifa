// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-019 phase 0 (S7) and AF-022: sign-up is for students only. The register
// page never offers an account-type choice and says that the administration
// adds teachers.

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../i18n";
import ar from "../../i18n/locales/ar.json";
import en from "../../i18n/locales/en.json";
import { RegisterPage } from "./RegisterPage";

function renderPage() {
  return render(
    <MemoryRouter initialEntries={["/register"]}>
      <RegisterPage />
    </MemoryRouter>,
  );
}

describe("RegisterPage is for students only (AF-022)", () => {
  afterEach(() => cleanup());

  it("shows no account-type choice and the note about teachers, in Arabic", async () => {
    await i18n.changeLanguage("ar");
    renderPage();
    expect(screen.queryByText(ar.auth.accountType)).not.toBeInTheDocument();
    expect(screen.queryByRole("radio")).not.toBeInTheDocument();
    expect(screen.queryByText(ar.auth.teacher)).not.toBeInTheDocument();
    expect(screen.getByTestId("staff-invite-note")).toHaveTextContent(ar.auth.staffAddedByAdmin);
  });

  it("shows no account-type choice in English either", async () => {
    await i18n.changeLanguage("en");
    renderPage();
    expect(screen.queryByText(en.auth.accountType)).not.toBeInTheDocument();
    expect(screen.getByTestId("staff-invite-note")).toHaveTextContent(en.auth.staffAddedByAdmin);
  });
});
