// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-058: the analytics consent banner of the app (the static pages have the same one in
// deploy/afifa/landing/site/landing/consent.js; both keep the choice under one localStorage key).
// Shown until the visitor chooses, and again from the profile menu «خيارات الإحصاءات».
// Never shown in a live room or the demo room, nor on a host where analytics does not run.

import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { useLocation } from "react-router-dom";
import {
  analyticsAllowedHere,
  isLiveRoute,
  onConsentSettingsOpen,
  readConsent,
  setConsent,
  subscribeConsent,
  type Consent,
} from "../../lib/analytics";

export function ConsentBanner() {
  const { t, i18n } = useTranslation();
  const { pathname } = useLocation();
  const consent = useSyncExternalStore(subscribeConsent, readConsent, () => null);
  const [reopened, setReopened] = useState(false);
  const firstButton = useRef<HTMLButtonElement>(null);
  const allowed = analyticsAllowedHere();

  useEffect(() => onConsentSettingsOpen(() => setReopened(true)), []);
  useEffect(() => {
    if (reopened) firstButton.current?.focus();
  }, [reopened]);

  if (!allowed || isLiveRoute(pathname)) return null;
  if (consent && !reopened) return null;

  const isRtl = (i18n.language || "ar").split("-")[0] === "ar";
  const choose = (value: Consent) => {
    setConsent(value);
    setReopened(false);
  };
  const buttonBase =
    "min-h-11 flex-1 basis-32 rounded-xl border-2 border-[var(--color-primary)] px-4 py-2 text-sm font-bold focus-visible:outline-3 focus-visible:outline-offset-2 focus-visible:outline-[#CD9303]";

  return (
    <section
      aria-label={t("consent.regionLabel")}
      dir={isRtl ? "rtl" : "ltr"}
      data-testid="consent-banner"
      onKeyDown={(e) => {
        if (e.key === "Escape" && consent) setReopened(false);
      }}
      className="fixed inset-x-3 z-[60] mx-auto max-w-[34rem] rounded-2xl border border-gray-200 border-t-4 border-t-[#CD9303] bg-[var(--color-surface,#fff)] p-4 text-start text-sm leading-7 text-[var(--color-text)] shadow-xl"
      style={{ bottom: "max(0.75rem, env(safe-area-inset-bottom))" }}
    >
      <p className="mb-1 text-base font-bold text-[var(--color-primary)]">{t("consent.title")}</p>
      <p>
        {t("consent.text")}{" "}
        <a
          href={isRtl ? "/privacy#analytics" : "/privacy#analytics-en"}
          className="font-semibold text-[var(--color-primary)] underline underline-offset-4"
        >
          {t("consent.more")}
        </a>
      </p>
      {consent ? (
        <p className="mt-2 font-semibold text-[#8A6200]" data-testid="consent-current">
          {t(consent === "granted" ? "consent.currentGranted" : "consent.currentDenied")}
        </p>
      ) : null}
      <div className="mt-3 flex flex-wrap gap-2">
        <button
          ref={consent === "granted" ? undefined : firstButton}
          type="button"
          className={`${buttonBase} bg-[var(--color-primary)] text-white hover:opacity-90`}
          onClick={() => choose("granted")}
        >
          {t("consent.accept")}
        </button>
        <button
          ref={consent === "granted" ? firstButton : undefined}
          type="button"
          className={`${buttonBase} bg-white text-[var(--color-primary)] hover:bg-[var(--color-primary)]/5`}
          onClick={() => choose("denied")}
        >
          {t("consent.decline")}
        </button>
      </div>
    </section>
  );
}
