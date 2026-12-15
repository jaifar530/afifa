// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-035 (plan 5.5, 5.6): before Google's own screen for the Meet permission,
// Afifa's explanation (Google requires one), then, while Google has not
// approved the app (`google_verified` off), the warning step with a picture
// of Google's warning page (a placeholder until live test T2) and, where a
// pasted link is possible, the quiet «أفضّل لصق رابطي الآن».

import { useTranslation } from "react-i18next";
import { ImageIcon } from "lucide-react";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";

export type MeetConsentStep = null | "explain" | "unverified";

export function MeetConsentModals({
  step,
  setStep,
  verified,
  onGoToGoogle,
  onPreferPaste,
}: {
  step: MeetConsentStep;
  setStep: (step: MeetConsentStep) => void;
  /** `google_verified`: no warning step. */
  verified: boolean;
  /** Opens Google's popup: must run inside her press. */
  onGoToGoogle: () => void;
  /** Row B instead (the picker); absent elsewhere. */
  onPreferPaste?: () => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <Modal open={step === "explain"} title={t("meetLink.explainTitle")} onClose={() => setStep(null)}>
        <div className="space-y-3 text-sm leading-relaxed text-[var(--color-text)]" data-testid="meet-explain">
          <p>{t("meetLink.explainBody")}</p>
          <p className="text-[var(--color-text-muted)]">{t("meetLink.explainDisconnect")}</p>
        </div>
        <div className="mt-6 flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setStep(null)}>
            {t("common.cancel")}
          </Button>
          <Button
            type="button"
            onClick={() => (verified ? onGoToGoogle() : setStep("unverified"))}
            data-testid="meet-explain-continue"
          >
            {verified ? t("meetLink.goToGoogle") : t("meetLink.continue")}
          </Button>
        </div>
      </Modal>

      <Modal open={step === "unverified"} title={t("meetLink.unverifiedTitle")} onClose={() => setStep(null)}>
        <div className="space-y-3 text-sm leading-relaxed text-[var(--color-text)]" data-testid="meet-unverified">
          <p>{t("meetLink.unverifiedBody")}</p>
          {/* The picture of Google's warning page is taken in live test T2 (plan 5.5). */}
          <figure
            className="flex min-h-32 flex-col items-center justify-center gap-2 rounded-xl border border-dashed border-gray-300 bg-gray-50 p-4 text-center"
            data-testid="meet-unverified-screenshot"
          >
            <ImageIcon className="size-8 text-[var(--color-text-muted)]" aria-hidden />
            <figcaption className="text-xs text-[var(--color-text-muted)]">{t("meetLink.screenshotPlaceholder")}</figcaption>
          </figure>
          {onPreferPaste ? (
            <button
              type="button"
              className="text-sm font-medium text-[var(--color-primary)] underline-offset-2 hover:underline"
              onClick={() => {
                setStep(null);
                onPreferPaste();
              }}
              data-testid="meet-prefer-paste"
            >
              {t("meetLink.preferPaste")}
            </button>
          ) : null}
        </div>
        <div className="mt-6 flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setStep(null)}>
            {t("common.cancel")}
          </Button>
          <Button type="button" onClick={onGoToGoogle} data-testid="meet-unverified-continue">
            {t("meetLink.goToGoogle")}
          </Button>
        </div>
      </Modal>
    </>
  );
}
