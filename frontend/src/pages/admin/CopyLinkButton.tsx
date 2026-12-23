// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-066: «نسخ الرابط» for a help-video link. Says «تم النسخ» for a moment;
// when the browser refuses the clipboard, shows the link in a field to copy
// by hand (selected on focus). Meant for a wrapping flex row: the field
// takes a line of its own.

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, Link2 } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { copyText } from "../../lib/clipboard";

export function CopyLinkButton({
  link,
  label,
  ariaLabel,
  variant = "outline",
  testId,
}: {
  link: string;
  label: string;
  ariaLabel?: string;
  variant?: "outline" | "primary" | "ghost";
  testId?: string;
}) {
  const { t } = useTranslation();
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  const timer = useRef<number | undefined>(undefined);

  // A new link (other ticks) starts again.
  useEffect(() => {
    setState("idle");
  }, [link]);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  async function copy() {
    window.clearTimeout(timer.current);
    if (await copyText(link)) {
      setState("copied");
      timer.current = window.setTimeout(() => setState("idle"), 2500);
    } else {
      setState("failed");
    }
  }

  return (
    <>
      <Button type="button" size="xs" variant={variant} onClick={() => void copy()} aria-label={ariaLabel} data-testid={testId}>
        {state === "copied" ? <Check aria-hidden /> : <Link2 aria-hidden />}
        {state === "copied" ? t("help.admin.links.copied") : label}
      </Button>
      <span className="sr-only" aria-live="polite">
        {state === "copied" ? t("help.admin.links.copied") : ""}
      </span>
      {state === "failed" ? (
        <label className="block basis-full space-y-1 text-xs" role="alert">
          <span className="block text-red-700">{t("help.admin.links.copyFailed")}</span>
          <input
            readOnly
            value={link}
            dir="ltr"
            onFocus={(e) => e.currentTarget.select()}
            className="h-9 w-full rounded-lg border border-[var(--input)] bg-[var(--color-surface)] px-2 font-mono text-xs outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)]"
            data-testid={testId ? `${testId}-manual` : undefined}
          />
        </label>
      ) : null}
    </>
  );
}
