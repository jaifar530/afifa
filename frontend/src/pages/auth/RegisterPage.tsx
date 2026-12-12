// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useState, useEffect, useRef } from "react";
import { Link, useLocation, useNavigate, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import axios from "axios";
import { finishAuthNavigation, safeNext, stashShareNext } from "../../lib/safeNext";
import { selectIsAuthenticated, useAuthStore } from "../../stores/authStore";
import { GoogleSignInButton } from "../../components/auth/GoogleSignInButton";
import {
  GoogleAuthSection,
  GoogleUnavailableNotice,
} from "../../components/auth/GoogleAuthSection";
import { AuthBrandHeader } from "../../components/auth/AuthBrandHeader";
import { Button } from "../../components/ui/Button";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { googleErrorKey } from "../../lib/registerErrors";

type RegisterLocationState = {
  googleCredential?: string;
};

/** A signed-in visitor who arrives with `?next=` goes straight there. */
function useRedirectIfSignedIn() {
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const isLoading = useAuthStore((s) => s.isLoading);
  const isAuthenticated = useAuthStore(selectIsAuthenticated);
  const done = useRef(false);
  useEffect(() => {
    if (done.current || isLoading) return;
    done.current = true;
    if (!isAuthenticated) return;
    const next = safeNext(searchParams.get("next"));
    if (next) navigate(next, { replace: true });
  }, [isLoading, isAuthenticated, navigate, searchParams]);
}

/**
 * Sign-up: students only, with Google (AF-022: there is no account-type
 * choice; the system admin makes someone a teacher). There is no e-mail and
 * password form. A Google sign-in from /login for someone without an account
 * comes back here (`?google=1`) to confirm a new student account.
 */
export function RegisterPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const location = useLocation();
  const [searchParams] = useSearchParams();
  const loginWithGoogle = useAuthStore((s) => s.loginWithGoogle);
  const pendingGoogleCredential =
    (location.state as RegisterLocationState | null)?.googleCredential ?? null;
  const fromGoogleRolePrompt = searchParams.get("google") === "1" && Boolean(pendingGoogleCredential);

  const [loading, setLoading] = useState(false);
  const [googleError, setGoogleError] = useState<string | null>(null);
  const googleSignupStarted = useRef(false);
  // AF-019 (S7), AF-022: everyone who registers is a student.
  const role = "student" as const;

  useEffect(() => {
    stashShareNext(searchParams.get("next"));
  }, [searchParams]);

  useRedirectIfSignedIn();

  async function completeGoogleSignup() {
    if (!fromGoogleRolePrompt || !pendingGoogleCredential || loading) return;
    if (googleSignupStarted.current) return;
    googleSignupStarted.current = true;
    setGoogleError(null);
    setLoading(true);
    try {
      const data = await loginWithGoogle(pendingGoogleCredential, role);
      navigate(location.pathname, { replace: true, state: {} });
      finishAuthNavigation(navigate, data.user);
    } catch (err) {
      googleSignupStarted.current = false;
      const code = axios.isAxiosError(err)
        ? (err.response?.data as { error?: string } | undefined)?.error
        : undefined;
      setGoogleError(t(googleErrorKey(code)));
    } finally {
      setLoading(false);
    }
  }

  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] px-4 py-10">
      <div
        className="relative w-full max-w-[480px] rounded-2xl bg-[var(--color-surface)] p-8 shadow-md"
        style={{ fontFamily: "var(--font-ui)" }}
      >
        <div className="absolute end-4 top-4">
          <LanguageSwitcher compact />
        </div>
        <AuthBrandHeader subtitle={t("auth.newAccountSubtitle")} />

        {fromGoogleRolePrompt ? (
          <p
            className="mt-4 rounded-lg border border-[var(--color-primary)]/20 bg-[var(--color-primary)]/5 px-3 py-2 text-sm text-[var(--color-text)]"
            role="status"
          >
            {t("auth.googleCreateStudent")}
          </p>
        ) : null}

        <p className="mt-4 text-sm text-[var(--color-text-muted)]" data-testid="staff-invite-note">
          {t("auth.staffAddedByAdmin")}
        </p>


        {googleError ? (
          <p className="mt-3 text-center text-sm text-red-600" role="alert">
            {googleError}
          </p>
        ) : null}

        {fromGoogleRolePrompt ? (
          <div className="mt-5 space-y-5">
            <Button
              type="button"
              variant="primary"
              fullWidth
              loading={loading}
              onClick={() => void completeGoogleSignup()}
            >
              {t("auth.createAccount")}
            </Button>
          </div>
        ) : (
          <GoogleAuthSection fallback={<GoogleUnavailableNotice />}>
            <div className="mt-6">
              <GoogleSignInButton role={role} />
            </div>
          </GoogleAuthSection>
        )}

        <p className="mt-6 text-center text-sm text-[var(--color-text-muted)]">
          {t("auth.hasAccount")}{" "}
          <Link to="/login" className="font-semibold text-[var(--color-primary)] hover:underline">
            {t("auth.login.label")}
          </Link>
        </p>
      </div>
    </div>
  );
}
