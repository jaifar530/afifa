// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate } from "react-router-dom";
import { X } from "lucide-react";
import { useLiveSessions } from "../../contexts/LiveSessionsContext";
import { liveSessionPath } from "../../lib/sessionNav";
import { liveEntryLabelKey } from "../../lib/joinableLive";
import { useAuthStore } from "../../stores/authStore";
import { Button } from "../ui/Button";
import { sessionTitle } from "../../lib/sessionTitle";
import { useMeetDeliveryEnabled } from "../../data/google";
import { joinPath, meetInEffect } from "../../lib/joinLink";
import { can } from "../../lib/permissions";

function minutesSinceScheduled(iso: string): number {
  return Math.max(0, Math.floor((Date.now() - new Date(iso).getTime()) / 60_000));
}

export function LiveSessionBanner() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const location = useLocation();
  const { hasLiveSession, primaryLiveSession, pollVersion } = useLiveSessions();
  const user = useAuthStore((s) => s.user);
  const [dismissed, setDismissed] = useState(false);
  const meetOn = useMeetDeliveryEnabled();

  useEffect(() => {
    setDismissed(false);
  }, [pollVersion]);

  if (location.pathname.includes("/live")) return null;
  if (!hasLiveSession || !primaryLiveSession || dismissed) return null;

  const title = sessionTitle(t, primaryLiveSession);
  const minutes = minutesSinceScheduled(primaryLiveSession.scheduled_at);
  // AF-019 phase 5: «استماع» where she would only listen, «انضم» otherwise.
  const entryLabel = t(liveEntryLabelKey(primaryLiveSession, user));
  // AF-030: a student always goes through the join link (it records her); staff
  // only when the حلقة is on Google Meet.
  const code = primaryLiveSession.join_code;
  const viaLink =
    !!code && (meetInEffect(primaryLiveSession, meetOn) || (can(user, "room_join") && user?.id !== primaryLiveSession.teacher_id));
  const target = viaLink && code ? joinPath(code) : liveSessionPath(primaryLiveSession.id);

  return (
    <div
      role="status"
      className="sticky top-14 z-30 w-full min-w-0 border-b border-primary/20 bg-brand-50 px-4 py-3.5 sm:px-6 sm:py-4 md:px-8"
    >
      <div className="flex w-full min-w-0 flex-col gap-3 sm:flex-row sm:items-center sm:gap-4">
        <div className="min-w-0 flex-1 space-y-1 text-start">
          <p className="text-sm font-semibold text-[var(--color-primary)]">
            {t("liveSession.banner.title")}
          </p>
          <p className="text-xs leading-relaxed text-[var(--color-text-muted)]">
            {title} · {primaryLiveSession.room_name} ·{" "}
            {t("liveSession.banner.startedAgo", { minutes })}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-2 self-stretch sm:self-auto">
          <Button
            type="button"
            size="sm"
            variant="primary"
            className="min-h-9 flex-1 sm:flex-none"
            data-testid="live-banner-join"
            onClick={() => navigate(target)}
          >
            {entryLabel}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            className="shrink-0"
            aria-label={t("liveSession.banner.dismiss")}
            onClick={() => setDismissed(true)}
          >
            <X className="size-4" />
          </Button>
        </div>
      </div>
    </div>
  );
}
