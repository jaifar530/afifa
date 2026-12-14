// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-007: the teacher's record button in the live session dock. Idle: «تسجيل»
// (a red dot). Recording: «إيقاف التسجيل» with the elapsed time.

import { forwardRef, type ButtonHTMLAttributes } from "react";
import { useTranslation } from "react-i18next";
import { Circle, Loader2, Square } from "lucide-react";
import { recordLabelKey } from "@/lib/recordingFormat";
import { cn } from "@/lib/utils";

export interface RecordButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children"> {
  /** A recording of this session is running. */
  recording: boolean;
  /** A start or stop request is on its way (or the recording is finishing). */
  busy?: boolean;
  /** Shown next to the icon while recording, e.g. `12:04`. */
  elapsedLabel?: string;
}

/** Forwards its ref so it can sit inside a tooltip trigger. */
export const RecordButton = forwardRef<HTMLButtonElement, RecordButtonProps>(function RecordButton(
  { recording, busy = false, elapsedLabel, className, disabled, ...rest },
  ref,
) {
  const { t } = useTranslation();
  const label = t(recordLabelKey(recording, busy));
  return (
    <button
      ref={ref}
      type="button"
      aria-label={label}
      aria-pressed={recording}
      aria-busy={busy || undefined}
      data-testid="record-button"
      data-recording={recording ? "true" : "false"}
      disabled={disabled || busy}
      className={cn(
        className,
        // Wider while recording, to fit the elapsed time beside the icon.
        recording &&
          "size-auto h-11 min-w-11 grid-flow-col gap-1.5 bg-[#C62828] px-3 text-white hover:bg-[#B71C1C]",
      )}
      {...rest}
    >
      {busy ? (
        <Loader2 className="size-[18px] animate-spin" strokeWidth={2} aria-hidden />
      ) : recording ? (
        <Square className="size-[14px] fill-current" strokeWidth={2} aria-hidden />
      ) : (
        <Circle className="size-[18px] fill-[#E53935] text-[#E53935]" strokeWidth={2} aria-hidden />
      )}
      {recording && elapsedLabel ? (
        <span className="text-[13px] font-semibold tabular-nums" data-testid="record-elapsed" dir="ltr">
          {elapsedLabel}
        </span>
      ) : null}
    </button>
  );
});
