// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useBlocker, useNavigate, useParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { userFacingApiError } from "../../lib/api";
import { sessionKeys } from "../../lib/queryKeys";
import { syncdbg } from "../../lib/syncdbg";
import type { PlanStatusChangedMessage } from "../../hooks/useSessionWebSocket";
import type {
  ErrorAnnotation,
  ErrorCategory,
  ErrorSeverity,
  SessionDetail,
} from "../../types";
import { useAuthStore } from "../../stores/authStore";
import { can, roomCan } from "../../lib/permissions";
import { joinPath } from "../../lib/joinLink";
import { useMeetDeliveryEnabled } from "../../data/google";
import { SwitchToMeetDialog, VenueChangedNotice } from "../../components/delivery/SwitchToMeetDialog";
import { recordVenueSwitch } from "../../lib/startNotices";
import { afterBroadcast, afterOwnSwitch, type MovedToMeet } from "../../lib/movedToMeet";
import { useMushafInteraction, type MushafHighlightRange, type MushafWordClickData } from "../../hooks/useMushafInteraction";
import { useSessionState, type SessionParticipant } from "../../hooks/useSessionState";
import { useObserveAccessCheck } from "../../hooks/useObserveAccessCheck";
import { MushafCanvas } from "../../components/mushaf/MushafCanvas";
import { MushafNavigatorSheet } from "../../components/mushaf/MushafNavigatorSheet";
import { MushafReader } from "../../components/mushaf/MushafReader";
import {
  LiveCourseSurahMark,
  LiveSessionMobileBottomBar,
  LiveSessionMobileTopBar,
  LiveSessionOverflowSheet,
} from "../../components/session/LiveSessionMobileChrome";
import { ParticipantDrawer } from "../../components/session/ParticipantDrawer";
import { AdHocStartModal } from "../../components/session/AdHocStartModal";
import { ErrorBoundary } from "../../components/ui/ErrorBoundary";
import {
  LiveSessionAccessBlocked,
  LiveSessionAnotherTab,
  LiveSessionAuthExpired,
  LiveSessionInPerson,
  LiveSessionLoadError,
  LiveSessionLoading,
  LiveSessionNotStarted,
  LiveSessionObserveLost,
} from "./components/LiveSessionEarlyStates";
import { LiveSessionDesktopActionBar } from "./components/LiveSessionDesktopActionBar";
import { MeetVenueGate } from "./MeetVenueGate";
import { LiveSessionTopBar } from "./components/LiveSessionTopBar";
import { LiveSessionConfirmModals } from "./components/LiveSessionConfirmModals";
import { LiveSessionToastsAndOverlays } from "./components/LiveSessionToastsAndOverlays";
import { InviteStudentsModal } from "../../components/enrollment/InviteStudentsModal";
import {
  AloneTeacherInviteBar,
  AloneTeacherInviteNudge,
} from "../../components/session/AloneTeacherInvite";
import {
  SessionGuidedTour,
  hasOptedOutOfLiveSessionTour,
  hasSeenLiveTourForSession,
  markLiveTourSeenForSession,
} from "../../components/session/SessionGuidedTour";
import { ReciterChip } from "../../components/session/ReciterChip";
import { SessionToolRail, type SessionToolId } from "../../components/session/SessionToolRail";
import { ContentModeToggle } from "../../components/session/ContentModeToggle";
import { SessionBoardSurface } from "../../components/session/SessionBoardSurface";
import { WhiteboardLayer, type StrokePoint } from "../../components/session/WhiteboardLayer";
import { AutoFollowBadge } from "../../components/session/AutoFollowBadge";
import { fetchSessionStrokes } from "../../data/sessions";
import { STROKE_COLORS, STROKE_WIDTH } from "../../lib/strokePath";
import { Button } from "../../components/ui/Button";
import {
  findJuzStartingAtPage,
  getHizbForAyah,
  getJuz,
  getJuzForAyah,
  getNextAyah,
  getPageForSurahStart,
  getPrevAyah,
  getSurahAyahAtPageStart,
  getSurahName,
  getSurahRangeOnPage,
  getTotalPages,
} from "../../lib/quranService";
import type { Riwaya } from "../../lib/quranService";
import { GradingPanel } from "../../components/session/GradingPanel";
import { StudentResumeCard, hasMemoryContent } from "../../components/session/StudentResumeCard";
import { ReconnectingOverlay } from "../../components/session/ReconnectingOverlay";
import { ScreenShareStage } from "../../components/session/ScreenShareStage";
import { ScreenSharingBanner } from "../../components/session/ScreenSharingBanner";
import { RecordingBanner } from "../../components/session/RecordingBanner";
import { SessionStatusCorner } from "../../components/session/SessionStatusCorner";
import {
  StudentPlanPauseSkipNotice,
  type StudentPlanNoticeKind,
} from "../../components/session/StudentPlanPauseSkipNotice";
import {
  TeacherActiveReciterPeek,
  type TeacherReciterPeek,
} from "../../components/session/TeacherActiveReciterPeek";
import { AnnotationToolbar, type AnnotationTarget } from "../../components/session/AnnotationToolbar";
import { StudentAnnotationPopover } from "../../components/session/StudentAnnotationPopover";
import { AyahRangeAudioButton } from "../../components/recitations/AyahRangeAudioButton";
import { cn } from "@/lib/utils";
import { useLivekitConnection } from "@/hooks/useLivekitConnection";
import { useSessionRecordingControl } from "@/hooks/useSessionRecordingControl";
import { usePublicConfig } from "@/lib/publicConfig";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { useMyEnrollment, useRoom, useRoomStudentMemory } from "../../data/rooms";
import {
  useCreateRecitation,
  usePatchSessionRecitationsCache,
  usePlanTransitions,
  useSessionRecitations,
} from "../../data/recitations";
import { usePatchSessionStatus, useSessionDetail, useLivePublicSessions, useLiveSessionsPolling } from "../../data/sessions";
import { useAnnotations } from "../../data/annotations";
import { sessionTitle } from "../../lib/sessionTitle";
import { openRecitationOf } from "../../lib/openRecitation";
import { pickCourseSurah } from "../../lib/courseSurah";
import { firstAyahOnScreen, liveFirstPage, pageShowsSurah, teacherSeed } from "../../lib/liveFirstPage";
function formatElapsed(ms: number): string {
  const s = Math.floor(ms / 1000);
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
}

function shouldShowStudentPopoverContent(found: ErrorAnnotation[]): boolean {
  if (found.length === 0) return false;
  const onlyRepeat =
    found.every((a) => a.annotation_kind === "repeat") &&
    !found.some((a) => a.teacher_comment?.trim());
  return !onlyRepeat;
}

export function LiveSessionPage() {
  return (
    <ErrorBoundary scope="live-session" fallback={LiveSessionErrorFallback}>
      <MeetVenueGate>
        <LiveSessionPageInner />
      </MeetVenueGate>
    </ErrorBoundary>
  );
}

function LiveSessionErrorFallback({ error, reset }: { error: Error; reset: () => void }) {
  const { t } = useTranslation();
  return (
    <div
      role="alert"
      className="flex min-h-[100dvh] w-full flex-col items-center justify-center gap-4 bg-background px-6 py-10 text-center"
    >
      <h1 className="text-xl font-semibold">{t("errorBoundary.liveSession.title")}</h1>
      <p className="max-w-md text-sm text-muted-foreground">
        {t("errorBoundary.liveSession.description")}
      </p>
      {import.meta.env.DEV && (
        <pre className="max-w-full overflow-auto rounded bg-muted p-2 text-start text-xs text-muted-foreground">
          {error.message}
        </pre>
      )}
      <div className="flex flex-wrap items-center justify-center gap-2">
        <Button variant="secondary" onClick={reset}>
          {t("errorBoundary.tryAgain")}
        </Button>
        <Button onClick={() => (window.location.href = "/live")}>
          {t("errorBoundary.liveSession.leave")}
        </Button>
      </div>
    </div>
  );
}

function LiveSessionPageInner() {
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const { t, i18n } = useTranslation();
  const { mediumTime } = useLocaleDate();
  const user = useAuthStore((s) => s.user);
  // AF-019: the account joins halaqat as a student (`room_join`). The session
  // role (`isTeacher` and friends) comes from the session state, not from here.
  const joinsRooms = can(user, "room_join");
  const token = useAuthStore((s) => s.token);
  const patchSessionRecitations = usePatchSessionRecitationsCache(id);
  const [teacherPage, setTeacherPage] = useState(1);
  const [studentBrowsePage, setStudentBrowsePage] = useState(1);
  const [autoFollow, setAutoFollow] = useState(true);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [mobileOverflowOpen, setMobileOverflowOpen] = useState(false);
  const [navigatorOpen, setNavigatorOpen] = useState(false);
  const [leaveOpen, setLeaveOpen] = useState(false);
  const [endSessionOpen, setEndSessionOpen] = useState(false);
  const [inviteOpen, setInviteOpen] = useState(false);
  const [inviteNudgeDismissed, setInviteNudgeDismissed] = useState(false);
  const [liveTourOpen, setLiveTourOpen] = useState(false);
  const [endError, setEndError] = useState<string | null>(null);
  const [gradeToast, setGradeToast] = useState<{ grade: string; notes?: string } | null>(null);
  const [elapsedMs, setElapsedMs] = useState(0);
  const hadServerCurrentAyahRef = useRef(false);
  const teacherSeededFromServer = useRef(false);
  const lastBroadcastPageRef = useRef<number | null>(null);
  /** AF-049 T2: she turned a page herself; the first page of the مقرر's سورة no longer applies. */
  const teacherPageChosenRef = useRef(false);
  useEffect(() => {
    teacherSeededFromServer.current = false;
    lastBroadcastPageRef.current = null;
    teacherPageChosenRef.current = false;
    leavingRef.current = false;
    setEnded(false);
  }, [id]);
  const [anotherTab, setAnotherTab] = useState(false);
  const [authExpired, setAuthExpired] = useState(false);
  /** AF-030: the حلقة moved to Google Meet; holds the join code for «انتقلي الآن». */
  // W4: `notice` is the switch answer's `meet_open` lines, for the one who switched.
  const [movedToMeet, setMovedToMeet] = useState<MovedToMeet | null>(null);
  /** AF-030: the server refused the room because the حلقة is on Meet. */
  const [venueIsMeet, setVenueIsMeet] = useState(false);
  const [switchOpen, setSwitchOpen] = useState(false);
  /**
   * She is already leaving (the حلقة ended, it moved to Meet, or she confirmed
   * «مغادرة»): the "leave the session?" guard stands aside.
   */
  const leavingRef = useRef(false);
  /** AF-069: the حلقة is over and its page is opening: no reconnecting, no room on screen. */
  const [ended, setEnded] = useState(false);
  const [announce, setAnnounce] = useState("");
  const [reconnectedToast, setReconnectedToast] = useState(false);
  const [annotationTarget, setAnnotationTarget] = useState<AnnotationTarget | null>(null);
  const [annotationMode, setAnnotationMode] = useState(false);
  const [activeTool, setActiveTool] = useState<SessionToolId>("hand");
  const [clearStrokesOpen, setClearStrokesOpen] = useState(false);
  const [strokeResyncNonce, setStrokeResyncNonce] = useState(0);
  const [currentRecitationId, setCurrentRecitation] = useState<string | null>(null);
  /** Bumped when grading creates a recitation; used as an invalidation signal in existing handlers. */
  const recitationFetchEpochRef = useRef(0);
  /**
   * Deduplicates concurrent `ensureRecitation` POSTs while the first is in
   * flight. AF-069: of one طالبة only; the next one's marks are not hers.
   */
  const ensureRecitationInFlightRef = useRef<{ studentId: string; made: Promise<string | null> } | null>(null);
  const [studentPopover, setStudentPopover] = useState<{
    annotations: ErrorAnnotation[];
    rect: DOMRect;
    pinned: boolean;
  } | null>(null);
  const [studentAudioHover, setStudentAudioHover] = useState<{
    surah: number;
    ayah: number;
    rect: DOMRect;
  } | null>(null);
  const [studentAudioHighlight, setStudentAudioHighlight] = useState<{
    surah: number;
    ayahStart: number;
    ayahEnd: number;
  } | null>(null);

  const [adHocStudentId, setAdHocStudentId] = useState<string | null>(null);
  const [planEndGradeDialogOpen, setPlanEndGradeDialogOpen] = useState(false);
  const [planEndGradePlanId, setPlanEndGradePlanId] = useState<string | null>(null);
  /**
   * AF-069: ending the turn of a طالبة with no recitation in this حلقة yet: the
   * grading panel records what she recited too. Kept whole, so she can still be
   * graded when her phone drops out of the room.
   */
  const [gradeReciter, setGradeReciter] = useState<SessionParticipant | null>(null);
  /** AF-069: the آية tapped in the turn that runs now; never one from the turn before. */
  const [turnRange, setTurnRange] = useState<MushafHighlightRange | null>(null);
  /** What the panel proposes for `gradeReciter`; another طالبة's turn does not change it. */
  const [gradeRange, setGradeRange] = useState<MushafHighlightRange | null>(null);
  const [micPermissionOpen, setMicPermissionOpen] = useState(false);
  const [resumeDismissedStudentId, setResumeDismissedStudentId] = useState<string | null>(null);

  const studentPopoverPinnedRef = useRef(false);
  const hoverCloseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const studentAudioHideTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const cancelHoverCloseTimer = useCallback(() => {
    if (hoverCloseTimerRef.current != null) {
      clearTimeout(hoverCloseTimerRef.current);
      hoverCloseTimerRef.current = null;
    }
  }, []);

  const scheduleHoverClose = useCallback(() => {
    cancelHoverCloseTimer();
    hoverCloseTimerRef.current = window.setTimeout(() => {
      hoverCloseTimerRef.current = null;
      setStudentPopover((prev) => (prev?.pinned ? prev : null));
    }, 200);
  }, [cancelHoverCloseTimer]);

  useLayoutEffect(() => {
    studentPopoverPinnedRef.current = studentPopover?.pinned ?? false;
  }, [studentPopover]);

  useEffect(
    () => () => {
      cancelHoverCloseTimer();
    },
    [cancelHoverCloseTimer],
  );

  const closeStudentPopover = useCallback(() => {
    cancelHoverCloseTimer();
    studentPopoverPinnedRef.current = false;
    setStudentPopover(null);
  }, [cancelHoverCloseTimer]);

  const cancelStudentAudioHideTimer = useCallback(() => {
    if (studentAudioHideTimerRef.current != null) {
      clearTimeout(studentAudioHideTimerRef.current);
      studentAudioHideTimerRef.current = null;
    }
  }, []);

  const scheduleStudentAudioHide = useCallback(
    (delayMs = 5000) => {
      cancelStudentAudioHideTimer();
      studentAudioHideTimerRef.current = window.setTimeout(() => {
        studentAudioHideTimerRef.current = null;
        setStudentAudioHover(null);
      }, delayMs);
    },
    [cancelStudentAudioHideTimer],
  );

  useEffect(
    () => () => {
      cancelStudentAudioHideTimer();
    },
    [cancelStudentAudioHideTimer],
  );

  const {
    loadAnnotations,
    getWordAnnotationClass,
    getWordAnnotations,
    receiveAnnotationFromWs,
    removeAnnotationFromWs,
    annotations: recitationAnnotations,
  } = useAnnotations(currentRecitationId);

  const annotationTargetRef = useRef<AnnotationTarget | null>(null);
  annotationTargetRef.current = annotationTarget;
  const isTeacherRef = useRef(false);

  const loc = i18n.language === "ar" ? "ar" : i18n.language === "fr" ? "fr" : "en";

  const queryClient = useQueryClient();
  /**
   * The حلقة is over: to its page, once. The room's `session-ended` and the
   * answer to her own «إنهاء الحلقة» both come here; the later of the two must
   * not pull her back from wherever she went next.
   */
  const leaveEndedSession = useCallback(() => {
    if (!id || leavingRef.current) return;
    leavingRef.current = true;
    setEnded(true);
    // The page she lands on must not read "running" from the cache.
    queryClient.setQueryData<SessionDetail>(sessionKeys.detail(id), (prev) =>
      prev ? { ...prev, status: "completed" } : prev,
    );
    void queryClient.invalidateQueries({ queryKey: sessionKeys.detail(id) });
    // Nor may the banner there still offer to join it (it is polled every 30 s).
    void queryClient.invalidateQueries({ queryKey: sessionKeys.live(user?.id ?? null) });
    navigate(`/sessions/${id}`, {
      replace: true,
      state: { sessionEndedMessage: t("liveSession.sessionEndedMessage") },
    });
  }, [id, navigate, queryClient, t, user?.id]);

  /**
   * Session plans. Source of truth for the plans list.
   *
   * WebSocket events (`plan_added`, `plan_status_changed`, `plan_reordered`)
   * reconcile through query cache updates on this key.
   */
  const sessionPlansQuery = useSessionRecitations(id, 100, !!id);
  const sessionPlans = sessionPlansQuery.data ?? [];

  const refetchPlans = useCallback(async () => {
    await sessionPlansQuery.refetch();
  }, [sessionPlansQuery]);

  const handlePlanStatusChanged = useCallback(
    (evt: PlanStatusChangedMessage) => {
      let found = false;
      patchSessionRecitations((prev = []) => {
        const idx = prev.findIndex((p) => p.id === evt.recitation_id);
        if (idx === -1) return prev;
        found = true;
        const next = [...prev];
        const row = next[idx]!;
        next[idx] = { ...row, plan_status: evt.plan_status };
        return next;
      });
      if (!found) void refetchPlans();
    },
    [patchSessionRecitations, refetchPlans],
  );

  const onGradeNotification = useCallback(
    (grade: string, notes?: string) => {
      setGradeToast({ grade, notes });
      const gradeLabel = t(`recitations.${grade === "needs_work" ? "needsWork" : grade}`);
      setAnnounce(t("liveSession.gradeAnnouncement", { grade: gradeLabel }));
    },
    [t],
  );

  /**
   * Session detail. Source of truth for `sessionDetail`, gating most other
   * queries on this resolving first.
   *
   * WebSocket events that mutate session state (`session_status_changed`,
   * `reciter_changed`) reconcile through this same cache key.
   *
   * Students on a not-yet-started live URL poll every 10s to auto-enter when
   * the teacher flips status to `in_progress`.
   */
  const sessionDetailQuery = useSessionDetail(id, !!id, {
    refetchWhileNotInProgress: joinsRooms,
  });

  const sessionDetail = sessionDetailQuery.data ?? null;
  const detailErrorStatus =
    (sessionDetailQuery.error as { response?: { status?: number } } | null)?.response?.status;
  // AF-069: only while there is nothing to show. One failed refetch in the
  // middle of a running حلقة must not take the room away.
  const loadError =
    sessionDetailQuery.error && !sessionDetailQuery.data && detailErrorStatus !== 403
      ? userFacingApiError(sessionDetailQuery.error)
      : null;

  // AF-024: a حضوري حلقة has no live room; the page shows its place.
  const inPersonSession = sessionDetail?.delivery_mode === "in_person";

  const isStudentWaitingNotStarted =
    !!user &&
    joinsRooms &&
    !!sessionDetail &&
    !inPersonSession &&
    sessionDetail.status === "scheduled" &&
    user.id !== sessionDetail.teacher_id;
  const sessionOver =
    !inPersonSession && (sessionDetail?.status === "completed" || sessionDetail?.status === "cancelled");

  /**
   * Room detail. Depends on the session's `room_id`. Doesn't change during a
   * session, so a long staleTime is appropriate.
   */
  const roomQuery = useRoom(sessionDetail?.room_id);

  const room = roomQuery.data ?? null;
  const riwaya = (room?.riwaya ?? "hafs") as Riwaya;
  const totalPages = getTotalPages(riwaya);
  /** AF-049: the سورة of this حلقة's مقرر (null for a free حلقة), from the answers already loaded. */
  const courseSurah = pickCourseSurah(sessionDetail, room);
  const loading = sessionDetailQuery.isPending || (!!sessionDetail?.room_id && roomQuery.isPending);

  useEffect(() => {
    if (!id || leavingRef.current) return;
    // Don't bounce on a stale `scheduled` cache while a refetch after start is in flight.
    if (sessionDetailQuery.isPending || sessionDetailQuery.isFetching) return;
    if (!sessionDetailQuery.data || sessionDetailQuery.data.status === "in_progress") return;
    // Students wait on the live page for a حلقة that has not started; teacher
    // (session owner) and other roles keep redirect. AF-069: one that is over
    // (her phone slept through the end) takes a طالبة to its page.
    if (joinsRooms && user?.id !== sessionDetailQuery.data.teacher_id) {
      if (!sessionOver) return;
      if (sessionDetailQuery.data.status === "completed") {
        leaveEndedSession();
        return;
      }
    }
    navigate(`/sessions/${id}`, {
      replace: true,
      state: { liveSessionError: t("liveSession.sessionNotActive") },
    });
  }, [
    id,
    user?.id,
    joinsRooms,
    sessionDetailQuery.data,
    sessionDetailQuery.isPending,
    sessionDetailQuery.isFetching,
    sessionOver,
    leaveEndedSession,
    navigate,
    t,
  ]);

  const sessionReady = !!(
    sessionDetail &&
    room &&
    id &&
    user &&
    token &&
    sessionDetail.status === "in_progress"
  );

  // AF-019 phase 5: the server drops an observer whose teacher is no longer
  // hers (or whose role changed) and refuses her reconnects. After each
  // refused attempt, ask whether she may still listen; if not, stop
  // reconnecting and say why. A session that ended meanwhile goes into the
  // cache, and the redirect above takes her to the session page.
  const isObserverRef = useRef(false);
  const observeAccess = useObserveAccessCheck({
    sessionId: id ?? "",
    isObserving: () => isObserverRef.current,
    onEnded: (fresh) => queryClient.setQueryData(sessionKeys.detail(fresh.id), fresh),
  });

  const sessionState = useSessionState({
    sessionId: id ?? "",
    token: token ?? "",
    myUserId: user?.id ?? "",
    teacherId: sessionDetail?.teacher_id ?? "",
    enabled: sessionReady && !anotherTab && !authExpired && !observeAccess.lost && !ended,
    onSessionEnded: leaveEndedSession,
    onGradeNotification,
    onAnnotationAdded: (annotation) => {
      receiveAnnotationFromWs(annotation);
      if (isTeacherRef.current === false && annotation.annotation_kind === "repeat") {
        setAnnounce(t("annotation.repeatRequested"));
      }
      setStudentPopover((prev) => {
        if (!prev || prev.annotations.length === 0) return prev;
        if (prev.annotations.some((a) => a.id === annotation.id)) return prev;
        const first = prev.annotations[0];
        if (
          annotation.surah === first.surah &&
          annotation.ayah === first.ayah &&
          (annotation.word_position === first.word_position || annotation.word_position === null)
        ) {
          return { ...prev, annotations: [...prev.annotations, annotation] };
        }
        return prev;
      });
    },
    onAnnotationRemoved: (annotationId) => {
      removeAnnotationFromWs(annotationId);
      setStudentPopover((prev) => {
        if (!prev) return prev;
        const next = prev.annotations.filter((a) => a.id !== annotationId);
        if (next.length === 0) return null;
        return { ...prev, annotations: next };
      });
    },
    onAnotherTab: () => setAnotherTab(true),
    onAuthExpired: () => setAuthExpired(true),
    onConnectFailed: observeAccess.check,
    onJoinRejected: (message) => {
      if (message === "Room is full" || message === "Halaqah is full") {
        leavingRef.current = true; // the server let her out already: nothing to ask
        navigate(`/sessions/${id}`, {
          replace: true,
          state: { liveSessionError: t("liveSession.roomFull") },
        });
      }
    },
    onReconnected: () => {
      setReconnectedToast(true);
      setStrokeResyncNonce((n) => n + 1);
    },
    onParticipantJoined: (u) => setAnnounce(t("liveSession.userJoinedAnnounce", { name: u.name })),
    onParticipantLeft: (_userId, name) => {
      if (name) setAnnounce(t("liveSession.userLeftAnnounce", { name }));
    },
    onPlanStatusChanged: handlePlanStatusChanged,
    onVenueChanged: (venue, joinCode) => {
      // Her own switch may have answered first: keep its lines.
      if (venue === "google_meet") setMovedToMeet((prev) => afterBroadcast(prev, joinCode));
    },
    onVenueIsMeet: () => setVenueIsMeet(true),
  });

  isTeacherRef.current = sessionState.isTeacher;
  // Sticky for this page: when the server drops her it also broadcasts
  // `user-left` for her, so she vanishes from her own participant list and
  // `isObserver` falls back to false just when the access check is needed.
  if (sessionState.isObserver) isObserverRef.current = true;

  const planOps = usePlanTransitions(id ?? "");

  const browserSupported = typeof RTCPeerConnection !== "undefined";
  useEffect(() => {
    if (!announce) return;
    const tm = window.setTimeout(() => setAnnounce(""), 4000);
    return () => clearTimeout(tm);
  }, [announce]);

  useEffect(() => {
    if (!reconnectedToast) return;
    const tm = window.setTimeout(() => setReconnectedToast(false), 2600);
    return () => clearTimeout(tm);
  }, [reconnectedToast]);

  const prevReciterRef = useRef<string | null | undefined>(undefined);
  useEffect(() => {
    const rid = sessionState.state.activeReciterId;
    if (prevReciterRef.current === undefined) {
      prevReciterRef.current = rid;
      return;
    }
    if (rid === prevReciterRef.current) return;
    prevReciterRef.current = rid;
    if (rid == null) return;
    const name = sessionState.state.participants.find((p) => p.userId === rid)?.name;
    if (name) setAnnounce(t("liveSession.reciterChangedAnnounce", { name }));
  }, [sessionState.state.activeReciterId, sessionState.state.participants, t]);

  const isTeacher = sessionState.isTeacher;
  // AF-019 phase 2: no invitation prompt when the admin turned invitations off.
  const mayInvite = can(user, "invite");
  // AF-019 (S9): an observer (the admin, a supervisor) listens only: no hand to raise.
  const canRaiseHand = !isTeacher && !sessionState.isObserver;
  // Teacher and students, without observers: "you are alone" ignores who listens.
  const classParticipantCount = sessionState.state.participants.filter((p) => p.role !== "observer").length;
  const isActiveReciter = sessionState.state.activeReciterId === (user?.id ?? "");
  const canPublishAudio = isTeacher || isActiveReciter;
  const studentMemoryQuery = useRoomStudentMemory(
    sessionDetail?.room_id,
    !!sessionDetail?.room_id && isTeacher,
  );
  // AF-019 phase 5 (no hidden listening): who may listen (the admin, a
  // supervisor) connects to the audio only while the session's WebSocket
  // lists her; the server refuses her token otherwise (409 join_session_first)
  // and removes her from the audio when she leaves the list.
  const listensFirst = can(user, "live_observe");
  const livekit = useLivekitConnection({
    sessionId: id ?? "",
    canPublish: canPublishAudio,
    autoConnect:
      !ended &&
      !inPersonSession &&
      (!listensFirst || (sessionState.hasRoomState && sessionState.wsStatus === "connected")),
  });

  // Leaving asks first only while the room itself is on screen. AF-069: every
  // full-screen notice drawn instead of it (ended, another tab, signed out, no
  // access, load error) has its own way out and no question box, so the guard
  // must not hold her there. Read through a ref: a redirect in the same commit
  // already sees it.
  const roomOnScreen =
    sessionReady &&
    !ended &&
    !anotherTab &&
    !authExpired &&
    !observeAccess.lost &&
    !livekit.accessBlock &&
    !loadError;
  const roomOnScreenRef = useRef(false);
  roomOnScreenRef.current = roomOnScreen;
  const blocker = useBlocker(
    ({ currentLocation, nextLocation }) =>
      !leavingRef.current && roomOnScreenRef.current && currentLocation.pathname !== nextLocation.pathname,
  );

  useEffect(() => {
    if (!roomOnScreen) return;
    const onBeforeUnload = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = "";
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => window.removeEventListener("beforeunload", onBeforeUnload);
  }, [roomOnScreen]);

  // --- AF-007: recording (teacher starts and stops; everyone sees the bar) ---
  const publicConfig = usePublicConfig();
  const recordingAvailable = publicConfig?.recording_enabled === true;
  const recording = useSessionRecordingControl({
    sessionId: id,
    enabled: recordingAvailable,
    isTeacher,
    roomIsRecording: livekit.isRecording,
  });
  const [recordConfirmOpen, setRecordConfirmOpen] = useState(false);
  const [recordingNotice, setRecordingNotice] = useState<"started" | "stopped" | null>(null);

  const livePublicQuery = useLivePublicSessions(
    !!id &&
      joinsRooms &&
      (livekit.accessBlock === "forbidden" ||
        detailErrorStatus === 403 ||
        isStudentWaitingNotStarted),
  );
  const myLiveSessionsQuery = useLiveSessionsPolling(
    user?.id ?? null,
    isStudentWaitingNotStarted,
  );
  const livePublicMatch = livePublicQuery.data?.find((s) => s.id === id);
  const ongoingSameRoomSessionId = useMemo(() => {
    if (!isStudentWaitingNotStarted || !sessionDetail?.room_id) return null;
    const roomId = sessionDetail.room_id;
    const fromMine = myLiveSessionsQuery.data?.find((s) => s.room_id === roomId && s.id !== id);
    if (fromMine) return fromMine.id;
    const fromPublic = livePublicQuery.data?.find((s) => s.room_id === roomId && s.id !== id);
    return fromPublic?.id ?? null;
  }, [
    isStudentWaitingNotStarted,
    sessionDetail?.room_id,
    myLiveSessionsQuery.data,
    livePublicQuery.data,
    id,
  ]);
  const roomIdForEnrollment = sessionDetail?.room_id ?? livePublicMatch?.room_id;
  const myEnrollmentQuery = useMyEnrollment(
    roomIdForEnrollment,
    livekit.accessBlock === "forbidden" && !!roomIdForEnrollment,
  );

  const accessBlockedMessageKey = useMemo(() => {
    if (livekit.accessBlock === "not_live") return "live.notLive";
    // AF-030: handled by the move to the join link.
    if (livekit.accessBlock === "venue_is_meet") return null;
    if (livekit.accessBlock !== "forbidden") return null;
    if (
      myEnrollmentQuery.data?.status === "pending" ||
      livePublicMatch?.my_enrollment_status === "pending"
    ) {
      return "live.pendingApproval";
    }
    return "live.notEnrolled";
  }, [
    livekit.accessBlock,
    myEnrollmentQuery.data?.status,
    livePublicMatch?.my_enrollment_status,
  ]);

  const waitingForAccessGate =
    livekit.accessBlock === "forbidden" &&
    joinsRooms &&
    (livePublicQuery.isPending || (!!roomIdForEnrollment && myEnrollmentQuery.isPending));

  const waitingForTokenGate =
    detailErrorStatus === 403 &&
    !livekit.accessBlock &&
    (livekit.status === "idle" || livekit.status === "requesting_token");

  const elapsedLabel = formatElapsed(elapsedMs);
  const micState: "publishing" | "muted" | "blocked" | "listener" = !canPublishAudio
    ? "listener"
    : livekit.micError != null
      ? "blocked"
      : livekit.isMicEnabled
        ? "publishing"
        : "muted";

  useEffect(() => {
    if (livekit.micError === "browser_denied") {
      setMicPermissionOpen(true);
    }
  }, [livekit.micError]);

  // --- Screen sharing (teacher shares; everyone else views) ---
  const remoteShare = livekit.remoteScreenShare;
  const [studentView, setStudentView] = useState<"screen" | "content">("screen");
  const prevShareSidRef = useRef<string | null>(null);
  useEffect(() => {
    const sid = remoteShare.trackSid;
    const prev = prevShareSidRef.current;
    prevShareSidRef.current = sid;
    if (sid === prev) return;
    // A new share always shows, even if the student had switched to the Mushaf.
    if (sid) setStudentView("screen");
    if (isTeacher) return;
    if (sid && !prev) setAnnounce(t("liveSession.screenShare.startedAnnounce"));
    else if (!sid && prev) setAnnounce(t("liveSession.screenShare.endedAnnounce"));
  }, [remoteShare.trackSid, isTeacher, t]);

  const prevSelfSharingRef = useRef(false);
  useEffect(() => {
    const now = livekit.isScreenSharing;
    if (now === prevSelfSharingRef.current) return;
    prevSelfSharingRef.current = now;
    setAnnounce(
      t(
        now
          ? "liveSession.screenShare.selfStartedAnnounce"
          : "liveSession.screenShare.selfEndedAnnounce",
      ),
    );
  }, [livekit.isScreenSharing, t]);

  // Toast for everyone when the room's recording starts or stops. The first
  // value after (re)connecting only sets the baseline: a late joiner gets the
  // bar, not a toast.
  const prevRoomRecordingRef = useRef<boolean | null>(null);
  useEffect(() => {
    if (livekit.status !== "connected") {
      prevRoomRecordingRef.current = null;
      return;
    }
    const now = livekit.isRecording;
    const prev = prevRoomRecordingRef.current;
    prevRoomRecordingRef.current = now;
    if (prev === null || prev === now) return;
    setRecordingNotice(now ? "started" : "stopped");
    setAnnounce(t(now ? "recording.startedToast" : "recording.stoppedToast"));
  }, [livekit.isRecording, livekit.status, t]);
  useEffect(() => {
    if (!recordingNotice) return;
    const tm = window.setTimeout(() => setRecordingNotice(null), 4000);
    return () => window.clearTimeout(tm);
  }, [recordingNotice]);

  const { isRecording: selfRecording, stop: stopRecording, start: startRecording } = recording;
  const handleToggleRecord = useCallback(() => {
    if (selfRecording) stopRecording();
    else setRecordConfirmOpen(true);
  }, [selfRecording, stopRecording]);

  const { startScreenShare, stopScreenShare, isScreenSharing } = livekit;
  // Called straight from the click: no await before the picker opens.
  const handleToggleScreenShare = useCallback(() => {
    if (isScreenSharing) void stopScreenShare();
    else void startScreenShare();
  }, [isScreenSharing, startScreenShare, stopScreenShare]);

  const handleToggleMic = useCallback(() => {
    if (livekit.micError === "browser_denied") {
      setMicPermissionOpen(true);
      return;
    }
    livekit.clearMicError();
    void livekit.setMicEnabled(!livekit.isMicEnabled);
  }, [livekit]);

  const handleMicPermissionRetry = useCallback(() => {
    livekit.clearMicError();
    setMicPermissionOpen(false);
    void livekit.setMicEnabled(true);
  }, [livekit]);

  const handleMicPermissionDismiss = useCallback(() => {
    livekit.clearMicError();
    setMicPermissionOpen(false);
  }, [livekit]);

  /** When a student is set as active reciter, turn on pen/annotation mode so the teacher can mark without an extra click. */
  useEffect(() => {
    if (!sessionReady || !isTeacher || !sessionDetail) return;
    const rid = sessionState.state.activeReciterId;
    const tid = sessionDetail.teacher_id;
    if (!rid || rid === tid) return;
    if (sessionState.state.contentMode === "board") return;
    setAnnotationMode(true);
    setActiveTool("annotate");
  }, [sessionReady, isTeacher, sessionDetail, sessionState.state.activeReciterId, sessionState.state.contentMode]);

  const setCurrentPage = sessionState.setCurrentPage;
  const setCurrentAyah = sessionState.setCurrentAyah;
  const wsStatus = sessionState.wsStatus;
  const hasRoomState = sessionState.hasRoomState;
  const roomCurrentPage = sessionState.state.currentPage;
  const prevWsStatusForPageRef = useRef(wsStatus);

  useEffect(() => {
    const prev = prevWsStatusForPageRef.current;
    prevWsStatusForPageRef.current = wsStatus;
    // After (re)connect, force a page broadcast so students catch up.
    if (
      wsStatus === "connected" &&
      (prev === "connecting" || prev === "reconnecting")
    ) {
      lastBroadcastPageRef.current = null;
    }
  }, [wsStatus]);

  // AF-049 T2: the page sent wins, then the current آية; with neither, the
  // first page of the مقرر's سورة (page 1 in a free حلقة, as before).
  const followedPage = useMemo(
    () =>
      liveFirstPage({
        serverPage: roomCurrentPage,
        serverAyah: sessionState.state.currentAyah,
        courseSurah,
        riwaya,
      }),
    [roomCurrentPage, sessionState.state.currentAyah, courseSurah, riwaya],
  );

  const page = isTeacher
    ? teacherPage
    : autoFollow
      ? followedPage
      : studentBrowsePage;

  const noopPage = useCallback(() => {}, []);

  const goPage = useCallback(
    (p: number) => {
      const next = Math.min(totalPages, Math.max(1, p));
      if (isTeacher) {
        syncdbg(
          `goPage isTeacher=${isTeacher} autoFollow=${autoFollow} target=${next} branch=broadcast`,
        );
        // Mark as already broadcast so the seed/reconnect effect does not send a second time.
        lastBroadcastPageRef.current = next;
        teacherPageChosenRef.current = true;
        setTeacherPage(next);
        syncdbg(`setCurrentPage callSite=goPage page=${next}`);
        setCurrentPage(next);
      } else if (!autoFollow) {
        syncdbg(
          `goPage isTeacher=${isTeacher} autoFollow=${autoFollow} target=${next} branch=studentBrowse`,
        );
        setStudentBrowsePage(next);
      } else {
        syncdbg(
          `goPage isTeacher=${isTeacher} autoFollow=${autoFollow} target=${next} branch=BAIL-student-autoFollow`,
        );
      }
    },
    [isTeacher, autoFollow, totalPages, setCurrentPage],
  );

  const canNavigate = isTeacher || (!isTeacher && !autoFollow);
  const contentMode = sessionState.state.contentMode;
  const isBoardMode = contentMode === "board";
  const contentSurfaceReady = sessionState.hasRoomState;
  const mushafNavigate = canNavigate && !isBoardMode;
  const navigatorSide = i18n.language?.startsWith("ar") ? "right" : "left";

  /** Spotlight tour once per new live session for the teacher (unless opted out). */
  useEffect(() => {
    if (!isTeacher || !user?.id || !id || !contentSurfaceReady) return;
    if (hasOptedOutOfLiveSessionTour(user.id)) return;
    if (hasSeenLiveTourForSession(id)) return;
    const timer = window.setTimeout(() => setLiveTourOpen(true), 700);
    return () => window.clearTimeout(timer);
  }, [isTeacher, user?.id, id, contentSurfaceReady]);

  const finishLiveTour = useCallback(() => {
    if (id) markLiveTourSeenForSession(id);
    setLiveTourOpen(false);
  }, [id]);

  /** One-shot: legacy hifz sessions were seeded as board — force mushaf as the default on first join. */
  const mushafDefaultAppliedForSessionRef = useRef<string | null>(null);
  useEffect(() => {
    if (!id || !isTeacher || !sessionState.hasRoomState) return;
    if (mushafDefaultAppliedForSessionRef.current === id) return;
    mushafDefaultAppliedForSessionRef.current = id;
    if (sessionState.state.contentMode === "board") {
      sessionState.setContentMode("mushaf");
    }
  }, [
    id,
    isTeacher,
    sessionState.hasRoomState,
    sessionState.state.contentMode,
    sessionState.setContentMode,
  ]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!sessionReady || anotherTab || isBoardMode) return;
      const el = e.target as HTMLElement;
      if (el.closest("input,textarea,[contenteditable=true]")) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setNavigatorOpen(true);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [sessionReady, anotherTab, isBoardMode]);

  useEffect(() => {
    if (!isBoardMode) return;
    setAnnotationMode(false);
    setActiveTool((tool) => (tool === "annotate" ? "hand" : tool));
    setAnnotationTarget(null);
    setNavigatorOpen(false);
  }, [isBoardMode]);

  const strokeSurfacePage = isBoardMode ? null : page;
  const surfaceStrokes = useMemo(
    () =>
      sessionState.strokes.filter((s) =>
        strokeSurfacePage == null ? s.page == null : s.page === strokeSurfacePage,
      ),
    [sessionState.strokes, strokeSurfacePage],
  );

  const drawingEnabled =
    isTeacher && (activeTool === "pen" || activeTool === "highlighter");
  const drawColor =
    activeTool === "highlighter" ? STROKE_COLORS.highlighter : STROKE_COLORS.pen;
  const drawWidth =
    activeTool === "highlighter" ? STROKE_WIDTH.highlighter : STROKE_WIDTH.pen;

  useEffect(() => {
    if (!sessionReady || !id) return;
    const ac = new AbortController();
    const filter = isBoardMode ? ("board" as const) : page;
    const surfacePage = isBoardMode ? null : page;
    void fetchSessionStrokes(id, filter, ac.signal)
      .then((rows) => {
        if (ac.signal.aborted) return;
        sessionState.replaceSurfaceStrokes(surfacePage, rows);
      })
      .catch(() => {
        /* ignore abort / transient */
      });
    return () => ac.abort();
    // Resync on reconnect via strokeResyncNonce.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- replaceSurfaceStrokes is stable
  }, [sessionReady, id, isBoardMode, page, strokeResyncNonce]);

  const handleStrokeComplete = useCallback(
    (points: StrokePoint[]) => {
      if (!isTeacher || !id || !user?.id || points.length === 0) return;
      const color = drawColor;
      const width = drawWidth;
      // Keep every stroke visible immediately — a single pending slot used to
      // drop the previous line when the next one finished before the WS ack.
      sessionState.addLocalStroke({
        id: `local:${crypto.randomUUID()}`,
        session_id: id,
        page: strokeSurfacePage,
        points,
        color,
        width,
        created_by: user.id,
        created_at: new Date().toISOString(),
      });
      sessionState.sendStrokeAdd({
        page: strokeSurfacePage,
        points,
        color,
        width,
      });
    },
    [
      isTeacher,
      id,
      user?.id,
      drawColor,
      drawWidth,
      strokeSurfacePage,
      sessionState.addLocalStroke,
      sessionState.sendStrokeAdd,
    ],
  );

  const whiteboardOverlay = (
    <WhiteboardLayer
      strokes={surfaceStrokes}
      drawingEnabled={drawingEnabled}
      color={drawColor}
      width={drawWidth}
      onStrokeComplete={handleStrokeComplete}
    />
  );

  const handleContentModeChange = useCallback(
    (mode: typeof contentMode) => {
      if (!isTeacher || mode === contentMode) return;
      sessionState.setContentMode(mode);
    },
    [isTeacher, contentMode, sessionState.setContentMode],
  );

  useEffect(() => {
    const lastBroadcast = lastBroadcastPageRef.current;
    syncdbg(
      `teacherPage-effect run teacherPage=${teacherPage} lastBroadcastPageRef=${lastBroadcast} isTeacher=${isTeacher} hasRoomState=${hasRoomState} wsStatus=${wsStatus} seeded=${teacherSeededFromServer.current} roomCurrentPage=${roomCurrentPage ?? "null"}`,
    );

    if (!isTeacher || !hasRoomState || wsStatus !== "connected") {
      syncdbg(
        `teacherPage-effect decision=skipped-other reason=gate isTeacher=${isTeacher} hasRoomState=${hasRoomState} wsStatus=${wsStatus}`,
      );
      return;
    }

    // One-shot seed from room-state before any broadcast (avoids overwriting
    // a restored page with the local default of 1). AF-049 T2: with no page
    // sent yet, a حلقة of a مقرر with a سورة opens on that سورة's first page
    // unless she already turned a page; a free حلقة keeps page 1. A reconnect
    // never comes back here.
    if (!teacherSeededFromServer.current) {
      teacherSeededFromServer.current = true;
      const seed = teacherSeed({
        serverPage: roomCurrentPage,
        teacherPage,
        pageChosen: teacherPageChosenRef.current,
        courseSurah,
        riwaya,
      });
      if (seed.action === "adoptServer") {
        syncdbg(
          `teacherPage-effect decision=skipped-other reason=seed-from-server page=${seed.page}`,
        );
        setTeacherPage(seed.page);
        lastBroadcastPageRef.current = seed.page;
        return;
      }
      if (seed.action === "send") {
        syncdbg(`teacherPage-effect decision=sent reason=course-surah page=${seed.page}`);
        setTeacherPage(seed.page);
        lastBroadcastPageRef.current = seed.page;
        setCurrentPage(seed.page);
        return;
      }
      syncdbg(`teacherPage-effect decision=skipped-other reason=seed-mark-only`);
    }

    if (lastBroadcastPageRef.current === teacherPage) {
      syncdbg(
        `teacherPage-effect decision=skipped-guard teacherPage=${teacherPage} lastBroadcastPageRef=${lastBroadcastPageRef.current}`,
      );
      return;
    }
    syncdbg(`teacherPage-effect decision=sent teacherPage=${teacherPage}`);
    lastBroadcastPageRef.current = teacherPage;
    syncdbg(`setCurrentPage callSite=teacherPage-effect page=${teacherPage}`);
    setCurrentPage(teacherPage);
  }, [
    isTeacher,
    hasRoomState,
    wsStatus,
    teacherPage,
    roomCurrentPage,
    setCurrentPage,
    courseSurah,
    riwaya,
  ]);

  const activeReciterId = sessionState.state.activeReciterId;
  const activeReciterIdRef = useRef<string | null>(null);
  activeReciterIdRef.current = activeReciterId;
  useEffect(() => {
    if (activeReciterId) setTurnRange(null);
  }, [activeReciterId]);

  const broadcastAyahToRoom = useCallback(
    (data: { surah: number; ayah: number }) => {
      setCurrentAyah(data.surah, data.ayah);
      const reciter = activeReciterIdRef.current;
      if (!reciter) return;
      const range = { surah: data.surah, ayahStart: data.ayah, ayahEnd: data.ayah };
      setTurnRange(range);
      if (gradeReciter?.userId === reciter) setGradeRange(range);
    },
    [setCurrentAyah, gradeReciter?.userId],
  );

  const interaction = useMushafInteraction({
    initialPage: page,
    riwaya,
    onPageChange: isTeacher ? goPage : autoFollow ? noopPage : goPage,
    onAyahSelect: sessionState.isTeacher ? broadcastAyahToRoom : undefined,
    // Students follow page via WS `current-page` / room-state — not highlight-driven jumps.
    followHighlightPage: isTeacher,
  });

  const { setHighlightRange, setActiveWord } = interaction;

  const handleStudentWordEnter = useCallback(
    (data: MushafWordClickData) => {
      if (studentPopoverPinnedRef.current) return;
      if (!data.rect) return;
      const found = getWordAnnotations(data.surah, data.ayah, data.wordIndex);
      if (!shouldShowStudentPopoverContent(found)) return;
      cancelHoverCloseTimer();
      studentPopoverPinnedRef.current = false;
      setStudentPopover({ annotations: found, rect: data.rect, pinned: false });
    },
    [getWordAnnotations, cancelHoverCloseTimer],
  );

  const handleStudentWordLeave = useCallback(() => {
    if (studentPopoverPinnedRef.current) return;
    scheduleHoverClose();
  }, [scheduleHoverClose]);

  const handleStudentAyahMarkerEnter = useCallback(
    (data: { surah: number; ayah: number; rect?: DOMRect }) => {
      if (!data.rect) return;
      cancelStudentAudioHideTimer();
      setStudentAudioHover({
        surah: data.surah,
        ayah: data.ayah,
        rect: data.rect,
      });
    },
    [cancelStudentAudioHideTimer],
  );

  const handleStudentAyahMarkerLeave = useCallback(() => {
    scheduleStudentAudioHide(2000);
  }, [scheduleStudentAudioHide]);

  const handleStudentWordClick = useCallback(
    (data: MushafWordClickData) => {
      const found = getWordAnnotations(data.surah, data.ayah, data.wordIndex);
      if (found.length > 0 && data.rect) {
        if (!shouldShowStudentPopoverContent(found)) {
          interaction.handleWordClick(data);
          return;
        }
        cancelHoverCloseTimer();
        studentPopoverPinnedRef.current = true;
        setStudentPopover({ annotations: found, rect: data.rect, pinned: true });
        return;
      }
      interaction.handleWordClick(data);
    },
    [getWordAnnotations, interaction, cancelHoverCloseTimer],
  );

  const syncSurah = sessionState.state.currentAyah?.surah;
  const syncAyah = sessionState.state.currentAyah?.ayah;

  useEffect(() => {
    if (!isTeacher && !autoFollow) return;
    if (syncSurah != null && syncAyah != null) {
      setHighlightRange({ surah: syncSurah, ayahStart: syncAyah, ayahEnd: syncAyah });
      hadServerCurrentAyahRef.current = true;
    } else if (hadServerCurrentAyahRef.current) {
      setHighlightRange(null);
      setActiveWord(null);
      hadServerCurrentAyahRef.current = false;
    }
  }, [syncSurah, syncAyah, autoFollow, isTeacher, setHighlightRange, setActiveWord]);

  /** Teacher: when a plan gets the mic (in_progress), jump the mushaf to that turn and sync ayah for the room. */
  const sessionPlansRef = useRef(sessionPlans);
  sessionPlansRef.current = sessionPlans;
  const goToAyahForMicRef = useRef(interaction.goToAyah);
  goToAyahForMicRef.current = interaction.goToAyah;
  const setCurrentAyahForMicRef = useRef(sessionState.setCurrentAyah);
  setCurrentAyahForMicRef.current = sessionState.setCurrentAyah;
  const activeMicNavKey = useMemo(() => {
    const active = sessionPlans.find((p) => p.plan_status === "in_progress");
    return active ? `${active.id}:${active.surah}:${active.ayah_start}` : null;
  }, [sessionPlans]);
  useEffect(() => {
    if (!isTeacher || !sessionReady || anotherTab || !activeMicNavKey) return;
    const active = sessionPlansRef.current.find((p) => p.plan_status === "in_progress");
    if (!active) return;
    goToAyahForMicRef.current(active.surah, active.ayah_start);
    setCurrentAyahForMicRef.current(active.surah, active.ayah_start);
  }, [isTeacher, sessionReady, anotherTab, activeMicNavKey]);

  const closeAnnotationToolbar = useCallback(() => setAnnotationTarget(null), []);

  const handleLiveWordClick = useCallback(
    (data: MushafWordClickData) => {
      interaction.handleWordClick(data);
      if (annotationMode && isTeacher && data.rect) {
        setAnnotationTarget({
          surah: data.surah,
          ayah: data.ayah,
          wordIndex: data.wordIndex,
          rect: data.rect,
        });
      }
    },
    [interaction, annotationMode, isTeacher],
  );

  useEffect(() => {
    if (!annotationMode) setAnnotationTarget(null);
  }, [annotationMode]);

  useEffect(() => {
    if (!annotationMode && activeTool === "annotate") setActiveTool("hand");
  }, [annotationMode, activeTool]);

  const handleToolChange = useCallback((tool: SessionToolId) => {
    if (tool === "annotate" && sessionState.state.contentMode === "board") return;
    setActiveTool(tool);
    setAnnotationMode(tool === "annotate");
  }, [sessionState.state.contentMode]);

  const handleToggleAnnotation = useCallback(() => {
    if (sessionState.state.contentMode === "board") return;
    setAnnotationMode((m) => {
      const next = !m;
      setActiveTool(next ? "annotate" : "hand");
      return next;
    });
  }, [sessionState.state.contentMode]);

  const handleAutoFollowToggle = useCallback(() => {
    setAutoFollow((prev) => {
      if (prev) {
        // AF-049 T2: with no page sent yet, the مقرر's سورة (else 1, as before).
        setStudentBrowsePage(sessionState.state.currentPage ?? liveFirstPage({ courseSurah, riwaya }));
        return false;
      }
      return true;
    });
  }, [sessionState.state.currentPage, courseSurah, riwaya]);

  const navCornerLabels = useMemo(() => {
    const { startSurah, endSurah } = getSurahRangeOnPage(page, riwaya);
    const [s, a] = getSurahAyahAtPageStart(page, riwaya);
    const juzAtPageStart = findJuzStartingAtPage(page, riwaya);
    const juz = juzAtPageStart ?? getJuz(getJuzForAyah(s, a, riwaya));
    const surahLabel =
      startSurah === endSurah
        ? getSurahName(startSurah, loc)
        : `${getSurahName(startSurah, loc)} – ${getSurahName(endSurah, loc)}`;
    const hizbN = getHizbForAyah(s, a, riwaya);
    return { surahLabel, juzN: juz?.number ?? 0, hizbN };
  }, [page, riwaya, loc]);

  // AF-049 T4: «المقرر: سورة …» in the live chrome. For the أميرة, while the
  // page on screen is outside the سورة, it becomes «العودة إلى سورة المقرر».
  const courseMark = useMemo(() => {
    if (courseSurah == null) return null;
    const outside = !pageShowsSurah(page, courseSurah, riwaya);
    const label = t("liveSession.courseSurah", { surah: getSurahName(courseSurah, loc) });
    if (outside && isTeacher && mushafNavigate) {
      return {
        label,
        backLabel: t("recitations.backToCourseSurah"),
        onBack: () => goPage(getPageForSurahStart(courseSurah, riwaya)),
      };
    }
    return { label };
  }, [courseSurah, page, riwaya, loc, isTeacher, mushafNavigate, goPage, t]);

  // AF-069: the clock counts from the real start, not from the planned time.
  const clockFrom = sessionDetail?.started_at ?? sessionDetail?.scheduled_at;
  useEffect(() => {
    if (!clockFrom) return;
    const start = new Date(clockFrom).getTime();
    const tick = () => setElapsedMs(Math.max(0, Date.now() - start));
    tick();
    const idTimer = window.setInterval(tick, 1000);
    return () => clearInterval(idTimer);
  }, [clockFrom]);

  const activeReciterParticipant = useMemo(() => {
    const rid = sessionState.state.activeReciterId;
    if (!rid) return null;
    return sessionState.state.participants.find((p) => p.userId === rid) ?? null;
  }, [sessionState.state.activeReciterId, sessionState.state.participants]);

  const activeStudentMemory = useMemo(() => {
    const sid = activeReciterParticipant?.userId;
    if (!sid) return null;
    return studentMemoryQuery.data?.find((r) => r.student_id === sid) ?? null;
  }, [activeReciterParticipant?.userId, studentMemoryQuery.data]);

  const showResumeCard =
    sessionState.isTeacher &&
    !!activeStudentMemory &&
    hasMemoryContent(activeStudentMemory) &&
    resumeDismissedStudentId !== activeStudentMemory.student_id;

  useEffect(() => {
    setResumeDismissedStudentId(null);
  }, [activeReciterParticipant?.userId]);

  const planEndGradePlan = useMemo(() => {
    if (planEndGradePlanId) return sessionPlans.find((x) => x.id === planEndGradePlanId) ?? null;
    // Marking a word of hers meanwhile records one: then that is the one to grade.
    return openRecitationOf(sessionPlans, gradeReciter?.userId);
  }, [planEndGradePlanId, sessionPlans, gradeReciter]);

  // AF-069: once it exists the panel stays with that recitation. When it turns
  // out to be graded already (the answer was lost on the way), the panel closes
  // below instead of recording another.
  useEffect(() => {
    if (gradeReciter && !planEndGradePlanId && planEndGradePlan) setPlanEndGradePlanId(planEndGradePlan.id);
  }, [gradeReciter, planEndGradePlanId, planEndGradePlan]);

  const planEndGradeParticipant = useMemo((): SessionParticipant | null => {
    if (gradeReciter) return gradeReciter;
    const plan = planEndGradePlan;
    if (!plan?.student_id) return null;
    const part = sessionState.state.participants.find((x) => x.userId === plan.student_id);
    if (part) return part;
    return {
      userId: plan.student_id,
      name: plan.student_name ?? "—",
      role: "student",
      isMuted: true,
      joinedAt: "",
    };
  }, [gradeReciter, planEndGradePlan, sessionState.state.participants]);

  /** Student-only: show a fixed notice when this user's plan row is paused or skipped by the teacher. */
  const studentPlanNoticeKind = useMemo((): StudentPlanNoticeKind | null => {
    if (sessionState.isTeacher || !user?.id) return null;
    const mine = sessionPlans.filter((p) => p.student_id === user.id);
    if (mine.some((p) => p.plan_status === "paused")) return "paused";
    if (mine.some((p) => p.plan_status === "skipped")) return "skipped";
    return null;
  }, [sessionState.isTeacher, user?.id, sessionPlans]);

  /** Teacher: compact “who is reciting” control; opens participant drawer (same as in-drawer NOW card). */
  const teacherReciterPeek = useMemo((): TeacherReciterPeek | null => {
    if (!isTeacher || !sessionDetail?.teacher_id) return null;
    const tid = sessionDetail.teacher_id;
    const plan = sessionPlans.find((p) => p.plan_status === "in_progress") ?? null;
    // AF-069: the one who has the turn, even when another's recitation is still open.
    const rid = sessionState.state.activeReciterId;
    if (rid && rid !== tid && plan?.student_id !== rid) {
      const part = sessionState.state.participants.find((p) => p.userId === rid);
      if (part) return { kind: "mic", studentName: part.name };
    }
    if (plan?.student_id) {
      const part = sessionState.state.participants.find((p) => p.userId === plan.student_id);
      const name = part?.name ?? plan.student_name ?? "—";
      return { kind: "plan", plan, studentName: name };
    }
    return null;
  }, [
    isTeacher,
    sessionDetail?.teacher_id,
    sessionPlans,
    sessionState.state.activeReciterId,
    sessionState.state.participants,
  ]);

  useEffect(() => {
    if (!planEndGradeDialogOpen || !planEndGradePlanId) return;
    const p = sessionPlans.find((x) => x.id === planEndGradePlanId);
    if (!p || p.plan_status === "completed" || p.plan_status === "skipped") {
      setPlanEndGradeDialogOpen(false);
      setPlanEndGradePlanId(null);
      setGradeReciter(null);
      setGradeRange(null);
    }
  }, [planEndGradeDialogOpen, planEndGradePlanId, sessionPlans]);

  const openGradeForPlan = useCallback((planId: string) => {
    setGradeReciter(null);
    setPlanEndGradePlanId(planId);
    setPlanEndGradeDialogOpen(true);
    setDrawerOpen(false);
  }, []);
  const closeGrade = useCallback(() => {
    setGradeReciter(null);
    setGradeRange(null);
    setPlanEndGradePlanId(null);
    setPlanEndGradeDialogOpen(false);
  }, []);
  /** AF-069: what to record for a turn with no recitation yet; she can change it in the panel. */
  const proposedRange = useMemo((): MushafHighlightRange => {
    if (turnRange) return turnRange;
    const { surah, ayah } = firstAyahOnScreen(page, courseSurah, riwaya);
    return { surah, ayahStart: ayah, ayahEnd: ayah };
  }, [turnRange, page, courseSurah, riwaya]);
  /**
   * AF-069: «إنهاء التسميع», and «إنهاء وتقييم» beside the طالبة who has the
   * turn. «إعطاء الدور» only passes the microphone and records nothing, so her
   * recitation may still be planned, or not exist: she can be graded either way.
   */
  const endReciterTurn = useCallback(() => {
    const reciter = activeReciterParticipant?.role === "student" ? activeReciterParticipant : null;
    const plan = reciter
      ? openRecitationOf(sessionPlans, reciter.userId)
      : sessionPlans.find((p) => p.plan_status === "in_progress");
    if (plan) {
      openGradeForPlan(plan.id);
    } else if (reciter) {
      setPlanEndGradePlanId(null);
      setGradeReciter(reciter);
      setGradeRange(proposedRange);
      setPlanEndGradeDialogOpen(true);
      setDrawerOpen(false);
    } else {
      setDrawerOpen(true);
    }
  }, [activeReciterParticipant, sessionPlans, openGradeForPlan, proposedRange]);

  const offlineSessionStudents = useMemo(() => {
    const att = sessionDetail?.attendance;
    if (!att?.length || !sessionDetail?.teacher_id) return [];
    const onlineIds = new Set(sessionState.state.participants.map((p) => p.userId));
    const planStudentIds = new Set(
      sessionPlans.map((r) => r.student_id).filter((id): id is string => Boolean(id)),
    );
    const tid = sessionDetail.teacher_id;
    const out: { student_id: string; student_name: string }[] = [];
    for (const row of att) {
      if (!row.student_id || row.student_id === tid) continue;
      if (onlineIds.has(row.student_id)) continue;
      if (planStudentIds.has(row.student_id)) continue;
      out.push({ student_id: row.student_id, student_name: row.student_name });
    }
    return out;
  }, [sessionDetail?.attendance, sessionDetail?.teacher_id, sessionState.state.participants, sessionPlans]);

  const { start: startPlan } = planOps;
  const ensureRecitationMutation = useCreateRecitation(
    id ?? "",
    () => {},
    () => setAnnounce(t("annotation.creationFailed")),
  );

  const ensureRecitation = useCallback(async (): Promise<string | null> => {
    if (currentRecitationId) return currentRecitationId;
    if (!activeReciterParticipant?.userId) {
      setAnnounce(t("annotation.noActiveReciter"));
      return null;
    }
    if (!id || !sessionDetail?.room_id) {
      setAnnounce(t("annotation.creationFailed"));
      return null;
    }
    const studentId = activeReciterParticipant.userId;
    if (ensureRecitationInFlightRef.current?.studentId === studentId) {
      return ensureRecitationInFlightRef.current.made;
    }
    const p = (async () => {
      try {
        const data = await ensureRecitationMutation.mutateAsync({
          student_id: studentId,
          room_id: sessionDetail.room_id,
          session_id: id!,
          surah: proposedRange.surah,
          ayah_start: proposedRange.ayahStart,
          ayah_end: proposedRange.ayahEnd,
          riwaya,
        });
        recitationFetchEpochRef.current++;
        setAnnounce(t("annotation.recitationCreated"));
        // AF-069: she is reciting it now, so it does not wait under «التالية».
        // The mark never waits for this, and the turn is not taken back from
        // another طالبة who got it meanwhile.
        if (activeReciterIdRef.current === data.student_id) void startPlan(data.id).catch(() => {});
        return data.id;
      } catch {
        setAnnounce(t("annotation.creationFailed"));
        return null;
      }
    })();
    ensureRecitationInFlightRef.current = { studentId, made: p };
    return p.finally(() => {
      if (ensureRecitationInFlightRef.current?.made === p) ensureRecitationInFlightRef.current = null;
    });
  }, [
    currentRecitationId,
    activeReciterParticipant?.userId,
    id,
    sessionDetail?.room_id,
    proposedRange,
    riwaya,
    startPlan,
    t,
  ]);

  const handleMarkAnnotationError = useCallback(
    (severity: ErrorSeverity, category: ErrorCategory, comment?: string) => {
      if (!annotationTarget) return;
      void (async () => {
        const recId = currentRecitationId ?? (await ensureRecitation());
        if (!recId) return;
        sessionState.sendCreateAnnotation({
          recitation_id: recId,
          surah: annotationTarget.surah,
          ayah: annotationTarget.ayah,
          word_position: annotationTarget.wordIndex,
          error_severity: severity,
          error_category: category,
          teacher_comment: comment ?? null,
          annotation_kind: "error",
        });
        closeAnnotationToolbar();
      })();
    },
    [
      annotationTarget,
      currentRecitationId,
      ensureRecitation,
      sessionState.sendCreateAnnotation,
      closeAnnotationToolbar,
    ],
  );

  const handleAnnotationComment = useCallback(
    (comment: string) => {
      if (!annotationTarget) return;
      void (async () => {
        const recId = currentRecitationId ?? (await ensureRecitation());
        if (!recId) return;
        sessionState.sendCreateAnnotation({
          recitation_id: recId,
          surah: annotationTarget.surah,
          ayah: annotationTarget.ayah,
          word_position: annotationTarget.wordIndex,
          error_severity: "khafi",
          error_category: "other",
          teacher_comment: comment,
          annotation_kind: "note",
        });
        closeAnnotationToolbar();
      })();
    },
    [
      annotationTarget,
      currentRecitationId,
      ensureRecitation,
      sessionState.sendCreateAnnotation,
      closeAnnotationToolbar,
    ],
  );

  const handleAnnotationRepeat = useCallback(() => {
    if (!annotationTarget) return;
    void (async () => {
      const recId = currentRecitationId ?? (await ensureRecitation());
      if (!recId) return;
      sessionState.sendCreateAnnotation({
        recitation_id: recId,
        surah: annotationTarget.surah,
        ayah: annotationTarget.ayah,
        word_position: annotationTarget.wordIndex,
        error_severity: "khafi",
        error_category: "other",
        teacher_comment: null,
        annotation_kind: "repeat",
      });
      closeAnnotationToolbar();
    })();
  }, [
    annotationTarget,
    currentRecitationId,
    ensureRecitation,
    sessionState.sendCreateAnnotation,
    closeAnnotationToolbar,
  ]);

  const handleAnnotationGood = useCallback(() => {
    if (!annotationTarget) return;
    void (async () => {
      const recId = currentRecitationId ?? (await ensureRecitation());
      if (!recId) return;
      sessionState.sendCreateAnnotation({
        recitation_id: recId,
        surah: annotationTarget.surah,
        ayah: annotationTarget.ayah,
        word_position: annotationTarget.wordIndex,
        error_severity: "khafi",
        error_category: "other",
        teacher_comment: null,
        annotation_kind: "good",
      });
      closeAnnotationToolbar();
    })();
  }, [
    annotationTarget,
    currentRecitationId,
    ensureRecitation,
    sessionState.sendCreateAnnotation,
    closeAnnotationToolbar,
  ]);

  useEffect(() => {
    if (!currentRecitationId) return;
    void loadAnnotations(currentRecitationId);
  }, [currentRecitationId, loadAnnotations]);

  // AF-069: her marks go to the recitation «إنهاء وتقييم» will grade: the same
  // rule on the same list.
  useEffect(() => {
    setCurrentRecitation(openRecitationOf(sessionPlansQuery.data ?? [], activeReciterParticipant?.userId)?.id ?? null);
  }, [sessionPlansQuery.data, activeReciterParticipant?.userId]);

  useEffect(() => {
    setAnnotationTarget(null);
  }, [activeReciterParticipant?.userId]);

  const handleLeave = useCallback(() => {
    setLeaveOpen(true);
  }, []);

  const disconnectWebrtc = useCallback(() => {
    void livekit.stopScreenShare();
    void livekit.setMicEnabled(false);
  }, [livekit.setMicEnabled, livekit.stopScreenShare]);

  /** AF-030: leave the room for the join link (it records the move and opens Meet). */
  const goToJoinLink = useCallback(
    (code: string | null | undefined) => {
      leavingRef.current = true;
      disconnectWebrtc();
      sessionState.disconnect();
      const target = code || sessionDetail?.join_code;
      navigate(target ? joinPath(target) : `/sessions/${id}`, { replace: true });
    },
    [disconnectWebrtc, sessionState, navigate, id, sessionDetail?.join_code],
  );

  useEffect(() => {
    if (venueIsMeet || livekit.accessBlock === "venue_is_meet") goToJoinLink(null);
  }, [venueIsMeet, livekit.accessBlock, goToJoinLink]);

  const meetOn = useMeetDeliveryEnabled();
  const canSwitchToMeet =
    isTeacher &&
    meetOn &&
    !!sessionDetail &&
    sessionDetail.delivery_mode !== "in_person" &&
    roomCan(user, "sessions_manage", sessionDetail);

  const confirmLeave = useCallback(() => {
    // AF-069: she has just answered the question; do not ask it again.
    leavingRef.current = true;
    disconnectWebrtc();
    sessionState.disconnect();
    setLeaveOpen(false);
    navigate(`/sessions/${id}`, { replace: true });
  }, [disconnectWebrtc, sessionState, navigate, id]);

  const endSessionMutation = usePatchSessionStatus(
    id ?? "",
    user?.id ?? null,
    leaveEndedSession,
    (message) => setEndError(message),
  );

  const endingSession = endSessionMutation.isPending;

  const confirmEndSession = useCallback(() => {
    if (!id) return;
    setEndError(null);
    endSessionMutation.mutate("completed");
  }, [id, endSessionMutation]);

  /** Current ayah for teacher nav (keyboard N/P); UI strip removed until product decides. */
  const currentAyahForNav = sessionState.state.currentAyah;

  const stepAyah = useCallback(
    (direction: "next" | "prev") => {
      if (!isTeacher || !currentAyahForNav) return;
      const { surah, ayah } = currentAyahForNav;
      const next =
        direction === "next"
          ? getNextAyah(surah, ayah, riwaya)
          : getPrevAyah(surah, ayah, riwaya);
      if (next) {
        broadcastAyahToRoom(next);
        interaction.goToAyah(next.surah, next.ayah);
      }
    },
    [isTeacher, currentAyahForNav, riwaya, broadcastAyahToRoom, interaction.goToAyah],
  );

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
      if (e.key === "Escape") {
        e.preventDefault();
        if (annotationTargetRef.current) {
          setAnnotationTarget(null);
          return;
        }
        if (mobileOverflowOpen) {
          setMobileOverflowOpen(false);
          return;
        }
        setDrawerOpen(false);
        return;
      }
      if (isTeacher) {
        if (e.key === "n" || e.key === "N") {
          e.preventDefault();
          stepAyah("next");
          return;
        }
        if (e.key === "p" || e.key === "P") {
          e.preventDefault();
          stepAyah("prev");
          return;
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [sessionState, isTeacher, stepAyah, mobileOverflowOpen]);

  if (!id) {
    return null;
  }

  // AF-019 phase 5: before the load error, which a refetch of the session
  // (404 now) would otherwise show without saying why.
  if (observeAccess.lost) return <LiveSessionObserveLost />;

  if (ended) return <LiveSessionLoading />;

  if (sessionDetail && inPersonSession) {
    return (
      <LiveSessionInPerson
        sessionId={id}
        placeName={sessionDetail.place_name ?? null}
        title={`${sessionTitle(t, sessionDetail)} · ${sessionDetail.room_name}`}
      />
    );
  }

  if (loading || sessionOver || waitingForTokenGate || waitingForAccessGate) return <LiveSessionLoading />;

  if (isStudentWaitingNotStarted && sessionDetail) {
    return (
      <LiveSessionNotStarted
        sessionId={id}
        scheduledAtLabel={mediumTime(sessionDetail.scheduled_at)}
        ongoingSessionId={ongoingSameRoomSessionId}
      />
    );
  }

  if (accessBlockedMessageKey) {
    return <LiveSessionAccessBlocked messageKey={accessBlockedMessageKey} sessionId={id} />;
  }

  if (loadError || !sessionDetail || !room || !user || !token) {
    return <LiveSessionLoadError message={loadError} onBack={() => navigate(`/sessions/${id}`)} />;
  }

  if (anotherTab) return <LiveSessionAnotherTab />;

  if (authExpired) return <LiveSessionAuthExpired sessionId={id} />;

  const sessionDegraded =
    sessionState.wsStatus === "reconnecting" || livekit.status === "disconnected";

  return (
    <div
      className="relative flex h-[100dvh] max-h-[100dvh] flex-col overflow-hidden bg-[var(--color-bg)]"
      dir={i18n.language?.startsWith("ar") ? "rtl" : "ltr"}
    >
      <LiveSessionToastsAndOverlays
        announce={announce}
        audioPlaybackBlocked={livekit.audioPlaybackBlocked}
        onEnableAudio={() => void livekit.startAudio()}
        browserSupported={browserSupported}
        reconnectedToast={!!reconnectedToast}
        gradeToast={gradeToast}
        onDismissGradeToast={() => setGradeToast(null)}
        screenShareError={isTeacher ? livekit.screenShareError : null}
        onDismissScreenShareError={livekit.clearScreenShareError}
        screenShareInterrupted={isTeacher && livekit.screenShareInterrupted}
        canShareAgain={livekit.canShareScreen && livekit.status === "connected"}
        onShareAgain={() => {
          livekit.clearScreenShareInterrupted();
          void livekit.startScreenShare();
        }}
        onDismissScreenShareInterrupted={livekit.clearScreenShareInterrupted}
        recordingNotice={recordingNotice}
        recordingError={recording.error}
        onDismissRecordingError={recording.clearError}
      />

      {studentPlanNoticeKind ? <StudentPlanPauseSkipNotice kind={studentPlanNoticeKind} /> : null}

      {/* AF-030: the حلقة moved to Google Meet (everyone, the أميرة too). */}
      {movedToMeet ? (
        <VenueChangedNotice onGo={() => goToJoinLink(movedToMeet.code)} notice={movedToMeet.notice ?? null} />
      ) : null}
      {canSwitchToMeet && id ? (
        <SwitchToMeetDialog
          open={switchOpen}
          onOpenChange={setSwitchOpen}
          sessionId={id}
          roomId={sessionDetail.room_id}
          teacherId={sessionDetail.teacher_id}
          onSwitched={(result) => {
            // Stored once, outside the updater (React may run an updater twice).
            const notice = recordVenueSwitch(id, result);
            setMovedToMeet((prev) => afterOwnSwitch(prev, result.join_code, notice));
          }}
        />
      ) : null}

      <main
        className={
          browserSupported
            ? "relative flex min-h-0 w-full flex-1 flex-col overflow-hidden bg-[var(--mushaf-canvas)]"
            : "relative flex min-h-0 w-full flex-1 flex-col overflow-hidden bg-[var(--mushaf-canvas)] py-[max(calc(3rem+4px),env(safe-area-inset-top),env(safe-area-inset-bottom))]"
        }
        aria-label="Mushaf content"
      >
        {room ? (
          <LiveSessionTopBar
            roomId={room.id}
            roomName={room.name}
            roomCode={room.share_token?.slice(0, 9).toUpperCase() ?? null}
            riwaya={room.riwaya}
            halaqahType={room.halaqah_type}
            elapsedLabel={elapsedLabel}
            participantCount={sessionState.state.participants.length}
            wsStatus={sessionState.wsStatus}
            livekitStatus={livekit.status}
            isTeacher={isTeacher}
            onEndSession={() => setEndSessionOpen(true)}
            onSwitchToMeet={canSwitchToMeet ? () => setSwitchOpen(true) : undefined}
            userName={user?.name ?? user?.email ?? null}
          />
        ) : null}

        <RecordingBanner active={livekit.isRecording} />

        {isTeacher && room && mayInvite && classParticipantCount <= 1 ? (
          <AloneTeacherInviteBar onInvite={() => setInviteOpen(true)} />
        ) : null}

        {room ? (
          <InviteStudentsModal open={inviteOpen} room={room} onClose={() => setInviteOpen(false)} />
        ) : null}

        {/* Mode row — content toggle (teacher) + auto-follow. */}
        <div className="hidden items-center justify-center gap-3 bg-[var(--mushaf-canvas)] px-4 pt-3 md:flex">
          {isTeacher && contentSurfaceReady ? (
            <ContentModeToggle mode={contentMode} onChange={handleContentModeChange} />
          ) : null}
          {!isTeacher && contentSurfaceReady && !isBoardMode ? (
            <AutoFollowBadge
              enabled={autoFollow}
              onToggle={handleAutoFollowToggle}
              variant="modePill"
              role="student"
            />
          ) : null}
          {courseMark && contentSurfaceReady ? <LiveCourseSurahMark {...courseMark} variant="pill" /> : null}
        </div>

        <div
          className={cn(
            "grid min-h-0 flex-1",
            "grid-cols-1 grid-rows-[auto_minmax(0,1fr)_auto] gap-0 px-1",
            "md:grid-cols-1 md:grid-rows-[minmax(0,1fr)] md:px-0",
          )}
        >
          <LiveSessionMobileTopBar
            surahLabel={navCornerLabels.surahLabel}
            page={page}
            juzN={navCornerLabels.juzN}
            hizbN={navCornerLabels.hizbN}
            courseMark={courseMark}
            statusSlot={
              <SessionStatusCorner
                wsStatus={sessionState.wsStatus}
                livekitStatus={livekit.status}
                elapsedLabel={elapsedLabel}
                micState={micState}
              />
            }
            onOpenMenu={() => {
              if (!isBoardMode) setNavigatorOpen(true);
            }}
          />

          <div
            className="relative flex min-h-0 min-w-0 flex-col overflow-hidden bg-[var(--mushaf-canvas)] md:px-8 md:pb-[7.5rem] md:pt-4"
            aria-label={t("mushaf.title")}
          >
            <ReconnectingOverlay visible={sessionDegraded} />

            {isTeacher && livekit.isScreenSharing ? (
              <div className="pointer-events-none absolute inset-x-0 top-2 z-[26] flex justify-center px-3">
                <ScreenSharingBanner
                  className="pointer-events-auto w-full max-w-2xl"
                  onChange={() => void livekit.startScreenShare()}
                  onStop={() => void livekit.stopScreenShare()}
                  hasAudio={livekit.screenShareHasAudio}
                  audioEnabled={livekit.screenShareAudioEnabled}
                  onToggleAudio={() =>
                    void livekit.setScreenShareAudioEnabled(!livekit.screenShareAudioEnabled)
                  }
                />
              </div>
            ) : null}

            {!isTeacher && remoteShare.track ? (
              <>
                <ScreenShareStage
                  key={remoteShare.trackSid ?? "screen"}
                  track={remoteShare.track}
                  sharerName={remoteShare.sharerName}
                  hidden={studentView !== "screen"}
                  onShowMushaf={() => setStudentView("content")}
                  hasAudio={livekit.remoteScreenShareHasAudio}
                  audioMuted={livekit.remoteScreenShareAudioMuted}
                  onToggleAudioMuted={() =>
                    livekit.setRemoteScreenShareAudioMuted(!livekit.remoteScreenShareAudioMuted)
                  }
                  className="absolute inset-0 z-[25] md:pb-[5.5rem]"
                />
                {studentView !== "screen" ? (
                  <div className="pointer-events-none absolute inset-x-0 top-2 z-[26] flex justify-center px-3">
                    <button
                      type="button"
                      data-testid="back-to-screen"
                      onClick={() => setStudentView("screen")}
                      className="pointer-events-auto inline-flex min-h-9 items-center gap-2 rounded-full bg-primary px-4 text-sm font-medium text-primary-foreground shadow-md hover:bg-[var(--color-primary-hover)]"
                    >
                      <span className="size-2 rounded-full bg-[var(--color-gold)]" aria-hidden />
                      {t("liveSession.screenShare.backToScreen")}
                    </button>
                  </div>
                ) : null}
              </>
            ) : null}

            {isTeacher &&
            room &&
            mayInvite &&
            classParticipantCount <= 1 &&
            !inviteNudgeDismissed &&
            !liveTourOpen ? (
              <AloneTeacherInviteNudge
                onInvite={() => setInviteOpen(true)}
                onDismiss={() => setInviteNudgeDismissed(true)}
              />
            ) : null}

            <div
              data-tour="tools"
              className="pointer-events-auto absolute top-7 z-20 hidden md:block inset-inline-start-[22px]"
            >
              <SessionToolRail
                className="!static !inset-auto !top-auto"
                activeTool={activeTool}
                onToolChange={handleToolChange}
                canAnnotate={isTeacher}
                annotateDisabled={isBoardMode}
                annotateDisabledTitle={t("liveSession.board.annotateUnavailable")}
                canDraw={isTeacher}
                onUndo={() => sessionState.sendStrokeUndo(strokeSurfacePage)}
                onClearAll={() => setClearStrokesOpen(true)}
              />
            </div>

            <div className="hidden md:block">
              <ReciterChip
                reciterName={
                  activeReciterParticipant?.name ??
                  (teacherReciterPeek?.studentName ?? null)
                }
                currentAyah={sessionState.state.currentAyah}
                isTeacher={isTeacher}
                locale={loc}
                storageKey={`miqraa.reciterChip.${user?.id ?? "anon"}`}
                onGiveTurn={() => setDrawerOpen(true)}
                onEndRecitation={endReciterTurn}
              />
            </div>

            {!contentSurfaceReady ? (
              <div
                className="mx-auto h-full min-h-[min(56vh,560px)] w-full max-w-[min(100%,42rem)] animate-pulse rounded-lg bg-[var(--mushaf-page-paper)] shadow-[0_1px_3px_rgba(0,0,0,0.06),0_8px_24px_rgba(0,0,0,0.05)]"
                aria-hidden
              />
            ) : (
              <div data-tour="mushaf" className="h-full min-h-0">
                {isBoardMode ? (
                  <SessionBoardSurface
                    riwaya={riwaya}
                    className="h-full min-h-0"
                    overlay={whiteboardOverlay}
                  />
                ) : (
                  <MushafReader
                    page={page}
                    onPageChange={isTeacher ? goPage : autoFollow ? noopPage : goPage}
                    riwaya={riwaya}
                    canChangePage={mushafNavigate}
                    hideNavigation
                    omitMenuStrip
                    fitStage
                    className="h-full min-h-0"
                    pageOverlay={whiteboardOverlay}
                  >
                    <div className="flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
                      <MushafCanvas
                        page={page}
                        riwaya={riwaya}
                        highlightRange={studentAudioHighlight ?? interaction.highlightRange}
                        activeWord={interaction.activeWord}
                        onWordClick={isTeacher ? handleLiveWordClick : handleStudentWordClick}
                        onWordMouseEnter={!isTeacher ? handleStudentWordEnter : undefined}
                        onWordMouseLeave={!isTeacher ? handleStudentWordLeave : undefined}
                        onAyahMarkerMouseEnter={!isTeacher ? handleStudentAyahMarkerEnter : undefined}
                        onAyahMarkerMouseLeave={!isTeacher ? handleStudentAyahMarkerLeave : undefined}
                        // Do not pass onAyahClick: QCF fires it together with onWordClick, and
                        // handleWordClick already calls handleAyahClick → would double-send current-ayah.
                        getWordAnnotationClass={getWordAnnotationClass}
                      />
                    </div>
                  </MushafReader>
                )}
              </div>
            )}

            {/* Mobile: keep compact peek until mobile chrome redesign.
                AF-069: low enough to leave the first line of a page free. */}
            {isTeacher && teacherReciterPeek ? (
              <div className="pointer-events-auto absolute start-2 top-1 z-10 max-w-[min(20rem,calc(100%-1rem))] md:hidden">
                <TeacherActiveReciterPeek
                  peek={teacherReciterPeek}
                  locale={loc}
                  drawerOpen={drawerOpen}
                  onOpenDrawer={() => setDrawerOpen(true)}
                  onEndRecitation={endReciterTurn}
                />
              </div>
            ) : null}

            <LiveSessionDesktopActionBar
              data-tour="dock"
              canPublishAudio={canPublishAudio}
              livekitConnected={livekit.status === "connected"}
              isMicEnabled={livekit.isMicEnabled}
              micError={livekit.micError}
              page={page}
              totalPages={totalPages}
              canNavigate={mushafNavigate}
              riwaya={riwaya}
              showPager={!isBoardMode}
              isTeacher={isTeacher}
              handRaised={sessionState.raisedHands.includes(user?.id ?? "")}
              onToggleHand={
                !canRaiseHand
                  ? undefined
                  : () => {
                      if (sessionState.raisedHands.includes(user?.id ?? "")) {
                        sessionState.lowerHand();
                      } else {
                        sessionState.raiseHand();
                      }
                    }
              }
              raisedHandCount={sessionState.raisedHands.length}
              onPageChange={goPage}
              onToggleMic={handleToggleMic}
              onOpenParticipants={() => setDrawerOpen(true)}
              onOpenNavigator={() => setNavigatorOpen(true)}
              onLeave={handleLeave}
              canShareScreen={livekit.canShareScreen}
              isScreenSharing={livekit.isScreenSharing}
              onToggleScreenShare={handleToggleScreenShare}
              canRecord={recording.canRecord}
              isRecording={recording.isRecording}
              recordBusy={recording.busy}
              recordElapsedLabel={recording.elapsedLabel}
              onToggleRecord={handleToggleRecord}
            />
          </div>

          <LiveSessionMobileBottomBar
            data-tour="dock"
            isTeacher={isTeacher}
            isActiveReciter={isActiveReciter}
            canPublishAudio={canPublishAudio}
            livekitConnected={livekit.status === "connected"}
            livekitStatus={livekit.status}
            isMicEnabled={livekit.isMicEnabled}
            micError={livekit.micError}
            annotationMode={annotationMode}
            handRaised={sessionState.raisedHands.includes(user?.id ?? "")}
            onToggleHand={
              !canRaiseHand
                ? undefined
                : () => {
                    if (sessionState.raisedHands.includes(user?.id ?? "")) {
                      sessionState.lowerHand();
                    } else {
                      sessionState.raiseHand();
                    }
                  }
            }
            raisedHandCount={sessionState.raisedHands.length}
            onToggleMic={handleToggleMic}
            onToggleAnnotation={isTeacher ? handleToggleAnnotation : undefined}
            onOpenParticipants={() => setDrawerOpen(true)}
            onOpenMore={() => setMobileOverflowOpen(true)}
            onLeave={handleLeave}
            onEndSession={() => setEndSessionOpen(true)}
          />
        </div>
      </main>

      <MushafNavigatorSheet
        open={navigatorOpen}
        onOpenChange={setNavigatorOpen}
        riwaya={riwaya}
        page={page}
        totalPages={totalPages}
        canNavigate={mushafNavigate}
        onNavigateToPage={goPage}
        courseSurah={courseSurah}
        side={navigatorSide}
      />

      <LiveSessionOverflowSheet
        open={mobileOverflowOpen}
        onOpenChange={setMobileOverflowOpen}
        connectionStatus={sessionState.wsStatus}
        participantCount={sessionState.state.participants.length}
        elapsedLabel={elapsedLabel}
        isTeacher={isTeacher}
        autoFollow={autoFollow}
        onAutoFollowToggle={handleAutoFollowToggle}
        recordingAvailable={recordingAvailable}
        onSwitchToMeet={
          canSwitchToMeet
            ? () => {
                setMobileOverflowOpen(false);
                setSwitchOpen(true);
              }
            : undefined
        }
        recordControl={
          recording.canRecord
            ? {
                isRecording: recording.isRecording,
                busy: recording.busy || livekit.status !== "connected",
                elapsedLabel: recording.elapsedLabel,
                onToggle: handleToggleRecord,
              }
            : null
        }
      />

      <ParticipantDrawer
        open={drawerOpen}
        onClose={() => setDrawerOpen(false)}
        participants={sessionState.state.participants}
        teacherId={sessionDetail.teacher_id}
        myUserId={user?.id}
        isTeacher={sessionState.isTeacher}
        raisedHands={sessionState.raisedHands}
        activeReciterId={sessionState.state.activeReciterId}
        onGiveTurn={(studentId) => {
          sessionState.setReciter(studentId);
        }}
        offlineStudents={offlineSessionStudents}
        sessionId={id}
        plans={sessionPlans}
        onPlansChange={(next) => {
          patchSessionRecitations(() => next);
        }}
        onStartPlan={planOps.start}
        onPausePlan={planOps.pause}
        onSkipPlan={planOps.skip}
        onReopenPlan={planOps.reopen}
        onAdHocStart={(studentId) => setAdHocStudentId(studentId)}
        onEndGradeForPlan={(planId) => {
          if (!sessionPlans.some((p) => p.id === planId)) return;
          openGradeForPlan(planId);
        }}
        onEndGradeForReciter={endReciterTurn}
        onPlanTransitionError={(msg) => setAnnounce(msg)}
      />

      {sessionState.isTeacher && id && sessionDetail?.room_id && room ? (
        <AdHocStartModal
          open={adHocStudentId != null}
          onClose={() => setAdHocStudentId(null)}
          studentId={adHocStudentId}
          sessionId={id}
          roomId={sessionDetail.room_id}
          riwaya={room.riwaya}
          courseSurah={courseSurah}
          studentMemory={studentMemoryQuery.data}
          onSuccess={(rec) => {
            patchSessionRecitations((prev = []) => {
              if (prev.some((p) => p.id === rec.id)) {
                return prev.map((p) => (p.id === rec.id ? rec : p));
              }
              return [rec, ...prev];
            });
            recitationFetchEpochRef.current++;
          }}
          onErrorMessage={(msg) => setAnnounce(msg)}
        />
      ) : null}

      {sessionState.isTeacher &&
      id &&
      sessionDetail &&
      showResumeCard &&
      activeStudentMemory ? (
        <div
          className={cn(
            "pointer-events-none fixed inset-x-0 z-40 flex justify-center px-3",
            planEndGradeDialogOpen ? "bottom-[22rem] md:bottom-[24rem]" : "bottom-[5.5rem] md:bottom-[6.5rem]",
          )}
          aria-live="polite"
        >
          <div className="pointer-events-auto w-full max-w-[460px] animate-in fade-in slide-in-from-bottom-2 duration-200">
            <StudentResumeCard
              memory={activeStudentMemory}
              locale={loc}
              onDismiss={() => setResumeDismissedStudentId(activeStudentMemory.student_id)}
            />
          </div>
        </div>
      ) : null}

      {sessionState.isTeacher &&
      id &&
      sessionDetail &&
      planEndGradeDialogOpen &&
      (planEndGradePlan || gradeReciter) &&
      planEndGradeParticipant ? (
        <div
          className="pointer-events-none fixed inset-x-0 bottom-[5.5rem] z-40 flex justify-center px-3 md:bottom-[6.5rem]"
          aria-live="polite"
        >
          <div className="pointer-events-auto w-full max-w-[460px] animate-in fade-in slide-in-from-bottom-3 duration-300">
            <GradingPanel
              key={`plan-end-grade-${gradeReciter?.userId ?? planEndGradePlan?.id}`}
              variant="dock"
              openAnnotationsCount={
                planEndGradePlan && planEndGradePlan.id === currentRecitationId
                  ? recitationAnnotations.filter((a) => a.status === "open").length
                  : 0
              }
              onDismiss={closeGrade}
              sessionId={id}
              roomId={sessionDetail.room_id}
              activeReciter={planEndGradeParticipant}
              currentAyah={planEndGradePlan ? { surah: planEndGradePlan.surah, ayah: planEndGradePlan.ayah_start } : null}
              highlightRange={
                planEndGradePlan
                  ? {
                      surah: planEndGradePlan.surah,
                      ayahStart: planEndGradePlan.ayah_start,
                      ayahEnd: planEndGradePlan.ayah_end,
                    }
                  : gradeRange
              }
              riwaya={riwaya}
              locale={loc}
              courseSurah={courseSurah}
              gradingMode={planEndGradePlan ? "completePlan" : "create"}
              planToComplete={planEndGradePlan}
              onPlanCompleted={(rec) => {
                patchSessionRecitations((prev = []) => prev.map((p) => (p.id === rec.id ? rec : p)));
                closeGrade();
                recitationFetchEpochRef.current++;
              }}
              onRecitationCreated={(rec) => {
                if (sessionPlansQuery.data) setPlanEndGradePlanId(rec.id);
              }}
              onGradeSubmitted={(studentId, grade, notes) => {
                sessionState.sendGradeNotification(studentId, grade, notes);
              }}
            />
          </div>
        </div>
      ) : null}

      <LiveSessionConfirmModals
        leaveOpen={leaveOpen}
        onLeaveCancel={() => setLeaveOpen(false)}
        onLeaveConfirm={confirmLeave}
        endSessionOpen={endSessionOpen}
        endError={endError}
        endingSession={endingSession}
        onEndSessionCancel={() => setEndSessionOpen(false)}
        onEndSessionConfirm={() => void confirmEndSession()}
        clearStrokesOpen={clearStrokesOpen}
        onClearStrokesCancel={() => setClearStrokesOpen(false)}
        onClearStrokesConfirm={() => {
          setClearStrokesOpen(false);
          sessionState.sendStrokesClear(strokeSurfacePage);
        }}
        navBlockOpen={blocker.state === "blocked"}
        onNavStay={() => blocker.reset?.()}
        onNavLeave={() => {
          disconnectWebrtc();
          sessionState.disconnect();
          blocker.proceed?.();
        }}
        micPermissionOpen={micPermissionOpen}
        onMicPermissionDismiss={handleMicPermissionDismiss}
        onMicPermissionRetry={handleMicPermissionRetry}
        recordStartOpen={recordConfirmOpen}
        onRecordStartCancel={() => setRecordConfirmOpen(false)}
        onRecordStartConfirm={() => {
          setRecordConfirmOpen(false);
          startRecording();
        }}
      />

      {isTeacher ? (
        <AnnotationToolbar
          key={
            annotationTarget
              ? `${annotationTarget.surah}-${annotationTarget.ayah}-${annotationTarget.wordIndex}`
              : "none"
          }
          target={annotationTarget}
          onMarkError={handleMarkAnnotationError}
          onRepeat={handleAnnotationRepeat}
          onComment={handleAnnotationComment}
          onGood={handleAnnotationGood}
          onClose={closeAnnotationToolbar}
        />
      ) : null}

      {!isTeacher ? (
        <StudentAnnotationPopover
          key={
            studentPopover?.rect && (studentPopover.annotations?.length ?? 0) > 0
              ? `${[...(studentPopover.annotations ?? [])]
                  .map((a) => a.id)
                  .sort()
                  .join("-")}-${Math.round(studentPopover.rect.top)}-${Math.round(studentPopover.rect.left)}`
              : "closed"
          }
          annotations={studentPopover?.annotations ?? []}
          rect={studentPopover?.rect ?? null}
          onClose={closeStudentPopover}
          onPopoverCardEnter={cancelHoverCloseTimer}
          onPopoverCardLeave={() => {
            if (studentPopoverPinnedRef.current) return;
            scheduleHoverClose();
          }}
        />
      ) : null}
      {!isTeacher && studentAudioHover ? (
        <div
          className="pointer-events-auto fixed z-[319]"
          style={{
            top: Math.max(
              8,
              Math.min(window.innerHeight - 40, studentAudioHover.rect.top + studentAudioHover.rect.height / 2 - 16),
            ),
            left: Math.max(
              8,
              Math.min(window.innerWidth - 40, studentAudioHover.rect.left + studentAudioHover.rect.width / 2 - 16),
            ),
          }}
          onMouseEnter={() => cancelStudentAudioHideTimer()}
          onMouseLeave={() => scheduleStudentAudioHide(1800)}
        >
          <AyahRangeAudioButton
            surah={studentAudioHover.surah}
            ayahStart={studentAudioHover.ayah}
            ayahEnd={studentAudioHover.ayah}
            variant="icon"
            onPlaybackStateChange={({ playing, surah, currentAyah }) => {
              if (playing && currentAyah != null) {
                setStudentAudioHighlight({ surah, ayahStart: currentAyah, ayahEnd: currentAyah });
              } else {
                setStudentAudioHighlight(null);
              }
            }}
          />
        </div>
      ) : null}

      {isTeacher ? (
        <SessionGuidedTour
          open={liveTourOpen}
          i18nPrefix="liveSession.tour"
          onComplete={finishLiveTour}
          onSkip={finishLiveTour}
        />
      ) : null}
    </div>
  );
}
