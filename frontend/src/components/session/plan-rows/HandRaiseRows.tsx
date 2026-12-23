// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { Hand, Mic, MicOff } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { SessionParticipant } from "../../../hooks/useSessionState";
import { Button } from "../../ui/Button";
import { cn } from "@/lib/utils";
import { observerBadgeKey } from "../../../lib/joinableLive";

function initials(name: string): string {
  const parts = name.trim().split(/\s+/);
  if (parts.length >= 2) return (parts[0]![0]! + parts[1]![0]!).toUpperCase();
  return name.slice(0, 2).toUpperCase() || "?";
}

export function RaisedHandRow({
  participant,
  isTeacher,
  onPassTurn,
}: {
  participant: SessionParticipant;
  isTeacher: boolean;
  onPassTurn: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-[rgba(205,147,3,0.35)] bg-[rgba(205,147,3,0.08)] px-3 py-2.5 text-sm">
      <div className="flex min-w-0 flex-1 items-center gap-2">
        <div
          className="flex size-9 shrink-0 items-center justify-center rounded-full bg-[#CD9303] text-xs font-semibold text-[#3a2c00]"
          aria-hidden
        >
          {initials(participant.name)}
        </div>
        <div className="min-w-0">
          <p className="truncate font-medium text-foreground">{participant.name}</p>
          <span className="mt-0.5 inline-flex items-center gap-1 rounded-md bg-[rgba(205,147,3,0.16)] px-1.5 py-0.5 text-[10px] font-medium text-[#8A6200]">
            <Hand className="size-3" aria-hidden />
            {t("liveSession.hand.raise")}
          </span>
        </div>
      </div>
      {isTeacher ? (
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="shrink-0 border-[rgba(205,147,3,0.45)] text-[#8A6200] hover:bg-[rgba(205,147,3,0.16)]"
          onClick={onPassTurn}
        >
          {t("liveSession.hand.passTurn")}
        </Button>
      ) : null}
    </div>
  );
}

export function HalaqahParticipantRow({
  participant,
  isTeacher,
  isSelf,
  isReciting,
  onGiveTurn,
  onEndGrade,
}: {
  participant: SessionParticipant;
  isTeacher: boolean;
  isSelf?: boolean;
  isReciting?: boolean;
  onGiveTurn?: () => void;
  /** AF-069: she has the turn and no card of hers below offers «إنهاء وتقييم». */
  onEndGrade?: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div
      className={cn(
        "flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/60 bg-background px-3 py-2.5 text-sm",
      )}
    >
      <div className="flex min-w-0 flex-1 items-center gap-2">
        <div
          className={cn(
            "flex size-9 shrink-0 items-center justify-center rounded-full text-xs font-semibold",
            isReciting ? "bg-primary text-white" : "bg-muted text-muted-foreground",
          )}
          aria-hidden
        >
          {initials(participant.name)}
        </div>
        <div className="min-w-0">
          <p className="truncate font-medium text-foreground">
            {participant.name}
            {isSelf ? " · ★" : null}
          </p>
          <div className="mt-0.5 flex items-center gap-2">
            {/* AF-019 phase 5: «مشرفة» for a supervisor, «الإدارة · استماع» for the admin. */}
            {observerBadgeKey(participant) ? (
              <span
                className="rounded-md bg-muted px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground"
                data-testid="observer-badge"
              >
                {t(observerBadgeKey(participant)!)}
              </span>
            ) : null}
            {isReciting ? (
              <span className="whitespace-nowrap rounded-md bg-primary/12 px-1.5 py-0.5 text-[10px] font-medium text-primary">
                {t("liveSession.turn.recitingNow")}
              </span>
            ) : null}
            {participant.isMuted ? (
              <MicOff className="size-3.5 shrink-0 text-[#EF5350]" aria-label={t("liveSession.mute")} />
            ) : (
              <Mic className="size-3.5 shrink-0 text-[#4CAF50]" aria-label={t("liveSession.unmute")} />
            )}
          </div>
        </div>
      </div>
      {isTeacher && onGiveTurn && !isReciting && participant.role === "student" ? (
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="shrink-0"
          onClick={onGiveTurn}
        >
          {t("liveSession.turn.giveTurn")}
        </Button>
      ) : null}
      {isTeacher && isReciting && onEndGrade ? (
        <Button type="button" size="sm" className="shrink-0" onClick={onEndGrade}>
          {t("liveSession.actionEndGrade")}
        </Button>
      ) : null}
    </div>
  );
}
