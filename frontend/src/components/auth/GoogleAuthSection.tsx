// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { isGoogleLoginEnabled } from "../../lib/googleAuth";

/**
 * Renders children (the Google button) only when Google login is configured.
 * `fallback` is shown instead when it is not (nothing while still checking).
 */
export function GoogleAuthSection({
  children,
  fallback = null,
}: {
  children: ReactNode;
  fallback?: ReactNode;
}) {
  const [enabled, setEnabled] = useState<boolean | null>(null);

  useEffect(() => {
    let cancelled = false;
    void isGoogleLoginEnabled().then((ok) => {
      if (!cancelled) setEnabled(ok);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  if (enabled === null) return null;
  if (!enabled) return <>{fallback}</>;
  return <>{children}</>;
}

/** Short notice for when Google sign-in is not configured on the server. */
export function GoogleUnavailableNotice() {
  const { t } = useTranslation();
  return (
    <p
      className="mt-6 rounded-lg border border-[var(--color-primary)]/20 bg-[var(--color-primary)]/5 px-3 py-3 text-center text-sm text-[var(--color-text)]"
      role="status"
    >
      {t("auth.googleUnavailable")}
    </p>
  );
}

export function AuthOrDivider() {
  const { t } = useTranslation();
  return (
    <div className="flex items-center gap-3" style={{ fontFamily: "var(--font-ui)" }}>
      <div className="h-px flex-1 bg-[#6B7280]/30" />
      <span className="text-sm text-[#6B7280]">{t("auth.or")}</span>
      <div className="h-px flex-1 bg-[#6B7280]/30" />
    </div>
  );
}
