// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase A (study D18): while a student must prove her university
// e-mail, every page sends her to the step; the app stays closed until the
// server says she is verified. It comes after the name step (AF-017) and the
// profile step with the institution choice (AF-020): while either is pending
// their own guards are in charge. No deferral. An invitation or live link is
// kept and opened after the step.

import type { ReactNode } from "react";
import { Navigate, useLocation } from "react-router-dom";
import { useAuthStore } from "../../stores/authStore";
import { peekShareNext, stashShareNext } from "../../lib/safeNext";

export const UNIVERSITY_EMAIL_PATH = "/profile/university-email";

/** Deep links worth returning to after the step. */
function isReturnLink(pathname: string): boolean {
  return pathname.startsWith("/share/") || /^\/sessions\/[^/]+\/live\/?$/.test(pathname);
}

export function UniversityEmailGuard({ children }: { children: ReactNode }) {
  const user = useAuthStore((s) => s.user);
  const location = useLocation();

  const pending =
    user?.university_email_required === true && !user.name_parts_pending && !user.profile_completion_pending;
  if (!pending || location.pathname === UNIVERSITY_EMAIL_PATH) {
    return <>{children}</>;
  }

  if (isReturnLink(location.pathname) && !peekShareNext()) {
    stashShareNext(`${location.pathname}${location.search}`);
  }

  return <Navigate to={UNIVERSITY_EMAIL_PATH} replace />;
}
