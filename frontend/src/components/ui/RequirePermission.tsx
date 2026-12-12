// SPDX-License-Identifier: AGPL-3.0-or-later

import type { ReactNode } from "react";
import { Navigate } from "react-router-dom";
import { can, type Permission } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";

interface RequirePermissionProps {
  /** The permission the page needs (`GET /api/auth/me` → `permissions`). */
  need: Permission;
  children: ReactNode;
}

/** AF-019: a route for those who have `need`; everyone else goes home. */
export function RequirePermission({ need, children }: RequirePermissionProps) {
  const user = useAuthStore((s) => s.user);
  const isLoading = useAuthStore((s) => s.isLoading);

  if (isLoading) {
    return (
      <div className="flex justify-center py-16">
        <div className="h-10 w-10 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
      </div>
    );
  }

  if (!can(user, need)) {
    return <Navigate to="/" replace />;
  }

  return <>{children}</>;
}
