// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-069: on the first name page the support button covered part of «حفظ
// ومتابعة» on a phone; the full-width button leaves room for it. The profile
// page's own save button (not full width) is as it was.

import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";

vi.mock("../../lib/api", () => ({ api: { request: vi.fn() }, userFacingApiError: () => "error" }));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => {} },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));

import { SUPPORT_CARD_CLEARANCE } from "../support/supportButtonShown";
import { NamePartsForm } from "./NamePartsForm";

const EMPTY = { first_name: "", second_name: "", third_name: "", tribe_name: "" };

describe("NamePartsForm (AF-069)", () => {
  it("leaves room for the support button beside a full-width save", () => {
    const { rerender } = render(<NamePartsForm initialValues={EMPTY} submitLabel="save" fullWidthSubmit onSaved={() => {}} />);
    expect(screen.getByRole("button", { name: "save" }).parentElement).toHaveClass(SUPPORT_CARD_CLEARANCE);
    rerender(<NamePartsForm initialValues={EMPTY} submitLabel="save" onSaved={() => {}} />);
    expect(screen.getByRole("button", { name: "save" }).parentElement).not.toHaveClass(SUPPORT_CARD_CLEARANCE);
  });
});
