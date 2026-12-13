// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase A (study R12, D17, D18): the university e-mail step of sign-up.
// Comes after the name step (AF-017) and the profile step with the
// institution choice (AF-020/AF-023). The student types an address on her
// institution's domain, receives a six-digit code there and enters it; the app
// stays closed (UniversityEmailGuard) until the server says she is verified.

import { useEffect, useState, type FormEvent } from "react";
import { Navigate, useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "../../components/ui/Button";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { navigateAfterAuth } from "../../lib/safeNext";
import { normalizeUserFromApi } from "../../lib/profileDetails";
import { universityEmailKeys } from "../../lib/queryKeys";
import { useAuthStore } from "../../stores/authStore";
import {
  normalizeCodeInput,
  secondsUntil,
  universityEmailError,
  universityEmailErrorKey,
  useRequestUniversityCode,
  useUniversityEmailStatus,
  useVerifyUniversityCode,
  type UniversityEmailStatus,
} from "../../data/universityEmail";

const inputClass =
  "w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 py-3 text-base text-[var(--color-text)] focus:border-[var(--color-primary)] focus:outline-none";
const labelClass = "mb-1 block text-sm font-medium text-[var(--color-text)]";

/** Ticks every second while `active` (the resend countdown). */
function useNow(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [active]);
  return now;
}

/** Left-to-right isolate, so an address keeps its order inside Arabic text. */
function ltr(text: string): string {
  return `⁦${text}⁩`;
}

export function UniversityEmailPage() {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const user = useAuthStore((s) => s.user);
  const setUser = useAuthStore((s) => s.setUser);
  const loadUser = useAuthStore((s) => s.loadUser);
  const required = user?.university_email_required === true;

  const status = useUniversityEmailStatus(required);
  const [emailDraft, setEmailDraft] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const [editingEmail, setEditingEmail] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // A `retry_after` from the server when its clock says "too soon".
  const [resendAtOverride, setResendAtOverride] = useState<string | null>(null);

  const data = status.data;
  const pending = data?.pending ?? null;
  const stage: "email" | "code" = pending && !editingEmail ? "code" : "email";
  const email = emailDraft ?? data?.email ?? pending?.email ?? "";
  const resendAt = resendAtOverride ?? data?.resend_at ?? null;
  const ticking = !!resendAt && Date.parse(resendAt) > Date.now();
  const now = useNow(ticking);
  const waitSeconds = secondsUntil(resendAt, now);

  const showError = (err: unknown) => {
    const info = universityEmailError(err);
    let text = t(universityEmailErrorKey(err));
    if (info.code === "code_wrong" && info.attemptsLeft !== null) {
      text = `${text} · ${t("universityEmail.attemptsLeft", { count: info.attemptsLeft })}`;
    }
    if (info.code === "resend_too_soon" && info.retryAfter !== null) {
      setResendAtOverride(new Date(Date.now() + info.retryAfter * 1000).toISOString());
    }
    if (
      info.code === "code_expired" ||
      info.code === "too_many_attempts" ||
      info.code === "code_used" ||
      info.code === "no_code"
    ) {
      // The code is dead: read the state again (the page then offers a new one).
      void queryClient.invalidateQueries({ queryKey: universityEmailKeys.mine() });
    }
    if (info.code === "not_required" || info.code === "already_verified") {
      // The server no longer asks (switch off, domains removed, confirmed by
      // the admin): read the account again; the guard lets her in.
      void loadUser();
    }
    setError(text);
  };

  const request = useRequestUniversityCode({
    onSuccess: (next: UniversityEmailStatus) => {
      queryClient.setQueryData(universityEmailKeys.mine(), next);
      setResendAtOverride(null);
      setEditingEmail(false);
      setCode("");
      setError(null);
    },
    onError: (_message, err) => showError(err),
  });
  const verify = useVerifyUniversityCode({
    onSuccess: (next) => {
      setUser(normalizeUserFromApi(next));
      if (!navigateAfterAuth(navigate)) navigate("/", { replace: true });
    },
    onError: (_message, err) => showError(err),
  });

  if (!user) return null;
  if (!required) return <Navigate to="/" replace />;

  const domains = data?.domains ?? [];
  const separator = (i18n.language || "ar").startsWith("ar") ? "، " : ", ";
  const institutionName =
    data?.institution &&
    ((i18n.language || "ar").startsWith("ar")
      ? data.institution.name_ar
      : data.institution.name_en || data.institution.name_ar);

  function sendCode(e?: FormEvent) {
    e?.preventDefault();
    if (request.isPending || waitSeconds > 0) return;
    const value = email.trim();
    if (!value) {
      setError(t("universityEmail.errors.invalid_email"));
      return;
    }
    setError(null);
    request.mutate(value);
  }

  function confirm(e: FormEvent) {
    e.preventDefault();
    if (verify.isPending) return;
    if (code.length !== 6) {
      setError(t("universityEmail.errors.invalid_code"));
      return;
    }
    setError(null);
    verify.mutate(code);
  }

  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] px-4 py-10">
      <div
        className="relative w-full max-w-lg min-w-0 rounded-2xl bg-[var(--color-surface)] p-6 shadow-md sm:p-8"
        style={{ fontFamily: "var(--font-ui)" }}
        data-testid="university-email-step"
      >
        <div className="absolute end-4 top-4">
          <LanguageSwitcher compact />
        </div>

        <h1
          className="mt-6 text-center text-2xl font-bold text-[var(--color-text)] sm:mt-0"
          style={{ fontFamily: "var(--font-quran)" }}
        >
          {t("universityEmail.title")}
        </h1>
        <p className="mt-2 text-center text-sm text-[var(--color-text-muted)]">{t("universityEmail.subtitle")}</p>
        {institutionName ? (
          <p className="mt-2 text-center text-sm font-medium text-[var(--color-text)]" data-testid="university-email-institution">
            {t("universityEmail.institution", { name: institutionName })}
          </p>
        ) : null}

        {status.isError ? (
          <div className="mt-6 text-center">
            <p className="text-sm text-red-600" role="alert">
              {t("universityEmail.loadError")}
            </p>
            <Button type="button" variant="outline" className="mt-3" onClick={() => void status.refetch()}>
              {t("universityEmail.retry")}
            </Button>
          </div>
        ) : stage === "email" ? (
          <form onSubmit={sendCode} className="mt-6 space-y-4" data-testid="university-email-form">
            <div>
              <label htmlFor="university-email" className={labelClass}>
                {t("universityEmail.emailLabel")}
              </label>
              <input
                id="university-email"
                type="email"
                dir="ltr"
                inputMode="email"
                autoComplete="email"
                value={email}
                placeholder={domains[0] ? t("universityEmail.emailPlaceholder", { domain: domains[0] }) : undefined}
                onChange={(e) => setEmailDraft(e.target.value)}
                className={inputClass}
                style={{ textAlign: "left" }}
              />
              {domains.length > 0 ? (
                <p className="mt-1 break-words text-xs text-[var(--color-text-muted)]" data-testid="university-email-hint">
                  {t("universityEmail.domainHint", { domains: domains.map((d) => ltr(`@${d}`)).join(separator) })}
                </p>
              ) : null}
            </div>
            {error ? (
              <p className="text-center text-sm text-red-600" role="alert">
                {error}
              </p>
            ) : null}
            <Button
              type="submit"
              variant="primary"
              fullWidth
              loading={request.isPending}
              disabled={!data || waitSeconds > 0}
            >
              {waitSeconds > 0 ? t("universityEmail.resendIn", { seconds: waitSeconds }) : t("universityEmail.send")}
            </Button>
            {pending ? (
              <Button type="button" variant="ghost" fullWidth onClick={() => setEditingEmail(false)}>
                {t("universityEmail.codeLabel")}
              </Button>
            ) : null}
          </form>
        ) : (
          <form onSubmit={confirm} className="mt-6 space-y-4" data-testid="university-code-form">
            <p className="break-words text-sm text-[var(--color-text)]" data-testid="university-email-sent">
              {t("universityEmail.sentTo", { email: ltr(pending?.email ?? email) })}
            </p>
            <div>
              <label htmlFor="university-code" className={labelClass}>
                {t("universityEmail.codeLabel")}
              </label>
              <input
                id="university-code"
                type="text"
                dir="ltr"
                inputMode="numeric"
                autoComplete="one-time-code"
                maxLength={6}
                value={code}
                onChange={(e) => setCode(normalizeCodeInput(e.target.value))}
                className={`${inputClass} text-center font-mono text-2xl tracking-[0.4em]`}
              />
              <p className="mt-1 text-xs text-[var(--color-text-muted)]">
                {t("universityEmail.codeHelp", { minutes: data?.code_ttl_minutes ?? 10 })}
              </p>
            </div>
            {error ? (
              <p className="text-center text-sm text-red-600" role="alert">
                {error}
              </p>
            ) : null}
            <Button type="submit" variant="primary" fullWidth loading={verify.isPending}>
              {t("universityEmail.confirm")}
            </Button>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <Button
                type="button"
                variant="ghost"
                size="sm"
                disabled={waitSeconds > 0 || request.isPending}
                onClick={() => sendCode()}
                data-testid="university-email-resend"
              >
                {waitSeconds > 0 ? t("universityEmail.resendIn", { seconds: waitSeconds }) : t("universityEmail.resend")}
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={() => {
                  setEditingEmail(true);
                  setError(null);
                }}
              >
                {t("universityEmail.changeEmail")}
              </Button>
            </div>
            {data ? (
              <p className="text-center text-xs text-[var(--color-text-muted)]">
                {t("universityEmail.codesLeft", { count: data.codes_left_today })}
              </p>
            ) : null}
          </form>
        )}

        <p className="mt-6 text-center text-xs text-[var(--color-text-muted)]">{t("universityEmail.helpNoCode")}</p>
      </div>
    </div>
  );
}
