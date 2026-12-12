// SPDX-License-Identifier: AGPL-3.0-or-later

import { useTranslation } from "react-i18next";
import { MonitorUp, RefreshCw, ScreenShareOff } from "lucide-react";
import { cn } from "@/lib/utils";

export interface ScreenSharingBannerProps {
  onChange: () => void;
  onStop: () => void;
  className?: string;
}

/** Teacher-only bar shown while their screen is shared. Never shows the screen itself. */
export function ScreenSharingBanner({ onChange, onStop, className }: ScreenSharingBannerProps) {
  const { t } = useTranslation();
  return (
    <div
      role="status"
      data-testid="screen-sharing-banner"
      className={cn(
        "flex flex-wrap items-center gap-2 rounded-xl bg-primary px-3 py-2 text-sm text-primary-foreground shadow-md",
        className,
      )}
    >
      <span className="inline-flex items-center gap-2 font-medium">
        <span className="size-2 animate-pulse rounded-full bg-[var(--color-gold)]" aria-hidden />
        <MonitorUp className="size-4" aria-hidden />
        {t("liveSession.screenShare.youAreSharing")}
      </span>
      <div className="ms-auto flex items-center gap-2">
        <button
          type="button"
          onClick={onChange}
          className="inline-flex min-h-8 items-center gap-1.5 rounded-lg bg-white/15 px-3 font-medium hover:bg-white/25 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-white"
        >
          <RefreshCw className="size-3.5" aria-hidden />
          {t("liveSession.screenShare.change")}
        </button>
        <button
          type="button"
          onClick={onStop}
          className="inline-flex min-h-8 items-center gap-1.5 rounded-lg bg-white px-3 font-semibold text-primary hover:bg-white/90 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-white"
        >
          <ScreenShareOff className="size-3.5" aria-hidden />
          {t("liveSession.screenShare.stopShort")}
        </button>
      </div>
    </div>
  );
}
