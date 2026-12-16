// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { Link, useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import type { SessionPublic } from "../../types";
import { Button } from "../ui/Button";
import { SessionTimeDisplay } from "../time/SessionTimeDisplay";
import { useAuthStore } from "../../stores/authStore";
import { intlLocaleForAppLanguage } from "../../lib/intlLocale";
import { sessionNavigatePath } from "../../lib/sessionNav";
import { sessionCountdownLabel } from "../sessions/UpcomingSessionsWidget";
import { VenueBadge } from "../google/VenueBadge";
import { sessionJoinPath } from "../../lib/joinLink";
import { sessionTitle } from "../../lib/sessionTitle";
import { InPersonPlace, isInPerson } from "../courses/InPersonPlace";
import { CourseChip } from "../courses/CourseChip";

export interface StudentNextSessionCardProps {
  liveSession: SessionPublic | null;
  nextSession: SessionPublic | null;
  /** AF-046: name the مقرر (her حلقات span more than one). */
  showCourse?: boolean;
}

/** Primary action card: live join or next upcoming session. */
export function StudentNextSessionCard({ liveSession, nextSession, showCourse = false }: StudentNextSessionCardProps) {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const user = useAuthStore((s) => s.user);

  if (liveSession) {
    return (
      <div
        className="rounded-2xl border border-[var(--color-primary)]/20 p-5 shadow-sm"
        style={{ backgroundColor: "var(--color-primary-tint)" }}
      >
        <p className="text-sm font-semibold text-[var(--color-primary)]">{t("studentHome.liveNow")}</p>
        <p className="mt-1 flex flex-wrap items-center gap-2 font-medium text-[var(--color-text)]">
          <span>{liveSession.room_name}</span>
          {showCourse ? <CourseChip name={liveSession.course_name} /> : null}
        </p>
        <p className="text-sm text-[var(--color-text-muted)]">
          {sessionTitle(t, liveSession)}
        </p>
        <div className="mt-4">
          {/* AF-030: every join goes through the series' link (it records her and picks the room or Meet). */}
          <Button
            type="button"
            variant="primary"
            data-testid="student-join-live"
            onClick={() => void navigate(sessionJoinPath(liveSession))}
          >
            {t("studentHome.joinNow")}
          </Button>
        </div>
      </div>
    );
  }

  if (nextSession) {
    return (
      <div
        className="rounded-2xl border border-[var(--color-primary)]/20 p-5 shadow-sm"
        style={{ backgroundColor: "var(--color-primary-tint)" }}
      >
        <p className="text-sm font-semibold text-[var(--color-primary)]">{t("home.nextSession")}</p>
        <p className="mt-1 flex flex-wrap items-center gap-2 font-medium text-[var(--color-text)]">
          <span>{nextSession.room_name}</span>
          {showCourse ? <CourseChip name={nextSession.course_name} /> : null}
          <VenueBadge venue={nextSession.venue} />
        </p>
        <p className="text-sm text-[var(--color-text-muted)]">
          <SessionTimeDisplay
            scheduledAt={nextSession.scheduled_at}
            roomTz={nextSession.room_timezone}
            userTz={user?.timezone}
          />
        </p>
        {isInPerson(nextSession) ? <InPersonPlace place={nextSession.place_name} className="mt-1 flex text-sm" /> : null}
        <p className="mt-1 text-xs text-[var(--color-primary)]">
          {sessionCountdownLabel(
            nextSession.scheduled_at,
            t,
            intlLocaleForAppLanguage(i18n.language),
          )}
        </p>
        <div className="mt-4">
          {isInPerson(nextSession) ? (
            <Button type="button" variant="secondary" onClick={() => void navigate(`/sessions/${nextSession.id}`)}>
              {t("courses.inPerson.toSession")}
            </Button>
          ) : nextSession.join_code ? (
            <Button
              type="button"
              variant="primary"
              data-testid="student-join-next"
              onClick={() => void navigate(sessionJoinPath(nextSession))}
            >
              {t("join.enterSession")}
            </Button>
          ) : (
            <Button
              type="button"
              variant="primary"
              onClick={() => void navigate(sessionNavigatePath(nextSession))}
            >
              {t("sessions.start")}
            </Button>
          )}
        </div>
      </div>
    );
  }

  return (
    <p className="text-sm text-[var(--color-text-muted)]">
      {t("studentHome.noUpcoming")}
      {" · "}
      <Link to="/rooms" className="font-medium text-[var(--color-primary)] hover:underline">
        {t("home.studentRooms")}
      </Link>
    </p>
  );
}
