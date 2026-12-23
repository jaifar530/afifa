// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { useLiveSessions } from "../../contexts/LiveSessionsContext";
import { liveSessionPath } from "../../lib/sessionNav";
import { liveEntry } from "../../lib/joinableLive";
import { useAuthStore } from "../../stores/authStore";
import type { SessionPublic } from "../../types";
import { Button } from "../ui/Button";
import { Badge } from "../ui/Badge";
import { SessionTimeDisplay } from "../time/SessionTimeDisplay";
import { sessionTitle } from "../../lib/sessionTitle";
import { minutesSinceStart } from "../../lib/startedAgo";

interface LiveNowDashboardCardProps {
  /** Defaults to the user's live sessions (`useLiveSessions`). */
  sessions?: SessionPublic[];
  /** Defaults to «مباشر الآن». */
  title?: string;
}

/**
 * Live sessions with their entry button. AF-019 phase 5: «استماع» where she
 * would only listen (the admin; a supervisor in her teacher's session),
 * «انضم» otherwise.
 */
export function LiveNowDashboardCard({ sessions: given, title }: LiveNowDashboardCardProps = {}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const live = useLiveSessions();
  const sessions = given ?? live.sessions;
  const user = useAuthStore((s) => s.user);

  if (sessions.length === 0) return null;

  const titleOf = (s: SessionPublic) => sessionTitle(t, s);
  const startedAgo = (s: SessionPublic) => {
    const minutes = minutesSinceStart(s);
    return minutes != null ? ` · ${t("liveSession.banner.startedAgo", { count: minutes })}` : null;
  };

  return (
    <div className="rounded-xl border border-primary/20 bg-primary/[0.06] p-4 shadow-sm" data-testid="live-now-card">
      <h2 className="text-base font-semibold text-foreground">{title ?? t("liveSession.dashboard.title")}</h2>
      <ul className="mt-3 space-y-2">
        {sessions.map((s) => (
          <li
            key={s.id}
            className="flex flex-col gap-2 rounded-lg border border-border bg-[var(--color-surface)] p-3 sm:flex-row sm:items-center sm:justify-between"
          >
            <div className="min-w-0 flex-1">
              <div className="flex min-w-0 flex-wrap items-center gap-2">
                <p className="text-sm font-semibold leading-snug text-foreground">{titleOf(s)}</p>
                <Badge
                  variant="destructive"
                  className="h-5 shrink-0 border-0 bg-red-600 px-1.5 py-0 text-[0.65rem] font-bold uppercase leading-none text-white"
                >
                  {t("liveSession.badge")}
                </Badge>
              </div>
              <p className="mt-0.5 text-sm text-muted-foreground">{s.room_name}</p>
              <p className="mt-0.5 text-xs text-muted-foreground">
                <SessionTimeDisplay
                  scheduledAt={s.scheduled_at}
                  roomTz={s.room_timezone}
                  userTz={user?.timezone}
                  className="inline"
                />
                {startedAgo(s)}
              </p>
            </div>
            <Button
              type="button"
              variant="secondary"
              className="h-9 shrink-0 border-0 bg-[var(--color-gold)] px-4 text-sm font-semibold text-[#1A1A1A] hover:bg-[var(--color-gold)]/90"
              onClick={() => navigate(liveSessionPath(s.id))}
            >
              {liveEntry(s, user) === "listen" ? t("liveSession.listen") : t("liveSession.dashboard.join")}
            </Button>
          </li>
        ))}
      </ul>
    </div>
  );
}
