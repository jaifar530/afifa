// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-009: marks a session or room held on Google Meet.

import { Video } from "lucide-react";
import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import type { SessionVenue } from "../../types";

export function VenueBadge({
  venue,
  className,
}: {
  venue: SessionVenue | null | undefined;
  className?: string;
}) {
  const { t } = useTranslation();
  if (venue !== "google_meet") return null;
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 rounded-full border border-[var(--color-primary)]/20 bg-[var(--color-primary-tint)] px-2 py-0.5 text-xs font-medium text-[var(--color-primary)]",
        className,
      )}
    >
      <Video className="size-3.5 shrink-0" aria-hidden />
      {t("venue.meet")}
    </span>
  );
}
