// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030: once the name is saved (and nothing else is pending), she goes on to
// the stashed join link. React Router 7 moves in a transition, so the saved
// user renders first; the page must not send her home over the link.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { User } from "../../types";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));
vi.mock("../../components/ui/LanguageSwitcher", () => ({ LanguageSwitcher: () => null }));
vi.mock("../../components/profile/NamePartsForm", () => ({
  NamePartsForm: ({ onSaved }: { onSaved: (u: User) => void }) => (
    <button type="button" onClick={() => onSaved({ ...pending, name_parts_pending: false } as User)}>
      save name
    </button>
  ),
}));

import { useAuthStore } from "../../stores/authStore";
import { ProfileNamePage } from "./ProfileNamePage";

const pending = {
  id: "u1",
  name: "زينب",
  email: "s@example.com",
  role: "student",
  name_parts_pending: true,
  profile_completion_pending: false,
  first_name: "زينب",
  second_name: null,
  third_name: null,
  tribe_name: null,
} as unknown as User;

describe("ProfileNamePage (AF-030)", () => {
  it("goes on to the stashed join link, not home, once the name is saved", async () => {
    useAuthStore.setState({ user: pending });
    sessionStorage.setItem("share_next", "/j/k7m2-p9xd");
    render(
      <MemoryRouter initialEntries={["/profile/name"]}>
        <Routes>
          <Route path="/profile/name" element={<ProfileNamePage />} />
          <Route path="/j/:code" element={<p>join page</p>} />
          <Route path="/" element={<p>home page</p>} />
        </Routes>
      </MemoryRouter>,
    );
    fireEvent.click(screen.getByRole("button", { name: "save name" }));
    expect(await screen.findByText("join page")).toBeInTheDocument();
    expect(screen.queryByText("home page")).toBeNull();
  });
});
