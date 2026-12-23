// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useRef, useState } from "react";
import { Navigate, useLocation, useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { api, userFacingApiError } from "../../lib/api";
import {
  markProfileDeferOpted,
  navigateAfterAuth,
  peekProfileDeferLive,
  peekShareNext,
  stashProfileDeferJoin,
  stashProfileDeferLive,
} from "../../lib/safeNext";
import { useAuthStore } from "../../stores/authStore";
import type { User } from "../../types";
import { Button } from "../../components/ui/Button";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { SUPPORT_CARD_CLEARANCE } from "../../components/support/supportButtonShown";
import {
  ProfileDetailsForm,
  useProfileDetailsState,
  useProfileDetailsValidation,
} from "../../components/profile/ProfileDetailsForm";
import { normalizeUserFromApi } from "../../lib/profileDetails";
import { VideoGuideButton } from "../../components/help/VideoGuideButton";

export function ProfileCompletePage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const location = useLocation();
  const user = useAuthStore((s) => s.user);
  const setUser = useAuthStore((s) => s.setUser);
  // AF-030: once saved, the page is on its way to the next step or the
  // stashed link (a join link); the router's move is a transition, so the
  // store update renders first and must not send her home instead.
  const leaving = useRef(false);

  const [values, setValues] = useProfileDetailsState(user);
  const { validate, payload, ready } = useProfileDetailsValidation(user, values);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});

  const deferFromState =
    location.state &&
    typeof location.state === "object" &&
    "deferLive" in location.state &&
    typeof (location.state as { deferLive?: unknown }).deferLive === "string"
      ? (location.state as { deferLive: string }).deferLive
      : null;
  const deferLive = deferFromState ?? peekProfileDeferLive();
  const hasShareNext = !!peekShareNext();
  const canDefer = !!deferLive || hasShareNext;

  if (!user) {
    return null;
  }

  if (!user.profile_completion_pending) {
    return leaving.current ? null : <Navigate to="/" replace />;
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    // AF-023: wait for the institutions list.
    if (loading || !ready) return;
    const nextErrors = validate();
    setFieldErrors(nextErrors);
    if (Object.keys(nextErrors).length > 0) return;

    setError(null);
    setLoading(true);
    try {
      const { data } = await api.request<User>({
        method: "put",
        url: "profile",
        data: payload(),
      });
      const saved = normalizeUserFromApi(data);
      leaving.current = true;
      setUser(saved);
      // AF-024: her institution has e-mail domains: the university e-mail step
      // comes next (an invitation link stays stashed for after it).
      if (saved.university_email_required) {
        navigate("/profile/university-email", { replace: true });
        return;
      }
      if (deferLive) {
        navigate(deferLive, { replace: true });
        return;
      }
      if (!navigateAfterAuth(navigate)) {
        navigate("/", { replace: true });
      }
    }     catch (err) {
      setError(userFacingApiError(err, "errors.badRequest"));
    } finally {
      setLoading(false);
    }
  }

  function handleCompleteLater() {
    markProfileDeferOpted();
    if (deferLive) {
      stashProfileDeferLive(deferLive);
      navigate(deferLive, { replace: true });
      return;
    }
    if (hasShareNext) {
      // A join link: the gate lets it through for this session (review M2).
      stashProfileDeferJoin(peekShareNext());
      if (!navigateAfterAuth(navigate)) {
        navigate("/", { replace: true });
      }
    }
  }

  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] px-4 py-10">
      <div
        className="relative w-full max-w-lg rounded-2xl bg-[var(--color-surface)] p-6 shadow-md sm:p-8"
        style={{ fontFamily: "var(--font-ui)" }}
      >
        <div className="absolute end-4 top-4 flex items-center gap-2">
          {/* AF-042: «شرح بالفيديو» (icon only beside the switcher, so the centred title stays clear). */}
          <VideoGuideButton screen="setup-profile" compact />
          <LanguageSwitcher compact />
        </div>

        <h1
          className="text-center text-2xl font-bold text-[var(--color-text)]"
          style={{ fontFamily: "var(--font-quran)" }}
        >
          {t("profile.completeTitle")}
        </h1>
        <p className="mt-2 text-center text-sm text-[var(--color-text-muted)]">
          {t("profile.completeSubtitle")}
        </p>

        <form onSubmit={(e) => void handleSubmit(e)} className="mt-6 space-y-5">
          <ProfileDetailsForm
            user={user}
            fieldErrors={fieldErrors}
            values={values}
            onChange={setValues}
          />

          {error ? (
            <p className="text-center text-sm text-red-600" role="alert">
              {error}
            </p>
          ) : null}

          <div className={SUPPORT_CARD_CLEARANCE}>
            <Button type="submit" variant="primary" fullWidth loading={loading} disabled={!ready}>
              {t("profile.submit")}
            </Button>
          </div>

          {canDefer ? (
            <Button type="button" variant="ghost" fullWidth onClick={handleCompleteLater}>
              {t("instant.completeLater")}
            </Button>
          ) : null}
        </form>
      </div>
    </div>
  );
}
