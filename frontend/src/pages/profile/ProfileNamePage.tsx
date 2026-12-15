// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-017: the four-part name step. Shown before anything else to a student or
// teacher with a missing part (`name_parts_pending`); it cannot be deferred.

import { useRef } from "react";
import { Navigate, useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { navigateAfterAuth } from "../../lib/safeNext";
import { namePartsFromUser } from "../../lib/personName";
import { useAuthStore } from "../../stores/authStore";
import type { User } from "../../types";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { NamePartsForm } from "../../components/profile/NamePartsForm";
import { VideoGuideButton } from "../../components/help/VideoGuideButton";

/** Where to go once the name is saved: the demographics step, a stashed link, or home. */
export function continueAfterNameStep(
  navigate: (path: string, opts?: { replace?: boolean }) => void,
  user: User,
): void {
  if (user.profile_completion_pending) {
    navigate("/profile/complete", { replace: true });
    return;
  }
  if (!navigateAfterAuth(navigate)) {
    navigate("/", { replace: true });
  }
}

export function ProfileNamePage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const user = useAuthStore((s) => s.user);
  const setUser = useAuthStore((s) => s.setUser);
  // AF-030: once saved, the page is on its way to the next step or the
  // stashed link (a join link); the router's move is a transition, so the
  // store update renders first and must not send her home instead.
  const leaving = useRef(false);

  if (!user) {
    return null;
  }

  if (!user.name_parts_pending) {
    return leaving.current ? null : <Navigate to="/" replace />;
  }

  // The form is pre-filled from the account (Google) name only when no part is stored.
  const prefilledFromAccount =
    ![user.first_name, user.second_name, user.third_name, user.tribe_name].some((p) => p?.trim()) &&
    Boolean(user.name?.trim());

  return (
    <div className="flex min-h-screen items-center justify-center bg-[var(--color-bg)] px-4 py-10">
      <div
        className="relative w-full max-w-lg rounded-2xl bg-[var(--color-surface)] p-6 shadow-md sm:p-8"
        style={{ fontFamily: "var(--font-ui)" }}
      >
        <div className="absolute end-4 top-4 flex items-center gap-2">
          {/* AF-042: «شرح بالفيديو» (icon only beside the switcher, so the centred title stays clear). */}
          <VideoGuideButton screen="setup-name" compact />
          <LanguageSwitcher compact />
        </div>

        <h1
          className="text-center text-2xl font-bold text-[var(--color-text)]"
          style={{ fontFamily: "var(--font-quran)" }}
        >
          {t("nameParts.title")}
        </h1>
        <p className="mt-2 text-center text-sm text-[var(--color-text-muted)]">{t("nameParts.subtitle")}</p>
        {prefilledFromAccount ? (
          <p className="mt-2 text-center text-xs text-[var(--color-text-muted)]">{t("nameParts.prefillNote")}</p>
        ) : null}

        <div className="mt-6">
          <NamePartsForm
            initialValues={namePartsFromUser(user)}
            submitLabel={t("nameParts.submit")}
            fullWidthSubmit
            onSaved={(saved) => {
              leaving.current = true;
              setUser(saved);
              continueAfterNameStep(navigate, saved);
            }}
          />
        </div>
      </div>
    </div>
  );
}
