// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-017: sends a student or teacher with a missing name part to /profile/name
// before any other page (and before ProfileCompletionGuard). No deferral.

import type { ReactNode } from "react";
import { Navigate, useLocation } from "react-router-dom";
import { useAuthStore } from "../../stores/authStore";
import { peekShareNext, stashShareNext } from "../../lib/safeNext";

export const NAME_STEP_PATH = "/profile/name";

/** Deep links worth returning to after the name step. */
function isReturnLink(pathname: string): boolean {
  return pathname.startsWith("/share/") || /^\/sessions\/[^/]+\/live\/?$/.test(pathname);
}

export function NameRequiredGuard({ children }: { children: ReactNode }) {
  const user = useAuthStore((s) => s.user);
  const location = useLocation();

  if (!user?.name_parts_pending || location.pathname === NAME_STEP_PATH) {
    return <>{children}</>;
  }

  // Keep an invitation or live-session link so the user lands there afterwards.
  if (isReturnLink(location.pathname) && !peekShareNext()) {
    stashShareNext(`${location.pathname}${location.search}`);
  }

  return <Navigate to={NAME_STEP_PATH} replace />;
}
