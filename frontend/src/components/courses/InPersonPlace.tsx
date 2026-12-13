// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 (B9): where a حضوري حلقة or series is held, wherever it is listed for
// students. A حضوري حلقة has no join button anywhere.

import { MapPin } from "lucide-react";
import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";

export function isInPerson(s: { delivery_mode?: string | null } | null | undefined): boolean {
  return s?.delivery_mode === "in_person";
}

export function InPersonPlace({ place, className }: { place?: string | null; className?: string }) {
  const { t } = useTranslation();
  return (
    <span
      className={cn("inline-flex min-w-0 items-start gap-1 text-xs text-[var(--color-text-muted)]", className)}
      data-testid="in-person-place"
    >
      <MapPin className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--color-primary)]" aria-hidden />
      <span className="min-w-0 break-words">
        {place ? t("courses.inPerson.at", { place }) : t("courses.inPerson.noPlace")}
      </span>
    </span>
  );
}
