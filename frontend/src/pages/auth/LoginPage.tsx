// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { stashShareNext } from "../../lib/safeNext";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { GoogleSignInButton } from "../../components/auth/GoogleSignInButton";
import {
  GoogleAuthSection,
  GoogleUnavailableNotice,
} from "../../components/auth/GoogleAuthSection";
import { AuthBrandHeader } from "../../components/auth/AuthBrandHeader";

/**
 * Sign-in for students and teachers: Google only. Staff sign in with a
 * password at /staff-login, which no page links to.
 */
export function LoginPage() {
  const { t } = useTranslation();
  const [searchParams] = useSearchParams();

  useEffect(() => {
    stashShareNext(searchParams.get("next"));
  }, [searchParams]);

  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] px-4 py-10">
      <div
        className="relative w-full max-w-md rounded-2xl bg-[var(--color-surface)] p-8 shadow-md"
        style={{ fontFamily: "var(--font-ui)" }}
      >
        <div className="absolute end-4 top-4">
          <LanguageSwitcher compact />
        </div>
        <AuthBrandHeader subtitle={t("auth.loginTitle")} subtitleClassName="mt-4" />

        <GoogleAuthSection fallback={<GoogleUnavailableNotice />}>
          <div className="mt-6">
            <GoogleSignInButton />
          </div>
        </GoogleAuthSection>

        <p className="mt-6 text-center text-sm text-[var(--color-text-muted)]">
          {t("auth.noAccount")}{" "}
          <Link to="/register" className="font-semibold text-[var(--color-primary)] hover:underline">
            {t("auth.register.label")}
          </Link>
        </p>
      </div>
    </div>
  );
}
