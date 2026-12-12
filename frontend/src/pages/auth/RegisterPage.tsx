// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useState, useEffect, useMemo, useRef } from "react";
import { Link, useLocation, useNavigate, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { api } from "../../lib/api";
import {
  finishAuthNavigation,
  resolveShareTokenForRegister,
  safeNext,
  stashShareNext,
} from "../../lib/safeNext";
import { selectIsAuthenticated, useAuthStore } from "../../stores/authStore";
import type { AuthResponse } from "../../types";
import { RoleChoiceCards } from "../../components/auth/RoleChoiceCards";
import { GoogleSignInButton } from "../../components/auth/GoogleSignInButton";
import { AuthOrDivider, GoogleAuthSection } from "../../components/auth/GoogleAuthSection";
import { AuthBrandHeader } from "../../components/auth/AuthBrandHeader";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { detectBrowserTimezone } from "../../lib/sessionTime";
import { TurnstileWidget, turnstileSiteKey } from "../../components/auth/TurnstileWidget";
import {
  isValidDisplayName,
  looksLikeLinkOrEmail,
  registerErrorCode,
  registerErrorKey,
} from "../../lib/registerErrors";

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

export function RegisterPage() {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const location = useLocation();
  const [searchParams] = useSearchParams();
  const login = useAuthStore((s) => s.login);
  const loginWithGoogle = useAuthStore((s) => s.loginWithGoogle);
  const pendingGoogleCredential =
    (location.state as RegisterLocationState | null)?.googleCredential ?? null;
  const fromGoogleRolePrompt = searchParams.get("google") === "1" && Boolean(pendingGoogleCredential);

  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [role, setRole] = useState<"student" | "teacher" | null>(
    fromGoogleRolePrompt ? null : "student",
  );
  const [loading, setLoading] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [googleError, setGoogleError] = useState<string | null>(null);
  const [nameError, setNameError] = useState<string | null>(null);
  const [emailError, setEmailError] = useState<string | null>(null);
  const [captchaToken, setCaptchaToken] = useState("");
  const [captchaReset, setCaptchaReset] = useState(0);
  const honeypotRef = useRef<HTMLInputElement | null>(null);
  const googleSignupStarted = useRef(false);
  const captchaEnabled = turnstileSiteKey().length > 0;
  const lang = (i18n.resolvedLanguage || i18n.language || "ar").split("-")[0] ?? "ar";

  useEffect(() => {
    stashShareNext(searchParams.get("next"));
  }, [searchParams]);

  useEffect(() => {
    setCaptchaToken("");
  }, [lang]);

  useRedirectIfSignedIn();

  const shareToken = useMemo(
    () => resolveShareTokenForRegister(searchParams.get("next")),
    [searchParams],
  );

  async function completeGoogleSignup() {
    if (!fromGoogleRolePrompt || !pendingGoogleCredential || !role || loading) return;
    if (googleSignupStarted.current) return;
    googleSignupStarted.current = true;
    setGoogleError(null);
    setLoading(true);
    try {
      const data = await loginWithGoogle(pendingGoogleCredential, role);
      navigate(location.pathname, { replace: true, state: {} });
      finishAuthNavigation(navigate, data.user);
    } catch {
      googleSignupStarted.current = false;
      setGoogleError(t("auth.errors.invalidGoogleToken"));
    } finally {
      setLoading(false);
    }
  }

  function validate(): string | null {
    if (!role) return t("auth.chooseRoleFirst");
    if (!name.trim() || !email.trim() || !password || !confirm) {
      return t("auth.fillAll");
    }
    if (!isValidDisplayName(name)) {
      return t("auth.errors.invalidName");
    }
    if (password.length < 8) {
      return t("auth.passwordMin");
    }
    if (password !== confirm) {
      return t("auth.passwordMismatch");
    }
    return null;
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (loading) return;
    setNameError(null);
    setEmailError(null);
    const v = validate();
    if (v) {
      if (name.trim() && !isValidDisplayName(name)) setNameError(t("auth.errors.invalidName"));
      else setFormError(v);
      return;
    }
    if (!role) return;
    setFormError(null);
    setLoading(true);
    try {
      const { data } = await api.request<AuthResponse>({
        method: "post",
        url: "auth/register",
        data: {
          name: name.trim(),
          email: email.trim(),
          password,
          role,
          locale: lang,
          timezone: detectBrowserTimezone(),
          turnstile_token: captchaToken || undefined,
          website: honeypotRef.current?.value ?? "",
          ...(shareToken ? { share_token: shareToken } : {}),
        },
      });
      login(data.token, data.user);
      finishAuthNavigation(navigate, data.user);
    } catch (err) {
      setCaptchaToken("");
      setCaptchaReset((n) => n + 1);
      const code = registerErrorCode(err);
      const message = t(registerErrorKey(code));
      if (code === "invalid_name") setNameError(message);
      else if (code === "email_domain_not_allowed") setEmailError(message);
      else setFormError(message);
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
            {t("auth.googleChooseRole")}
          </p>
        ) : null}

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
              disabled={!role}
              onClick={() => void completeGoogleSignup()}
            >
              {t("auth.createAccount")}
            </Button>
          </div>
        ) : (
          <>
            <GoogleAuthSection>
              <div className="mt-6 space-y-3">
                <GoogleSignInButton role={role ?? undefined} roleReady={role != null} />
                <AuthOrDivider />
              </div>
            </GoogleAuthSection>

            <form onSubmit={handleSubmit} className="relative mt-5 space-y-5">
              <div>
                <Input
                  label={t("auth.name")}
                  name="name"
                  type="text"
                  autoComplete="name"
                  value={name}
                  onBlur={() => {
                    if (name.trim() && !isValidDisplayName(name)) {
                      setNameError(t("auth.errors.invalidName"));
                    }
                  }}
                  onChange={(e) => {
                    const next = e.target.value;
                    setName(next);
                    const trimmed = next.trim();
                    if (!trimmed) {
                      setNameError(null);
                    } else if (looksLikeLinkOrEmail(trimmed) || Array.from(trimmed).length > 60) {
                      setNameError(t("auth.errors.invalidName"));
                    } else if (isValidDisplayName(next)) {
                      setNameError(null);
                    }
                  }}
                  required
                />
                {nameError ? (
                  <p className="mt-1 text-start text-sm text-[#EF5350]" role="alert">
                    {nameError}
                  </p>
                ) : null}
              </div>
              <div>
                <Input
                  label={t("auth.email")}
                  name="email"
                  type="email"
                  autoComplete="email"
                  value={email}
                  onChange={(e) => {
                    setEmail(e.target.value);
                    if (emailError) setEmailError(null);
                  }}
                  required
                />
                {emailError ? (
                  <p className="mt-1 text-start text-sm text-[#EF5350]" role="alert">
                    {emailError}
                  </p>
                ) : null}
              </div>
              <Input
                label={t("auth.password")}
                name="password"
                type="password"
                autoComplete="new-password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                required
              />
              <Input
                label={t("auth.confirmPassword")}
                name="confirm"
                type="password"
                autoComplete="new-password"
                value={confirm}
                onChange={(e) => setConfirm(e.target.value)}
                required
              />

              {/* Honeypot for bots. Visually hidden without an offset, so RTL pages keep their width. */}
              <input
                ref={honeypotRef}
                type="text"
                name="website"
                tabIndex={-1}
                autoComplete="off"
                aria-hidden="true"
                className="pointer-events-none absolute start-0 top-0 h-px w-px overflow-hidden opacity-0"
                style={{ clipPath: "inset(50%)" }}
              />

              <TurnstileWidget
                language={lang}
                resetSignal={captchaReset}
                onToken={setCaptchaToken}
                onUnavailable={() => setFormError(t("auth.errors.captchaUnavailable"))}
              />
              {captchaEnabled && !captchaToken ? (
                <p className="text-center text-sm text-[var(--color-text-muted)]">
                  {t("auth.register.waitCaptcha")}
                </p>
              ) : null}

              {formError ? (
                <p className="text-center text-sm text-red-600" role="alert">
                  {formError}
                </p>
              ) : null}

              <Button
                type="submit"
                variant="primary"
                size="lg"
                fullWidth
                loading={loading}
                disabled={captchaEnabled && !captchaToken}
              >
                {t("auth.createAccount")}
              </Button>
            </form>
          </>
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
