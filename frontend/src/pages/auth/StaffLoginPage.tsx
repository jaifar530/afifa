// SPDX-License-Identifier: AGPL-3.0-or-later

import { useEffect, useState } from "react";
import { Link, useNavigate, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { api } from "../../lib/api";
import { staffLoginErrorKind, type StaffLoginErrorKind } from "../../lib/registerErrors";
import { encodeNext, finishAuthNavigation, safeNext, stashShareNext } from "../../lib/safeNext";
import { useAuthStore } from "../../stores/authStore";
import type { AuthResponse } from "../../types";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { AuthBrandHeader } from "../../components/auth/AuthBrandHeader";
import { detectBrowserTimezone } from "../../lib/sessionTime";

/** Keeps the page out of search engines while it is open. */
function useNoIndex() {
  useEffect(() => {
    const meta = document.createElement("meta");
    meta.name = "robots";
    meta.content = "noindex";
    document.head.appendChild(meta);
    return () => {
      meta.remove();
    };
  }, []);
}

/**
 * Password sign-in for the super admin (AF-031: «دخول مدير النظام»; platform
 * staff sign in with Google on /login). It is not linked from any page; the
 * backend allows passwords only for the roles in `PASSWORD_LOGIN_ROLES` and
 * limits failed attempts.
 */
export function StaffLoginPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const login = useAuthStore((s) => s.login);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<StaffLoginErrorKind | null>(null);
  const [searchParams] = useSearchParams();
  const next = safeNext(searchParams.get("next"));

  useNoIndex();

  // AF-030: like /login, keep `?next=` (e.g. a join link) for after sign-in.
  useEffect(() => {
    stashShareNext(searchParams.get("next"));
  }, [searchParams]);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (loading) return;
    setError(null);
    setLoading(true);
    try {
      const res = await api.request<AuthResponse>({
        method: "post",
        url: "auth/login",
        data: {
          email: email.trim(),
          password,
          timezone: detectBrowserTimezone(),
        },
      });
      const body = res.data;
      if (!body?.token || !body?.user) {
        setError("failed");
        return;
      }
      login(body.token, body.user);
      finishAuthNavigation(navigate, body.user);
    } catch (err) {
      setError(staffLoginErrorKind(err));
    } finally {
      setLoading(false);
    }
  }

  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] px-4 py-10">
      <div
        className="relative w-full max-w-md rounded-2xl bg-[var(--color-surface)] p-8 shadow-md"
        style={{ fontFamily: "var(--font-ui)" }}
      >
        <div className="absolute end-4 top-4">
          <LanguageSwitcher compact />
        </div>
        <AuthBrandHeader subtitle={t("auth.staffLogin.title")} subtitleClassName="mt-4" />

        <form onSubmit={handleSubmit} className="mt-6 space-y-5">
          <Input
            label={t("auth.email")}
            name="email"
            type="email"
            autoComplete="username"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            required
          />
          <Input
            label={t("auth.password")}
            name="password"
            type="password"
            autoComplete="current-password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            required
          />
          <p className="-mt-2 text-end text-sm">
            <Link to="/forgot-password" className="font-medium text-[var(--color-primary)] hover:underline">
              {t("auth.login.forgotLink")}
            </Link>
          </p>

          {error === "unauthorized" ? (
            // The backend gives one answer for a wrong password and for an
            // account that signs in with Google, so both messages are shown.
            <div className="space-y-1 text-center text-sm text-red-600" role="alert" data-testid="staff-login-use-google">
              <p>{t("auth.loginFailed")}</p>
              <p>
                {t("auth.errors.useGoogleLoginStaff")}{" "}
                <Link
                  to={next ? `/login?next=${encodeNext(next)}` : "/login"}
                  className="font-semibold text-[var(--color-primary)] hover:underline"
                >
                  {t("auth.login.label")}
                </Link>
              </p>
            </div>
          ) : error ? (
            <p className="text-center text-sm text-red-600" role="alert">
              {error === "tooMany" ? t("auth.errors.tooManyAttempts") : t("auth.loginFailed")}
            </p>
          ) : null}

          <Button type="submit" variant="primary" size="lg" fullWidth loading={loading}>
            {t("auth.enterButton")}
          </Button>
        </form>
      </div>
    </div>
  );
}
