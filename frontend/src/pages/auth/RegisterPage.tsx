// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useState, useEffect, useRef } from "react";
import { Link, useLocation, useNavigate, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import axios from "axios";
import { finishAuthNavigation, safeNext, stashShareNext } from "../../lib/safeNext";
import { selectIsAuthenticated, useAuthStore } from "../../stores/authStore";
import { RoleChoiceCards } from "../../components/auth/RoleChoiceCards";
import { GoogleSignInButton } from "../../components/auth/GoogleSignInButton";
import {
  GoogleAuthSection,
  GoogleUnavailableNotice,
} from "../../components/auth/GoogleAuthSection";
import { AuthBrandHeader } from "../../components/auth/AuthBrandHeader";
import { Button } from "../../components/ui/Button";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { googleErrorKey } from "../../lib/registerErrors";
import { usePublicConfig } from "../../lib/publicConfig";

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
 * Sign-up: choose student or teacher, then continue with Google. There is no
 * e-mail and password form. A Google sign-in from /login for someone without
 * an account comes back here (`?google=1`) to pick the role.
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

  const [role, setRole] = useState<"student" | "teacher" | null>(
    fromGoogleRolePrompt ? null : "student",
  );
  const [loading, setLoading] = useState(false);
  const [googleError, setGoogleError] = useState<string | null>(null);
  const googleSignupStarted = useRef(false);
  // AF-019 (S7): while teacher sign-up is closed, everyone who registers is a
  // student and there is no role to choose; the admin adds teachers.
  const config = usePublicConfig();
  const teacherSignup = config?.teacher_signup === true;
  const effectiveRole: "student" | "teacher" | null = teacherSignup ? role : "student";

  useEffect(() => {
    stashShareNext(searchParams.get("next"));
  }, [searchParams]);

  useRedirectIfSignedIn();

  async function completeGoogleSignup() {
    if (!fromGoogleRolePrompt || !pendingGoogleCredential || !effectiveRole || loading) return;
    if (googleSignupStarted.current) return;
    googleSignupStarted.current = true;
    setGoogleError(null);
    setLoading(true);
    try {
      const data = await loginWithGoogle(pendingGoogleCredential, effectiveRole);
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
            {teacherSignup ? t("auth.googleChooseRole") : t("auth.googleCreateStudent")}
          </p>
        ) : null}

        {!teacherSignup ? (
          <p className="mt-4 text-sm text-[var(--color-text-muted)]" data-testid="staff-invite-note">
            {t("auth.staffAddedByAdmin")}
          </p>
        ) : null}

        {teacherSignup ? (
        <fieldset className="mt-6 space-y-2">
          <legend
            id="register-account-type-legend"
            className="mb-2 text-sm font-medium text-[var(--color-text)]"
          >
            {t("auth.accountType")}
          </legend>
          <RoleChoiceCards
            selected={role}
            onSelect={setRole}
            legendId="register-account-type-legend"
          />
        </fieldset>
        ) : null}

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
              disabled={!effectiveRole}
              onClick={() => void completeGoogleSignup()}
            >
              {t("auth.createAccount")}
            </Button>
          </div>
        ) : (
          <GoogleAuthSection fallback={<GoogleUnavailableNotice />}>
            <div className="mt-6">
              <GoogleSignInButton
                role={effectiveRole ?? undefined}
                roleReady={config != null && effectiveRole != null}
              />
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
