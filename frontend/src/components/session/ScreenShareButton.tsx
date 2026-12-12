// SPDX-License-Identifier: AGPL-3.0-or-later

import { forwardRef, type ButtonHTMLAttributes } from "react";
import { useTranslation } from "react-i18next";
import { ScreenShare, ScreenShareOff } from "lucide-react";
import { cn } from "@/lib/utils";

export interface ScreenShareButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  active: boolean;
}

/**
 * Teacher's dock button. Active uses brand blue (green means mic/live).
 * Forwards its ref so it can sit inside a tooltip trigger.
 */
export const ScreenShareButton = forwardRef<HTMLButtonElement, ScreenShareButtonProps>(
  function ScreenShareButton({ active, className, ...rest }, ref) {
    const { t } = useTranslation();
    const label = active ? t("liveSession.screenShare.stop") : t("liveSession.screenShare.start");
    return (
      <button
        ref={ref}
        type="button"
        aria-label={label}
        aria-pressed={active}
        data-testid="screen-share-button"
        className={cn(className, active && "bg-primary text-white hover:bg-[var(--color-primary-hover)]")}
        {...rest}
      >
        {active ? (
          <ScreenShareOff className="size-[19px]" strokeWidth={2} aria-hidden />
        ) : (
          <ScreenShare className="size-[19px]" strokeWidth={2} aria-hidden />
        )}
      </button>
    );
  },
);
