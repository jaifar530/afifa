// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import type { ReactNode } from "react";
import { Navigate, useLocation } from "react-router-dom";
import { useAuthStore } from "../../stores/authStore";
import {
  isJoinLinkPath,
  peekProfileDeferJoin,
  peekProfileDeferLive,
  peekShareNext,
  stashShareNext,
} from "../../lib/safeNext";

export function ProfileCompletionGuard({ children }: { children: ReactNode }) {
  const user = useAuthStore((s) => s.user);
  const location = useLocation();

  if (!user?.profile_completion_pending || location.pathname === "/profile/complete") {
    return <>{children}</>;
  }

  // Share accept must run so live session_id can be resolved before the gate.
  if (location.pathname.startsWith("/share/")) {
    return <>{children}</>;
  }

  // Deferred live-join path only (أكمل لاحقًا); gate returns on any other route.
  const deferredLive = peekProfileDeferLive();
  if (deferredLive && location.pathname === deferredLive) {
    return <>{children}</>;
  }

  // AF-030 (review M2): she chose «أكمل لاحقًا» for this join link: it opens,
  // and so does the live page it sends her to.
  const deferredJoin = peekProfileDeferJoin();
  if (deferredJoin) {
    const fromJoinLink =
      !!location.state && typeof location.state === "object" && "fromJoinLink" in location.state;
    if (location.pathname === deferredJoin || (fromJoinLink && /^\/sessions\/[^/]+\/live\/?$/.test(location.pathname))) {
      return <>{children}</>;
    }
  }

  // AF-030: a join link opens again once the profile step is done.
  if (isJoinLinkPath(location.pathname) && !peekShareNext()) {
    stashShareNext(`${location.pathname}${location.search}`);
  }

  return <Navigate to="/profile/complete" replace />;
}
