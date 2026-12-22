// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-065 phase 1: «حلقاتي» on the home of a مشرفة المنصة who also teaches.
// Shown only once she is the teacher of at least one active halaqah (her
// staff dashboard is unchanged otherwise): her teaching reminders, the start
// button, her next حلقة (with «بدء» once it may start) and her halaqat. Everything comes from the halaqat
// she teaches herself (`mine=true`), never from the whole platform's lists.
// Phase 2: the content of the work area «حلقاتي» (`StaffWorkAreas`).

import { Link, useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { CalendarClock, Radio } from "lucide-react";
import type { User } from "../../types";
import { useRoomsList } from "../../data/rooms";
import { useMyUpcomingSessions } from "../../data/sessions";
import { isTeachingRole } from "../../lib/roleLabels";
import { intlLocaleForAppLanguage } from "../../lib/intlLocale";
import { sessionNavigatePath } from "../../lib/sessionNav";
import { canStartScheduledSession } from "../../lib/teacherCockpit";
import { useNowTick } from "../../data/google";
import { isInPerson } from "../courses/InPersonPlace";
import { Button } from "../ui/Button";
import { TeachingRemindersBanner } from "../attendance/TeachingRemindersBanner";
import { NewSessionMenu } from "../sessions/NewSessionMenu";
import { sessionCountdownLabel } from "../sessions/UpcomingSessionsWidget";

export function MyHalaqatSection({ user }: { user: User }) {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const now = useNowTick();
  const teaches = isTeachingRole(user.role);
  const roomsQuery = useRoomsList(
    `my-halaqat-${user.id}`,
    { active: true, mine: true, limit: 100 },
    { enabled: teaches, staleTime: 60_000 },
  );
  const rooms = roomsQuery.data ?? [];
  const upcomingQuery = useMyUpcomingSessions(teaches && rooms.length > 0);

  if (!teaches || rooms.length === 0) return null;
  const next = upcomingQuery.data?.[0] ?? null;
  // As on the أميرة's home: from 15 minutes before; a حضوري حلقة has no start.
  const mayStart = !!next && !isInPerson(next) && canStartScheduledSession(next.scheduled_at, new Date(now));
  const intlLocale = intlLocaleForAppLanguage(i18n.language);

  return (
    <section data-testid="my-halaqat" aria-labelledby="my-halaqat-title" className="space-y-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h2 id="my-halaqat-title" className="text-lg font-semibold text-[var(--color-text)]">
            {t("home.myHalaqat.title")}
          </h2>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("home.myHalaqat.subtitle")}</p>
        </div>
        <NewSessionMenu size="sm" />
      </div>

      <TeachingRemindersBanner role={user.role} />

      <div
        className="flex flex-wrap items-center gap-3 rounded-2xl border border-gray-100 bg-[var(--color-surface)] px-4 py-3 shadow-sm"
        data-testid="my-halaqat-next"
      >
        <CalendarClock className="size-5 shrink-0 text-[var(--color-primary)]" aria-hidden />
        {next ? (
          <Link to={`/rooms/${next.room_id}`} className="min-w-0 flex-1 text-sm hover:underline">
            <span className="font-medium text-[var(--color-text)]">{t("home.myHalaqat.next")}: </span>
            <bdi className="text-[var(--color-text)]">{next.room_name}</bdi>
            <span className="text-[var(--color-text-muted)]">
              {" · "}
              {sessionCountdownLabel(next.scheduled_at, t, intlLocale)}
            </span>
          </Link>
        ) : (
          <p className="text-sm text-[var(--color-text-muted)]">{t("home.myHalaqat.noNext")}</p>
        )}
        {next && mayStart ? (
          <Button type="button" variant="primary" size="sm" onClick={() => void navigate(sessionNavigatePath(next))}>
            <span className="inline-flex items-center gap-1.5">
              <Radio className="h-3.5 w-3.5" aria-hidden />
              {t("sessions.start")}
            </span>
          </Button>
        ) : null}
      </div>

      <ul className="grid gap-3 sm:grid-cols-2">
        {rooms.map((r) => (
          <li key={r.id}>
            <Link
              to={`/rooms/${r.id}`}
              className="flex min-w-0 items-center justify-between gap-2 rounded-2xl border border-gray-100 bg-[var(--color-surface)] px-4 py-3 shadow-sm hover:border-[var(--color-primary)]"
            >
              <span className="truncate font-medium text-[var(--color-text)]">{r.name}</span>
              <span className="shrink-0 text-xs text-[var(--color-text-muted)]">
                {t("supervision.board.students", { count: r.enrolled_count })}
              </span>
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}
