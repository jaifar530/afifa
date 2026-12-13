// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024: the university e-mail step keeps the app closed until the server
// says the student is verified; it comes after the name and profile steps.

import { beforeEach, describe, expect, it } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { NameRequiredGuard } from "./NameRequiredGuard";
import { ProfileCompletionGuard } from "./ProfileCompletionGuard";
import { UniversityEmailGuard, UNIVERSITY_EMAIL_PATH } from "./UniversityEmailGuard";
import { useAuthStore } from "../../stores/authStore";
import { finishAuthNavigation, peekShareNext, SHARE_NEXT_KEY } from "../../lib/safeNext";
import type { User } from "../../types";

function user(overrides: Partial<User>): User {
  return {
    id: "u1",
    name: "مريم",
    email: "s@example.com",
    role: "student",
    profile_completion_pending: false,
    gender: "female",
    date_of_birth: null,
    country: "OM",
    birth_year: 2004,
    country_code: "OM",
    phone: "+96891234567",
    spoken_languages: [],
    qiraat_taught: [],
    email_verified: true,
    preferred_language: "ar",
    has_password: false,
    timezone: null,
    first_name: "مريم",
    second_name: "سالم",
    third_name: "علي",
    tribe_name: "الحارثي",
    full_name: "مريم سالم علي الحارثي",
    name_parts_pending: false,
    university_code: "utas_ibra",
    ...overrides,
  };
}

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/profile/name" element={<p>name step</p>} />
        <Route path="/profile/complete" element={<p>details step</p>} />
        <Route path={UNIVERSITY_EMAIL_PATH} element={<p>university step</p>} />
        <Route
          path="*"
          element={
            <NameRequiredGuard>
              <ProfileCompletionGuard>
                <UniversityEmailGuard>
                  <p>app</p>
                </UniversityEmailGuard>
              </ProfileCompletionGuard>
            </NameRequiredGuard>
          }
        />
      </Routes>
    </MemoryRouter>,
  );
}

describe("UniversityEmailGuard", () => {
  beforeEach(() => {
    sessionStorage.clear();
    useAuthStore.setState({ user: null });
  });

  it("keeps the app closed until the student is verified", () => {
    useAuthStore.setState({ user: user({ university_email_required: true }) });
    for (const path of ["/", "/rooms", "/sessions/s1", "/certificates"]) {
      const { unmount } = renderAt(path);
      expect(screen.getByText("university step"), path).toBeInTheDocument();
      expect(screen.queryByText("app")).not.toBeInTheDocument();
      unmount();
    }
    // Verified (the server answered `university_email_required: false`): the app opens.
    renderAt("/rooms");
    expect(screen.getByText("university step")).toBeInTheDocument();
    act(() => useAuthStore.setState({ user: user({ university_email_required: false }) }));
    renderAt("/rooms");
    expect(screen.getByText("app")).toBeInTheDocument();
  });

  it("comes after the name and profile steps", () => {
    useAuthStore.setState({ user: user({ university_email_required: true, name_parts_pending: true }) });
    const a = renderAt("/");
    expect(screen.getByText("name step")).toBeInTheDocument();
    a.unmount();
    useAuthStore.setState({ user: user({ university_email_required: true, profile_completion_pending: true }) });
    renderAt("/");
    expect(screen.getByText("details step")).toBeInTheDocument();
  });

  it("never gates staff, a verified student, or an older server without the flag", () => {
    for (const u of [
      user({ role: "teacher", university_email_required: false }),
      user({ role: "admin", university_email_required: false }),
      user({ university_email_required: false }),
      user({}),
    ]) {
      useAuthStore.setState({ user: u });
      const { unmount } = renderAt("/");
      expect(screen.getByText("app")).toBeInTheDocument();
      unmount();
    }
  });

  it("keeps an invitation link for after the step", () => {
    useAuthStore.setState({ user: user({ university_email_required: true }) });
    renderAt("/share/abc123");
    expect(screen.getByText("university step")).toBeInTheDocument();
    expect(peekShareNext()).toBe("/share/abc123");
    expect(sessionStorage.getItem(SHARE_NEXT_KEY)).toBe("/share/abc123");
  });

  it("sends a signed-in student to the step after the profile step", () => {
    const paths: string[] = [];
    finishAuthNavigation((p) => paths.push(p), user({ university_email_required: true }));
    finishAuthNavigation((p) => paths.push(p), user({ university_email_required: true, profile_completion_pending: true }));
    finishAuthNavigation((p) => paths.push(p), user({ university_email_required: false }));
    expect(paths).toEqual([UNIVERSITY_EMAIL_PATH, "/profile/complete", "/"]);
  });
});
