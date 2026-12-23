// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-023: the profile step waits for the institutions list before saving.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));
const request = vi.fn(async (opts: { data: Record<string, unknown> }) => ({
  data: { ...user, profile_completion_pending: false, university_code: opts.data.university_code },
}));
vi.mock("../../lib/api", () => ({
  api: { request: (opts: { data: Record<string, unknown> }) => request(opts), get: vi.fn() },
  getApiBaseUrl: () => "/api",
  userFacingApiError: () => "error",
}));
vi.mock("../../lib/publicConfig", () => ({
  usePublicConfig: () => ({
    google_client_id: null,
    password_login: "staff_only",
    password_registration: false,
    male_registration_open: false,
  }),
  clearPublicConfigCache: () => {},
}));
vi.mock("../../components/ui/LanguageSwitcher", () => ({ LanguageSwitcher: () => null }));

let institutions: { data?: Institution[]; isError?: boolean } = {};
vi.mock("../../data/institutions", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../data/institutions")>();
  return {
    ...actual,
    usePublicInstitutions: () => ({ data: institutions.data, isError: institutions.isError ?? false }),
  };
});

import type { Institution } from "../../data/institutions";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import { ProfileCompletePage } from "./ProfileCompletePage";

const user: User = {
  id: "u1",
  name: "مريم الحارثي",
  email: "s@example.com",
  role: "student",
  profile_completion_pending: true,
  gender: null,
  date_of_birth: null,
  country: null,
  birth_year: 2000,
  country_code: null,
  phone: "+96891234567",
  spoken_languages: [],
  qiraat_taught: [],
  email_verified: true,
  preferred_language: "ar",
  has_password: false,
  timezone: null,
  first_name: null,
  second_name: null,
  third_name: null,
  tribe_name: null,
  full_name: "مريم الحارثي",
  name_parts_pending: false,
  university_code: null,
};

const SHARQIYAH: Institution = {
  code: "a_sharqiyah",
  name_ar: "جامعة الشرقية",
  name_en: null,
  kind: "university",
  enabled: true,
};

function renderPage() {
  return render(
    <MemoryRouter>
      <ProfileCompletePage />
    </MemoryRouter>,
  );
}

describe("ProfileCompletePage (AF-023)", () => {
  beforeEach(() => {
    request.mockClear();
    useAuthStore.setState({ user });
  });

  it("keeps save disabled while the institutions list loads", () => {
    institutions = {};
    renderPage();
    const save = screen.getByRole("button", { name: "profile.submit" });
    // AF-069: room for the support button on a phone.
    expect(save.parentElement).toHaveClass("max-sm:px-11");
    expect(save).toBeDisabled();
    fireEvent.submit(save.closest("form")!);
    expect(request).not.toHaveBeenCalled();
  });

  it("saves the only offered institution once the list is there", async () => {
    institutions = { data: [SHARQIYAH] };
    renderPage();
    const save = screen.getByRole("button", { name: "profile.submit" });
    expect(save).not.toBeDisabled();
    fireEvent.click(save);
    await waitFor(() => expect(request).toHaveBeenCalled());
    expect(request.mock.calls[0]![0].data).toMatchObject({ university_code: "a_sharqiyah", gender: "female" });
  });

  it("AF-030: goes on to the stashed join link, not home, once saved", async () => {
    // React Router 7 moves in a transition; the saved user (no longer pending)
    // renders first and must not send her home over the link.
    institutions = { data: [SHARQIYAH] };
    sessionStorage.setItem("share_next", "/j/k7m2-p9xd");
    render(
      <MemoryRouter initialEntries={["/profile/complete"]}>
        <Routes>
          <Route path="/profile/complete" element={<ProfileCompletePage />} />
          <Route path="/j/:code" element={<p>join page</p>} />
          <Route path="/" element={<p>home page</p>} />
        </Routes>
      </MemoryRouter>,
    );
    fireEvent.click(screen.getByRole("button", { name: "profile.submit" }));
    expect(await screen.findByText("join page")).toBeInTheDocument();
    expect(screen.queryByText("home page")).toBeNull();
    expect(sessionStorage.getItem("share_next")).toBeNull();
  });
});
