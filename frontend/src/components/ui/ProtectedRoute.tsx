// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Navigate, useLocation } from "react-router-dom";
import { selectIsAuthenticated, useAuthStore } from "../../stores/authStore";
import { loginPathFor } from "../../lib/safeNext";

interface ProtectedRouteProps {
  children: ReactNode;
}

export function ProtectedRoute({ children }: ProtectedRouteProps) {
  const { t } = useTranslation();
  const isLoading = useAuthStore((s) => s.isLoading);
  const isAuthenticated = useAuthStore(selectIsAuthenticated);
  const location = useLocation();

  if (isLoading) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)]">
        <div
          className="h-10 w-10 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent"
          role="status"
          aria-label={t("common.loading")}
        />
      </div>
    );
  }

  if (!isAuthenticated) {
    // AF-030: the page she wanted rides along, so sign-in brings her back.
    return <Navigate to={loginPathFor(`${location.pathname}${location.search}`)} replace />;
  }

  return <>{children}</>;
}
