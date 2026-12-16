// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { Repeat } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { SessionPublic } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import { formatSessionTime } from "../../lib/sessionTime";
import { liveEntry } from "../../lib/joinableLive";
import { cn } from "@/lib/utils";
import { sessionTitle } from "../../lib/sessionTitle";

interface SessionBlockProps {
  session: SessionPublic;
  compact?: boolean;
  onClick?: () => void;
  /** AF-046: name the مقرر (the viewer's حلقات span more than one). */
  showCourse?: boolean;
}

function statusClasses(status: SessionPublic["status"]): string {
  switch (status) {
    case "scheduled":
      return "bg-[var(--color-primary)] text-white";
    case "in_progress":
      return "bg-[#2E7D32] text-white shadow-sm";
    case "completed":
      return "bg-[#9E9E9E] text-white";
    case "cancelled":
      return "bg-[#EF5350] text-white line-through opacity-90";
    default:
      return "bg-gray-500 text-white";
  }
}

export function SessionBlock({ session, compact, onClick, showCourse = false }: SessionBlockProps) {
  const { t, i18n } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const f = formatSessionTime(session.scheduled_at, session.room_timezone, user?.timezone, i18n.language);
  const title = sessionTitle(t, session);
  const isLive = session.status === "in_progress";
  // AF-019 phase 5: a live session she would only listen to says «استماع».
  const listens = isLive && liveEntry(session, user) === "listen";
  const timeTooltip = f.secondaryTime
    ? `${f.primary} · ${t("tz.yourTime", { time: f.secondaryTime })}`
    : f.primary;
  const course = showCourse ? session.course_name?.trim() || null : null;
  const tooltip = `${title} — ${session.room_name}${course ? ` — ${course}` : ""} — ${timeTooltip}${isLive ? ` — ${t("sessions.inProgress")}` : ""}${listens ? ` — ${t("liveSession.listen")}` : ""}`;
  const repeatIconClass = "text-white/80";

  return (
    <button
      type="button"
      onClick={(e) => {
        e.stopPropagation();
        onClick?.();
      }}
      title={tooltip}
      className={cn(
        "w-full rounded-md px-1.5 py-1 text-start text-xs font-medium shadow-sm transition hover:opacity-95",
        statusClasses(session.status),
        compact ? "max-w-full truncate" : "",
      )}
    >
      {!compact ? (
        <div className="space-y-0.5">
          <div className="flex items-center gap-1 truncate font-semibold">
            {session.recurrence_group_id ? (
              <Repeat
                className={cn("h-3.5 w-3.5 shrink-0 opacity-70", repeatIconClass)}
                aria-label={t("sessions.recurringIndicator")}
              />
            ) : session.schedule_id ? (
              <Repeat className={cn("h-3.5 w-3.5 shrink-0", repeatIconClass)} aria-hidden />
            ) : null}
            <span className="truncate">{title}</span>
          </div>
          <div className="flex flex-col gap-0.5 truncate">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="opacity-95">{f.primary}</span>
              {isLive ? (
                <span className="shrink-0 rounded-full bg-red-600 px-1.5 py-0.5 text-[0.6rem] font-bold uppercase leading-none text-white">
                  {t("liveSession.badge")}
                </span>
              ) : null}
              {listens ? (
                <span className="shrink-0 rounded-full bg-white/20 px-1.5 py-0.5 text-[0.6rem] font-semibold leading-none">
                  {t("liveSession.listen")}
                </span>
              ) : null}
            </div>
            {f.secondaryTime ? (
              <span className="text-[0.65rem] opacity-80">
                {t("tz.yourTime", { time: f.secondaryTime })}
              </span>
            ) : null}
          </div>
          <div className="truncate text-[0.7rem] opacity-90">{session.room_name}</div>
          {course ? (
            <div className="truncate text-[0.65rem] opacity-80" data-testid="session-course">
              <bdi>{course}</bdi>
            </div>
          ) : null}
        </div>
      ) : (
        <div className="flex flex-col gap-0.5">
          <span className="flex flex-wrap items-center gap-1.5 truncate">
            <span className="truncate opacity-95">{f.primary}</span>
            {isLive ? (
              <span className="shrink-0 rounded-full bg-red-600 px-1.5 py-0.5 text-[0.55rem] font-bold uppercase leading-none text-white">
                {t("liveSession.badge")}
              </span>
            ) : null}
            {listens ? (
              <span className="shrink-0 rounded-full bg-white/20 px-1.5 py-0.5 text-[0.55rem] font-semibold leading-none">
                {t("liveSession.listen")}
              </span>
            ) : null}
          </span>
          <span className="block truncate opacity-90">{session.room_name}</span>
        </div>
      )}
    </button>
  );
}
