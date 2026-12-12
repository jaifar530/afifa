// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-009: "join" for a Google Meet session. Records the click through
// `join-meet` (attendance) and opens the Meet link in a new tab.

import { useState, type ComponentProps, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";
import { ExternalLink, Video } from "lucide-react";
import i18n from "../../i18n";
import { userFacingApiError } from "../../lib/api";
import { cn } from "@/lib/utils";
import { googleErrorCode, joinMeet, useInvalidateAfterMeetJoin } from "../../data/google";
import { isMeetUrl } from "../../lib/meetUrl";
import type { SessionPublic } from "../../types";
import { Button } from "../ui/Button";

type ButtonVariant = ComponentProps<typeof Button>["variant"];
type ButtonSize = ComponentProps<typeof Button>["size"];

/** Localised message for a `join-meet` error. */
export function meetJoinErrorMessage(err: unknown): string {
  const code = googleErrorCode(err);
  if (code) {
    const key = `venue.errors.${code}`;
    if (i18n.exists(key)) return i18n.t(key);
  }
  return userFacingApiError(err);
}

/** Opens only Google Meet addresses (`https://meet.google.com/...`). */
function openInNewTab(url: string) {
  if (!isMeetUrl(url)) return;
  window.open(url, "_blank", "noopener");
}

export interface MeetJoinButtonProps {
  session: Pick<SessionPublic, "id" | "meet_url">;
  /** Button text; default "انضم عبر Google Meet". */
  label?: string;
  variant?: ButtonVariant;
  size?: ButtonSize;
  fullWidth?: boolean;
  className?: string;
  /** Classes for the wrapper holding the button and its messages. */
  wrapperClassName?: string;
  /** Keep clicks from reaching a clickable parent (cards that navigate). */
  stopPropagation?: boolean;
}

export function MeetJoinButton({
  session,
  label,
  variant = "primary",
  size = "default",
  fullWidth = false,
  className,
  wrapperClassName,
  stopPropagation = false,
}: MeetJoinButtonProps) {
  const { t } = useTranslation();
  const invalidate = useInvalidateAfterMeetJoin();
  const [busy, setBusy] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [fallbackUrl, setFallbackUrl] = useState<string | null>(null);

  // The session lists and detail that feed this button select `meet_url`, so `null`
  // means the link is not created yet. A missing field just makes the click ask the API.
  const linkPending = session.meet_url === null;

  const handleClick = async () => {
    setError(null);
    // A stored link that is not a Meet address is ignored; the API is asked instead.
    const known = isMeetUrl(session.meet_url) ? session.meet_url : null;
    if (known) {
      // Open first, inside the click, so no popup blocker gets in the way.
      openInNewTab(known);
      setFallbackUrl(known);
      void joinMeet(session.id)
        .then(() => invalidate(session.id))
        .catch(() => undefined);
      return;
    }
    setBusy(true);
    try {
      const url = await joinMeet(session.id);
      setPending(false);
      invalidate(session.id);
      if (!isMeetUrl(url)) {
        setError(t("errors.generic"));
        return;
      }
      setFallbackUrl(url);
      openInNewTab(url);
    } catch (err) {
      if (googleErrorCode(err) === "meet_link_pending") {
        setPending(true);
        invalidate(session.id);
      } else {
        setError(meetJoinErrorMessage(err));
      }
    } finally {
      setBusy(false);
    }
  };

  // Once a link was opened (or returned), the pending note no longer applies.
  const showPending = !fallbackUrl && (busy || pending || linkPending);

  return (
    <div className={cn("flex flex-col gap-1.5", fullWidth && "w-full", wrapperClassName)}>
      <Button
        type="button"
        variant={variant}
        size={size}
        fullWidth={fullWidth}
        className={className}
        disabled={busy}
        aria-busy={busy}
        onClick={(e: MouseEvent) => {
          if (stopPropagation) e.stopPropagation();
          void handleClick();
        }}
      >
        {busy ? (
          <span
            className="size-4 animate-spin rounded-full border-2 border-current border-t-transparent"
            aria-hidden
          />
        ) : (
          <Video aria-hidden />
        )}
        {busy ? t("venue.preparing") : (label ?? t("venue.join"))}
      </Button>
      {showPending && !busy ? (
        <p className="text-xs text-[var(--color-text-muted)]" role="status">
          {t("venue.preparing")}
        </p>
      ) : null}
      {error ? (
        <p className="text-xs text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      {fallbackUrl ? (
        <a
          href={fallbackUrl}
          target="_blank"
          rel="noopener noreferrer"
          onClick={(e) => {
            if (stopPropagation) e.stopPropagation();
          }}
          className="inline-flex items-center gap-1 text-xs font-medium text-[var(--color-primary)] underline-offset-2 hover:underline"
        >
          <ExternalLink className="size-3.5" aria-hidden />
          {t("venue.openLink")}
        </a>
      ) : null}
    </div>
  );
}
