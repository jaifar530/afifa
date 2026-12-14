// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-007: the red bar everyone in a live session sees while it is recorded.
// Driven by LiveKit's own room flag, so people who join late see it at once.

import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";

export interface RecordingBannerProps {
  /** The room is being recorded (`room.isRecording`). */
  active: boolean;
  className?: string;
}

export function RecordingBanner({ active, className }: RecordingBannerProps) {
  const { t } = useTranslation();
  if (!active) return null;
  return (
    <div
      role="status"
      aria-live="polite"
      data-testid="recording-banner"
      className={cn(
        "flex w-full shrink-0 items-center justify-center gap-2 bg-[#C62828] px-3 py-1.5 text-center text-sm font-semibold text-white",
        className,
      )}
    >
      <span className="size-2 shrink-0 animate-pulse rounded-full bg-white motion-reduce:animate-none" aria-hidden />
      {/* The text starts with its own dot; the pulsing one above is decoration. */}
      <span>{t("recording.banner").replace(/^●\s*/, "")}</span>
    </div>
  );
}
