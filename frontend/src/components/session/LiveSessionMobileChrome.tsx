// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import type { SessionWsStatus } from "@/hooks/useSessionWebSocket";
import type { LivekitConnectionStatus, MicError } from "@/hooks/useLivekitConnection";

import type { ReactNode } from "react";
import {
  Circle,
  Hand,
  Info,
  Menu,
  MessageSquare,
  Mic,
  MicOff,
  MoreHorizontal,
  MousePointer2,
  Square,
  Users,
  Video,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import { BottomSheet } from "@/components/ui/BottomSheet";
import { recordLabelKey } from "@/lib/recordingFormat";
import { cn } from "@/lib/utils";
import { MEET_ICON_BTN_BASE, MENU_ICON_BUTTON_CLASS } from "./sessionMeetButtonStyles";

export interface LiveCourseSurahMarkProps {
  /** «المقرر: سورة الملك». */
  label: string;
  /** The أميرة only, while the page on screen is outside the سورة: the mark becomes this button. */
  onBack?: () => void;
  /** «العودة إلى سورة المقرر». */
  backLabel?: string;
  /** `pill` in the desktop mode row, `line` under the mobile location line. */
  variant: "pill" | "line";
}

/** AF-049 T4: the حلقة's مقرر سورة in the live chrome. */
export function LiveCourseSurahMark({ label, onBack, backLabel, variant }: LiveCourseSurahMarkProps) {
  if (onBack && backLabel) {
    return (
      <button
        type="button"
        onClick={onBack}
        title={label}
        className={cn(
          "font-semibold text-[var(--color-primary)] transition hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50",
          variant === "pill"
            ? "rounded-full border border-[var(--color-primary)]/40 bg-white px-3 py-1 text-xs shadow-sm"
            : "block max-w-full truncate text-start text-[11px] leading-4",
        )}
        style={{ fontFamily: "var(--font-ui)" }}
      >
        {backLabel}
      </button>
    );
  }
  return (
    <span
      className={cn(
        variant === "pill"
          ? "rounded-full bg-[var(--color-primary)]/10 px-3 py-1 text-xs font-semibold text-[var(--color-primary)]"
          : "block truncate text-[11px] leading-4 text-[var(--color-text-muted)]",
      )}
      style={{ fontFamily: "var(--font-ui)" }}
    >
      {label}
    </span>
  );
}

export interface LiveSessionMobileTopBarProps {
  surahLabel: string;
  page: number;
  juzN: number;
  hizbN: number;
  statusSlot?: ReactNode;
  onOpenMenu: () => void;
  /** AF-049 T4: the مقرر سورة line under the location (absent in a free حلقة). */
  courseMark?: Omit<LiveCourseSurahMarkProps, "variant"> | null;
}

export function LiveSessionMobileTopBar({
  surahLabel,
  page,
  juzN,
  hizbN,
  statusSlot,
  onOpenMenu,
  courseMark,
}: LiveSessionMobileTopBarProps) {
  const { t } = useTranslation();
  const pageBits: string[] = [t("mushaf.pageOf", { n: page })];
  if (juzN > 0) pageBits.push(t("mushaf.juzN", { n: juzN }));
  if (hizbN > 0) pageBits.push(`${t("mushaf.hizb")} ${hizbN}`);
  const locationLine = `${surahLabel} · ${pageBits.join(" · ")}`;

  return (
    <header className="flex h-[52px] min-h-[52px] shrink-0 items-center gap-2 border-b border-gray-200 bg-white/95 px-2 backdrop-blur-sm md:hidden">
      <button
        type="button"
        onClick={onOpenMenu}
        title={t("liveSession.tooltip.openMenu")}
        aria-label={t("common.openMenu")}
        className={MENU_ICON_BUTTON_CLASS}
      >
        <Menu className="h-5 w-5" strokeWidth={2.25} />
      </button>
      {courseMark ? (
        <div className="min-w-0 flex-1">
          <p
            className="truncate text-sm font-semibold leading-5 text-[#2c5f7c]"
            style={{ fontFamily: "var(--font-ui)" }}
            title={locationLine}
          >
            {locationLine}
          </p>
          <LiveCourseSurahMark {...courseMark} variant="line" />
        </div>
      ) : (
        <p
          className="min-w-0 flex-1 truncate text-sm font-semibold text-[#2c5f7c]"
          style={{ fontFamily: "var(--font-ui)" }}
          title={locationLine}
        >
          {locationLine}
        </p>
      )}
      {statusSlot ? <div className="flex items-center gap-2">{statusSlot}</div> : null}
    </header>
  );
}

export interface LiveSessionMobileBottomBarProps {
  isTeacher: boolean;
  isActiveReciter?: boolean;
  canPublishAudio?: boolean;
  livekitConnected?: boolean;
  livekitStatus?: LivekitConnectionStatus;
  isMicEnabled?: boolean;
  micError?: MicError | null;
  annotationMode: boolean;
  handRaised?: boolean;
  onToggleHand?: () => void;
  raisedHandCount?: number;
  onToggleMic?: () => void;
  onToggleAnnotation?: () => void;
  onOpenParticipants: () => void;
  onOpenMore: () => void;
  onLeave: () => void;
  onEndSession: () => void;
  className?: string;
  "data-tour"?: string;
}

export function LiveSessionMobileBottomBar({
  isTeacher,
  canPublishAudio = false,
  livekitConnected = false,
  livekitStatus = "idle",
  isMicEnabled = false,
  micError = null,
  annotationMode,
  handRaised = false,
  onToggleHand,
  raisedHandCount = 0,
  onToggleMic,
  onToggleAnnotation,
  onOpenParticipants,
  onOpenMore,
  onLeave,
  onEndSession,
  className,
  "data-tour": dataTour,
}: LiveSessionMobileBottomBarProps) {
  const { t } = useTranslation();

  const hasLivekitError = livekitStatus === "error";
  const canToggleMic = canPublishAudio && livekitConnected && !hasLivekitError;
  const micBlocked = micError != null;
  const micState = hasLivekitError
    ? "error"
    : micBlocked
      ? "blocked"
      : canToggleMic && isMicEnabled
        ? "open"
        : "closed";

  return (
    <nav
      className={cn(
        "flex h-16 min-h-[64px] shrink-0 items-center justify-between gap-1 border-t border-gray-200 bg-white/95 px-1.5 pb-[max(0.25rem,env(safe-area-inset-bottom))] pt-1 backdrop-blur-sm md:hidden",
        className,
      )}
      data-tour={dataTour}
      aria-label={t("liveSession.mobileBottomBar")}
    >
      <button
        type="button"
        onClick={canToggleMic || micBlocked ? onToggleMic : undefined}
        disabled={!canToggleMic && !micBlocked}
        title={
          micState === "error"
            ? t("liveSession.audio.error")
            : micState === "blocked"
              ? micError === "browser_denied"
                ? t("liveSession.micPermissionDenied.title")
                : t("liveSession.micStatus.blocked")
              : canToggleMic
                ? t(isMicEnabled ? "liveSession.muteMic" : "liveSession.unmuteMic")
                : t("liveSession.tooltip.micDisabled")
        }
        aria-label={
          canToggleMic
            ? t(isMicEnabled ? "liveSession.muteMic" : "liveSession.unmuteMic")
            : t("liveSession.micDisabledHint")
        }
        className={cn(
          MEET_ICON_BTN_BASE,
          "h-10 w-10",
          micState === "open"
            ? "bg-gradient-to-b from-emerald-50 to-emerald-100/90 text-emerald-800 hover:from-emerald-100 hover:to-emerald-200/90"
            : micState === "error" || micState === "blocked"
              ? "bg-gradient-to-b from-red-100 to-red-200/90 text-[#C62828] hover:from-red-100 hover:to-red-200/90"
              : "bg-gradient-to-b from-rose-50 to-rose-100/90 text-[#EF5350] hover:from-rose-100 hover:to-rose-200/90",
          !canToggleMic && micState !== "blocked" && "cursor-not-allowed opacity-85",
        )}
      >
        {micState === "open" ? (
          <Mic className="h-5 w-5" strokeWidth={2.25} />
        ) : (
          <MicOff className="h-5 w-5" strokeWidth={2.25} />
        )}
      </button>

      {isTeacher ? (
        <button
          type="button"
          onClick={onToggleAnnotation}
          title={t("liveSession.tooltip.annotationMode")}
          aria-label={t("annotation.toggleMode")}
          className={cn(
            "flex h-10 w-10 shrink-0 items-center justify-center rounded-full text-white shadow-md ring-1 ring-black/10 transition hover:brightness-105 active:scale-[0.97]",
            annotationMode
              ? "bg-gradient-to-b from-[#E2B33A] to-[#CD9303] ring-2 ring-[#CD9303]/50 ring-offset-2 ring-offset-[#FDF6E3]"
              : "bg-gradient-to-b from-[#DDB651] to-[#CD9303]/90",
          )}
        >
          <MousePointer2 className="h-5 w-5" strokeWidth={2.25} />
        </button>
      ) : onToggleHand ? (
        // AF-019 (S9): no hand for an observer (onToggleHand is not given).
        <button
          type="button"
          onClick={onToggleHand}
          title={handRaised ? t("liveSession.hand.lower") : t("liveSession.hand.raise")}
          aria-label={handRaised ? t("liveSession.hand.lower") : t("liveSession.hand.raise")}
          aria-pressed={handRaised}
          className={cn(
            MEET_ICON_BTN_BASE,
            "h-10 w-10",
            handRaised
              ? "bg-[rgba(205,147,3,0.22)] text-[#8A6200] ring-2 ring-[#CD9303]/40"
              : "bg-gradient-to-b from-amber-50 to-amber-100/90 text-amber-800 hover:from-amber-100 hover:to-amber-200/90",
          )}
        >
          <Hand className="h-5 w-5" strokeWidth={2.25} />
        </button>
      ) : null}

      <button
        type="button"
        onClick={onOpenParticipants}
        title={t("liveSession.tooltip.participants")}
        aria-label={t("liveSession.participants")}
        className={cn(
          MEET_ICON_BTN_BASE,
          "relative h-10 w-10 bg-gradient-to-b from-emerald-50 to-emerald-100/90 text-emerald-800 hover:from-emerald-100 hover:to-emerald-200/90",
        )}
      >
        <Users className="h-5 w-5" strokeWidth={2.25} />
        {isTeacher && raisedHandCount > 0 ? (
          <span className="absolute -end-0.5 -top-0.5 grid min-w-[16px] place-items-center rounded-full bg-[#CD9303] px-0.5 text-[9px] font-bold text-[#3a2c00]">
            {raisedHandCount > 99 ? "99+" : raisedHandCount}
          </span>
        ) : null}
      </button>

      {isTeacher ? (
        <button
          type="button"
          onClick={onEndSession}
          title={t("liveSession.tooltip.endSessionShort")}
          aria-label={t("liveSession.endSession")}
          className="shrink-0 rounded-full bg-[#EF5350] px-3 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-[#E53935]"
          style={{ fontFamily: "var(--font-ui)" }}
        >
          {t("liveSession.endSessionShort")}
        </button>
      ) : (
        <button
          type="button"
          onClick={onLeave}
          title={t("liveSession.tooltip.leave")}
          aria-label={t("liveSession.leave")}
          className="shrink-0 rounded-full border border-gray-200 bg-white px-3 py-2 text-xs font-medium text-[#555] shadow-sm transition hover:bg-gray-50"
          style={{ fontFamily: "var(--font-ui)" }}
        >
          {t("liveSession.leave")}
        </button>
      )}

      <button
        type="button"
        onClick={onOpenMore}
        title={t("liveSession.tooltip.overflowMore")}
        aria-label={t("liveSession.overflowMore")}
        className={cn(
          MEET_ICON_BTN_BASE,
          "h-10 w-10 bg-gradient-to-b from-slate-100 to-slate-200/90 text-slate-700 hover:from-slate-200 hover:to-slate-300/90",
        )}
      >
        <MoreHorizontal className="h-5 w-5" strokeWidth={2.25} />
      </button>
    </nav>
  );
}

export interface LiveSessionOverflowSheetProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  connectionStatus: SessionWsStatus;
  participantCount: number;
  elapsedLabel: string;
  isTeacher: boolean;
  autoFollow: boolean;
  onAutoFollowToggle: () => void;
  /** AF-007: recording is available on this server (hides the "coming soon" row). */
  recordingAvailable?: boolean;
  /** AF-007: the teacher's record control; shown when set. */
  recordControl?: {
    isRecording: boolean;
    busy: boolean;
    elapsedLabel: string;
    onToggle: () => void;
  } | null;
  /** AF-030: «التحويل إلى Google Meet» for the أميرة; shown when set. */
  onSwitchToMeet?: () => void;
}

export function LiveSessionOverflowSheet({
  open,
  onOpenChange,
  connectionStatus,
  participantCount,
  elapsedLabel,
  isTeacher,
  autoFollow,
  onAutoFollowToggle,
  recordingAvailable = false,
  recordControl = null,
  onSwitchToMeet,
}: LiveSessionOverflowSheetProps) {
  const { t } = useTranslation();

  const showComingSoon = () => {
    window.alert(t("common.comingSoon"));
  };

  const statusLabelKey =
    connectionStatus === "error" || connectionStatus === "disconnected"
      ? "disconnected"
      : connectionStatus === "connected"
        ? "connected"
        : connectionStatus === "connecting"
          ? "connecting"
          : connectionStatus === "reconnecting"
            ? "reconnecting"
            : "disconnected";
  const statusLine = t(`liveSession.${statusLabelKey}`);

  return (
    <BottomSheet open={open} onOpenChange={onOpenChange} title={t("liveSession.overflowMore")}>
      <div className="flex flex-col gap-4 pb-4">
        <section className="flex flex-col gap-2 rounded-xl border border-gray-100 bg-muted/20 p-3 text-sm">
          <p className="text-[var(--color-text)]">{statusLine}</p>
          <p className="text-muted-foreground">{t("liveSession.sessionTimeLine", { time: elapsedLabel })}</p>
          <p className="text-muted-foreground">{t("liveSession.participantCountLine", { count: participantCount })}</p>
        </section>

        <section className="flex flex-col gap-0 divide-y divide-gray-100 rounded-xl border border-gray-100">
          {onSwitchToMeet ? (
            <OverflowActionRow
              icon={<Video className="h-5 w-5 shrink-0 text-[var(--color-primary)]" aria-hidden />}
              label={t("switch.toMeet")}
              onClick={onSwitchToMeet}
              testId="overflow-switch-to-meet"
            />
          ) : null}
          <OverflowActionRow
            icon={<Video className="h-5 w-5 shrink-0 text-slate-600" aria-hidden />}
            label={t("liveSession.teacherCamera")}
            tooltip={t("liveSession.tooltip.camera")}
            onClick={showComingSoon}
          />
          {recordControl ? (
            <OverflowActionRow
              icon={
                recordControl.isRecording ? (
                  <Square className="h-5 w-5 shrink-0 fill-[#C62828] text-[#C62828]" aria-hidden />
                ) : (
                  <Circle className="h-5 w-5 shrink-0 fill-rose-500 text-rose-600" aria-hidden />
                )
              }
              label={t(recordLabelKey(recordControl.isRecording, recordControl.busy))}
              end={
                recordControl.isRecording ? (
                  <span className="text-xs font-semibold tabular-nums text-[#C62828]" dir="ltr">
                    {recordControl.elapsedLabel}
                  </span>
                ) : null
              }
              disabled={recordControl.busy}
              onClick={() => {
                onOpenChange(false);
                recordControl.onToggle();
              }}
              testId="overflow-record"
            />
          ) : recordingAvailable ? null : (
            <OverflowActionRow
              icon={<Circle className="h-5 w-5 shrink-0 fill-rose-500 text-rose-600" aria-hidden />}
              label={t("liveSession.record")}
              tooltip={t("liveSession.tooltip.record")}
              end={<span className="text-xs text-muted-foreground">{t("common.comingSoon")}</span>}
              disabled
            />
          )}
          <OverflowActionRow
            icon={<MessageSquare className="h-5 w-5 shrink-0 text-violet-600" aria-hidden />}
            label={t("liveSession.chat")}
            tooltip={t("liveSession.tooltip.chat")}
            onClick={showComingSoon}
          />
          <OverflowActionRow
            icon={<Info className="h-5 w-5 shrink-0 text-sky-600" aria-hidden />}
            label={t("liveSession.sessionInfo")}
            tooltip={t("liveSession.tooltip.sessionInfo")}
            onClick={showComingSoon}
          />
          {!isTeacher ? (
            <button
              type="button"
              role="switch"
              aria-checked={autoFollow}
              onClick={onAutoFollowToggle}
              title={t("liveSession.tooltip.autoFollowSwitch")}
              className="flex w-full items-center justify-between gap-3 px-3 py-3 text-start text-sm font-medium text-[var(--color-text)] transition hover:bg-muted/40"
            >
              <span className="min-w-0 flex-1">{t("liveSession.autoFollowOverflow")}</span>
              <span
                className={cn(
                  "relative inline-flex h-7 w-12 shrink-0 items-center rounded-full border transition-colors",
                  autoFollow ? "border-primary bg-primary/15" : "border-gray-200 bg-gray-100",
                )}
              >
                <span
                  className={cn(
                    "absolute size-5 rounded-full bg-white shadow transition-transform",
                    autoFollow ? "start-6" : "start-1",
                  )}
                />
              </span>
            </button>
          ) : null}
        </section>
      </div>
    </BottomSheet>
  );
}

function OverflowActionRow({
  icon,
  label,
  tooltip,
  onClick,
  end,
  disabled,
  testId,
}: {
  icon: ReactNode;
  label: string;
  /** Long description for native tooltip (`title`). */
  tooltip?: string;
  onClick?: () => void;
  end?: ReactNode;
  disabled?: boolean;
  testId?: string;
}) {
  return (
    <button
      type="button"
      data-testid={testId}
      disabled={disabled}
      onClick={disabled ? undefined : onClick}
      title={tooltip ?? label}
      aria-label={label}
      className="flex w-full items-center gap-3 px-3 py-3 text-start text-sm font-medium text-[var(--color-text)] transition hover:bg-muted/40 disabled:cursor-not-allowed disabled:opacity-50"
    >
      {icon}
      <span className="min-w-0 flex-1">{label}</span>
      {end ? <span className="shrink-0">{end}</span> : null}
    </button>
  );
}
