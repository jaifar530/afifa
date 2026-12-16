// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useAuthStore } from "../../stores/authStore";
import type { SessionLivePublicItem, SessionPublic, User } from "../../types";
import { can } from "../../lib/permissions";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { Badge } from "../../components/ui/Badge";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { liveSessionPath, sessionNavigatePath } from "../../lib/sessionNav";
import { cn } from "@/lib/utils";
import { useJoinRoom } from "../../data/rooms";
import { useLivePublicSessions, useUpcomingSessions } from "../../data/sessions";
import { useLiveSessions } from "../../contexts/LiveSessionsContext";
import { liveEntry } from "../../lib/joinableLive";
import { LiveNowDashboardCard } from "../../components/home/LiveNowDashboardCard";
import { sessionTitle } from "../../lib/sessionTitle";

/**
 * AF-019: enter a live session: teach this halaqah, join it as an approved
 * student (`room_join`), or listen (`live_observe`). Phase 5: a supervisor
 * listens only to her teachers' sessions, so listening needs the session in
 * her own (server-scoped) live list, `mine`.
 */
export function canEnterLiveSession(
  item: SessionLivePublicItem,
  user: User | null,
  mine: ReadonlySet<string>,
): boolean {
  if (!user) return false;
  if (item.is_room_teacher) return true;
  if (can(user, "room_join") && item.my_enrollment_status === "approved") return true;
  if (can(user, "live_observe") && (can(user, "scope_all") || mine.has(item.id))) return true;
  return false;
}

export function LiveSessionsPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const user = useAuthStore((s) => s.user);
  const { mediumTime, full } = useLocaleDate();
  const [joinRoomId, setJoinRoomId] = useState<string | null>(null);
  const [joinRoomError, setJoinRoomError] = useState<
    { roomId: string; message: string } | null
  >(null);

  const liveQuery = useLivePublicSessions(true);
  const upcomingQuery = useUpcomingSessions(true);
  const { sessions: myLive } = useLiveSessions();

  const live = liveQuery.data ?? [];
  const mine = useMemo(() => new Set(myLive.map((s) => s.id)), [myLive]);
  // AF-019 phase 5: her live sessions that the public list does not show
  // (private halaqat: hers, her teachers', or her enrolments).
  const minePrivate = useMemo(() => myLive.filter((s) => !live.some((l) => l.id === s.id)), [myLive, live]);
  const upcoming = upcomingQuery.data ?? [];
  const loading = liveQuery.isPending || upcomingQuery.isPending;

  const titleOf = (s: SessionPublic) => sessionTitle(t, s);

  const myImminentSession = useMemo(() => {
    if (!user || !can(user, "session_run")) return null;
    const now = Date.now();
    const fifteenMin = 15 * 60 * 1000;
    return (
      upcoming.find((s) => {
        if (s.status !== "scheduled") return false;
        if (s.teacher_id !== user.id) return false;
        const at = new Date(s.scheduled_at).getTime();
        return at - now <= fifteenMin && at - now >= -fifteenMin;
      }) ?? null
    );
  }, [upcoming, user]);

  const imminentAlreadyLive = myImminentSession ? live.some((l) => l.id === myImminentSession.id) : false;

  const showImminentCard = Boolean(myImminentSession && !imminentAlreadyLive);

  const joinMutation = useJoinRoom(
    () => {},
    (message) => {
      if (joinRoomId) setJoinRoomError({ roomId: joinRoomId, message });
    },
  );

  function handleJoinRoom(item: SessionLivePublicItem) {
    setJoinRoomId(item.room_id);
    setJoinRoomError(null);
    joinMutation.mutate(item.room_id, {
      onSettled: () => setJoinRoomId(null),
    });
  }

  function renderLiveActions(item: SessionLivePublicItem) {
    if (canEnterLiveSession(item, user, mine)) {
      return (
        <Button
          type="button"
          variant="primary"
          className="h-10 shrink-0 bg-red-600 font-semibold hover:bg-red-600/90"
          onClick={() => navigate(liveSessionPath(item.id))}
        >
          {liveEntry(item, user) === "listen" ? t("liveSession.listen") : t("liveSession.dashboard.join")}
        </Button>
      );
    }

    if (can(user, "session_run") && !item.is_room_teacher) {
      return (
        <p className="max-w-xs text-end text-sm text-[var(--color-text-muted)]">{t("livePage.cannotJoinOtherTeacher")}</p>
      );
    }

    if (can(user, "room_join")) {
      if (item.my_enrollment_status === "pending") {
        return (
          <p className="max-w-xs text-end text-sm text-[var(--color-text-muted)]">{t("enrollment.pendingMessage")}</p>
        );
      }
      if (item.my_enrollment_status === "rejected") {
        return (
          <p className="max-w-xs text-end text-sm text-[var(--color-text-muted)]">{t("enrollment.rejectedMessage")}</p>
        );
      }
      if (!item.my_enrollment_status) {
        if (!item.enrollment_open) {
          return (
            <p className="max-w-xs text-end text-sm text-[var(--color-text-muted)]">{t("enrollment.enrollmentClosed")}</p>
          );
        }
        return (
          <div className="flex w-full max-w-xs flex-col items-stretch gap-2 sm:items-end">
            {joinRoomError?.roomId === item.room_id ? (
              <p className="text-end text-sm text-destructive">{joinRoomError.message}</p>
            ) : null}
            <Button
              type="button"
              variant="primary"
              className="h-10 shrink-0 font-semibold"
              loading={joinRoomId === item.room_id}
              onClick={() => void handleJoinRoom(item)}
            >
              {item.requires_approval ? t("enrollment.requestJoin") : t("enrollment.joinRoom")}
            </Button>
          </div>
        );
      }
    }

    return null;
  }

  return (
    <PageShell
      helpScreen="live-sessions"
      title={t("nav.live")}
      description={t("livePage.subtitle")}
      contentClassName="space-y-6"
    >
      {loading ? (
        <div className="flex justify-center py-16">
          <div className="h-10 w-10 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
        </div>
      ) : (
        <>
          {showImminentCard && myImminentSession ? (
            <div className="rounded-2xl border-2 border-[var(--color-primary)]/30 bg-[var(--color-primary)]/5 p-5 shadow-sm">
              <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                <div className="min-w-0">
                  <p className="text-xs font-semibold uppercase tracking-wide text-[var(--color-primary)]">
                    {t("livePage.imminentBadge")}
                  </p>
                  <p className="mt-1 text-base font-semibold text-[var(--color-text)]">{titleOf(myImminentSession)}</p>
                  <p className="mt-0.5 text-sm text-[var(--color-text-muted)]">
                    {myImminentSession.room_name} · {mediumTime(myImminentSession.scheduled_at)}
                  </p>
                </div>
                <Button
                  type="button"
                  variant="primary"
                  className="h-10 shrink-0"
                  onClick={() => navigate(sessionNavigatePath(myImminentSession))}
                >
                  {t("livePage.startNow")}
                </Button>
              </div>
            </div>
          ) : null}

          <LiveNowDashboardCard sessions={minePrivate} />

          <div className="rounded-xl border border-blue-100 bg-blue-50/60 px-4 py-3 text-sm text-blue-900">
            <p className="font-medium">{t("livePage.publicHeaderTitle")}</p>
            <p className="mt-1 text-xs text-blue-900/80">{t("livePage.publicHeaderDescription")}</p>
          </div>

          <PageCard>
            <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("livePage.liveNow")}</h2>
            <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("livePage.liveNowHint")}</p>
            {live.length === 0 ? (
              <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("livePage.noLive")}</p>
            ) : (
              <ul className="mt-4 space-y-3">
                {live.map((s) => (
                  <li
                    key={s.id}
                    className={cn(
                      "flex flex-col gap-3 rounded-xl border border-red-200 bg-red-50/80 p-4 sm:flex-row sm:items-center sm:justify-between dark:border-red-900/40 dark:bg-red-950/30",
                    )}
                  >
                    <div className="min-w-0">
                      <div className="flex min-w-0 flex-wrap items-center gap-2">
                        <p className="font-semibold text-[var(--color-text)]">{titleOf(s)}</p>
                        <Badge
                          variant="destructive"
                          className="h-5 shrink-0 border-0 bg-red-600 px-1.5 py-0 text-[0.65rem] font-bold uppercase leading-none text-white"
                        >
                          {t("liveSession.badge")}
                        </Badge>
                        <Badge variant="outline" className="h-5 shrink-0 text-[0.65rem] font-medium">
                          {t("livePage.publicRoom")}
                        </Badge>
                      </div>
                      <p className="mt-1 text-sm text-[var(--color-text-muted)]">{s.room_name}</p>
                      <p className="mt-1 text-xs text-[var(--color-text-muted)]">{full(s.scheduled_at)}</p>
                    </div>
                    {renderLiveActions(s)}
                  </li>
                ))}
              </ul>
            )}
          </PageCard>

          <PageCard>
            <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("livePage.upcoming")}</h2>
            {upcoming.length === 0 ? (
              <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("livePage.noUpcoming")}</p>
            ) : (
              <ul className="mt-4 space-y-2">
                {upcoming.map((s) => (
                  <li key={s.id}>
                    <button
                      type="button"
                      onClick={() => navigate(sessionNavigatePath(s))}
                      className="flex w-full flex-col gap-1 rounded-xl border border-gray-100 bg-[var(--color-bg)] p-4 text-start transition hover:border-[var(--color-primary)]/30 sm:flex-row sm:items-center sm:justify-between"
                    >
                      <div className="min-w-0">
                        <p className="font-medium text-[var(--color-text)]">{titleOf(s)}</p>
                        <p className="text-sm text-[var(--color-text-muted)]">{s.room_name}</p>
                        <p className="text-xs text-[var(--color-text-muted)]">{mediumTime(s.scheduled_at)}</p>
                      </div>
                      <span className="mt-2 shrink-0 text-sm font-semibold text-[var(--color-primary)] sm:mt-0">
                        {t("livePage.open")}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </PageCard>
        </>
      )}
    </PageShell>
  );
}
