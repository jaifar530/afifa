// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 3.3, contract 2.1): the series join link `/j/<code>`. Outside the
// app layout, behind sign-in and the profile guards. Opening the page is one
// logged call (`POST /api/join/{code}`); the waiting screens then ask the
// read-only status every 15 seconds and make ONE more call when the حلقة opens.
// Afifa room → the live page. Google Meet → «تم تسجيل دخولكِ» and a large real
// link (a computer also moves on by itself after a moment; a phone never does,
// because app links need a tap).

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { Link, useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import axios from "axios";
import { AlertTriangle, CalendarClock, CheckCircle2, Clock, Hourglass, MapPin, Video } from "lucide-react";
import { cn } from "@/lib/utils";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { Button } from "../../components/ui/Button";
import { apiErrorCode, fetchJoinStatus, openJoinLink } from "../../data/join";
import { chooseSeriesHref, severalOpen, useOpenCourses } from "../../data/courses";
import { StartNotices } from "../../components/session/StartNotices";
import { saveStartNotice, startNoticeFrom, type StartNotice } from "../../lib/startNotices";
import { useNowTick } from "../../data/google";
import { isDesktopPointer } from "../../lib/joinLink";
import { isMeetUrl } from "../../lib/meetUrl";
import { can } from "../../lib/permissions";
import { sessionKeys } from "../../lib/queryKeys";
import { useAuthStore } from "../../stores/authStore";
import type { JoinAnswer, JoinMode } from "../../types";
import { formatJoinWhen, formatRemaining } from "./joinFormat";
import { VideoGuideButton } from "../../components/help/VideoGuideButton";

/** Status checks while waiting (plan 6.1). */
export const JOIN_POLL_MS = 15_000;
/** Status checks while the window is still far away. */
export const JOIN_POLL_FAR_MS = 60_000;
/** A computer moves on to Meet after this pause. */
export const MEET_AUTO_MOVE_MS = 2_000;
/** «not open» checks often from this long before the window opens. */
const NEAR_OPEN_MS = 30 * 60_000;

type Refusal = "not_enrolled" | "unknown" | "rate_limited" | "error";

type View = { kind: "loading" } | { kind: "answer"; answer: JoinAnswer } | { kind: "refused"; reason: Refusal };

function refusalOf(err: unknown): Refusal {
  const status = axios.isAxiosError(err) ? err.response?.status : undefined;
  const code = apiErrorCode(err);
  if (status === 403 || code === "not_enrolled") return "not_enrolled";
  if (status === 404 || code === "unknown_link") return "unknown";
  if (status === 429 || code === "rate_limited") return "rate_limited";
  return "error";
}

/** Moves the tab to Meet (replaceable in tests). The automatic move
 * replaces `/j/` in the tab's history, so Back does not open the link again
 * (review L7); the tapped button is an ordinary link. */
export const meetNavigation = {
  go(url: string): void {
    window.location.replace(url);
  },
};

/** AF-035 (5.8 point 6): the account line, for a student on a Google Meet answer only. */
function sameAccountFor(answer: JoinAnswer, kept: string | null): string | null {
  if (answer.relation !== "student" || answer.mode !== "google_meet") return null;
  return answer.same_account_email || kept;
}

function modeLabelKey(mode: JoinMode | null): string {
  if (mode === "google_meet") return "delivery.meet";
  if (mode === "in_person") return "delivery.inPerson";
  return "delivery.afifa";
}

export function JoinLinkPage() {
  const { code = "" } = useParams<{ code: string }>();
  const [searchParams] = useSearchParams();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const { t, i18n } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const [view, setView] = useState<View>({ kind: "loading" });
  const [busy, setBusy] = useState(false);
  /** AF-039 / AF-035: what her start answered (an earlier حلقة ended, the room not opened). */
  const [startNotice, setStartNotice] = useState<StartNotice | null>(null);
  /** AF-035: the e-mail of `join.sameAccount`. Only the logged POST carries it, so
   * the read-only status checks while she waits do not make the line vanish. */
  const [sameAccountEmail, setSameAccountEmail] = useState<string | null>(null);

  /** The code whose first opening went out (StrictMode runs effects twice). */
  const openedFor = useRef<string | null>(null);
  /** One POST per opening of the window (plan 6.1). */
  const enterPosted = useRef(false);
  /** One logged call when a «not open» screen turns into «waiting» (review L6). */
  const waitPosted = useRef(false);
  /** `?start=1` from the حلقة page: start once, only for the حلقة she pressed on. */
  const autoStartDone = useRef(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const show = useCallback(
    (answer: JoinAnswer) => {
      if (!mounted.current) return;
      if (answer.same_account_email) setSameAccountEmail(answer.same_account_email);
      const session = answer.session;
      if (answer.state === "enter" && answer.mode === "livekit" && session) {
        // The live page reads the حلقة again (its mode may just have changed).
        void queryClient.invalidateQueries({ queryKey: sessionKeys.detail(session.id) });
        navigate(`/sessions/${session.id}/live`, { replace: true, state: { fromJoinLink: true } });
        return;
      }
      if (answer.state === "wait_start" && answer.relation === "teacher" && session) {
        // Starting stays a deliberate press on the حلقة's page (plan 3.3).
        navigate(`/sessions/${session.id}`, { replace: true });
        return;
      }
      setView({ kind: "answer", answer });
    },
    [navigate, queryClient],
  );

  const post = useCallback(
    async (start = false) => {
      setBusy(true);
      try {
        const answer = await openJoinLink(code, { start });
        if (start && mounted.current) {
          const notice = startNoticeFrom(answer);
          if (notice && answer.session) saveStartNotice(answer.session.id, notice);
          setStartNotice(notice);
        }
        show(answer);
        return answer;
      } catch (err) {
        if (mounted.current) setView({ kind: "refused", reason: refusalOf(err) });
        return null;
      } finally {
        if (mounted.current) setBusy(false);
      }
    },
    [code, show],
  );

  // The opening itself: one logged call.
  useEffect(() => {
    if (!code || openedFor.current === code) return;
    openedFor.current = code;
    enterPosted.current = false;
    void post(false);
  }, [code, post]);

  const answer = view.kind === "answer" ? view.answer : null;
  const waiting = answer?.state === "wait_start" || answer?.state === "not_open";

  // Waiting screens: read-only checks; ONE real call when the حلقة opens.
  useEffect(() => {
    if (!answer || !waiting) return;
    const opensAt = answer.opens_at ? Date.parse(answer.opens_at) : NaN;
    const far = answer.state === "not_open" && Number.isFinite(opensAt) && opensAt - Date.now() > NEAR_OPEN_MS;
    const controller = new AbortController();
    const id = window.setInterval(
      () => {
        void fetchJoinStatus(code, controller.signal)
          .then((status) => {
            if (!mounted.current || controller.signal.aborted) return;
            if (status.state === "enter") {
              if (enterPosted.current) return;
              enterPosted.current = true;
              void post(false).then((opened) => {
                // A race (it closed again): the next check may try once more.
                if (opened?.state !== "enter") enterPosted.current = false;
              });
              return;
            }
            // The window has just opened on an Afifa-room حلقة not started
            // yet: that is an opening (plan 6.1), logged once.
            if (status.state === "wait_start" && answer.state === "not_open" && !waitPosted.current) {
              waitPosted.current = true;
              void post(false);
              return;
            }
            // Anything else (still waiting, ended, cancelled ...) is shown as
            // it is, without a logged call.
            show(status);
          })
          .catch((err) => {
            if (!mounted.current || controller.signal.aborted) return;
            const reason = refusalOf(err);
            if (reason === "not_enrolled" || reason === "unknown") setView({ kind: "refused", reason });
          });
      },
      far ? JOIN_POLL_FAR_MS : JOIN_POLL_MS,
    );
    return () => {
      controller.abort();
      window.clearInterval(id);
    };
  }, [answer, waiting, code, post, show]);

  const meetUrl = answer?.state === "enter" && answer.mode === "google_meet" && isMeetUrl(answer.url) ? answer.url : null;

  // A computer moves on to Meet by itself after a moment; a phone never does.
  // Not when her start was refused: she reads why first (review L3).
  const startRefused = answer?.start_refused ?? null;
  // AF-039 / AF-035: nor when her start brought a notice to read first.
  const holdMove = !!startRefused || !!startNotice;
  useEffect(() => {
    if (!meetUrl || holdMove || !isDesktopPointer()) return;
    const id = window.setTimeout(() => meetNavigation.go(meetUrl), MEET_AUTO_MOVE_MS);
    return () => window.clearTimeout(id);
  }, [meetUrl, holdMove]);

  // `?start=1&s=<id>` from the حلقة page: she already pressed «ابدئي الحلقة».
  useEffect(() => {
    if (!answer || autoStartDone.current) return;
    if (searchParams.get("start") !== "1" || !answer.needs_start) return;
    const wanted = searchParams.get("s");
    if (wanted && answer.session?.id !== wanted) return;
    autoStartDone.current = true;
    void post(true);
  }, [answer, searchParams, post]);

  const lang = i18n.language || "ar";

  return (
    <JoinShell>
      {view.kind === "loading" ? (
        <div className="flex flex-col items-center gap-3 py-6" role="status" data-testid="join-loading">
          <span className="size-10 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" aria-hidden />
          <p className="text-sm text-[var(--color-text-muted)]">{t("join.loading")}</p>
        </div>
      ) : view.kind === "refused" ? (
        <RefusalView reason={view.reason} busy={busy} onRetry={() => void post(false)} studentHome={can(user, "room_join")} />
      ) : (
        <AnswerView
          answer={view.answer}
          lang={lang}
          busy={busy}
          meetUrl={meetUrl}
          startNotice={startNotice}
          sameAccountEmail={sameAccountFor(view.answer, sameAccountEmail)}
          onStart={() => void post(true)}
          onRetry={() => void post(false)}
        />
      )}
    </JoinShell>
  );
}

function JoinShell({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-[100dvh] w-full flex-col items-center bg-[var(--color-bg)] px-4 py-6 sm:py-10" data-testid="join-page">
      <div className="w-full max-w-md min-w-0">
        <header className="mb-5 flex items-center justify-between gap-3">
          <Link
            to="/"
            className="text-2xl font-bold leading-none text-[var(--color-primary)]"
            style={{ fontFamily: "var(--font-quran)" }}
          >
            {t("common.appName")}
          </Link>
          <div className="flex items-center gap-2">
            {/* AF-042 */}
            <VideoGuideButton screen="join" />
            <LanguageSwitcher compact />
          </div>
        </header>
        <main className="min-w-0 space-y-4 rounded-2xl bg-[var(--color-surface)] p-5 text-center shadow-md sm:p-6">
          <h1 className="sr-only">{t("join.pageTitle")}</h1>
          {children}
        </main>
      </div>
    </div>
  );
}

function RefusalView({
  reason,
  busy,
  onRetry,
  studentHome,
}: {
  reason: Refusal;
  busy: boolean;
  onRetry: () => void;
  studentHome: boolean;
}) {
  const { t } = useTranslation();
  const text =
    reason === "not_enrolled"
      ? t("join.notEnrolled")
      : reason === "unknown"
        ? t("join.unknown")
        : reason === "rate_limited"
          ? t("join.rateLimited")
          : t("join.error");
  return (
    <div className="flex flex-col items-center gap-4 py-2" data-testid={`join-refused-${reason}`}>
      <AlertTriangle className="size-10 text-[var(--color-gold-text)]" aria-hidden />
      <p className="text-base font-semibold text-[var(--color-text)]" role="alert">
        {text}
      </p>
      {reason === "rate_limited" || reason === "error" ? (
        <Button type="button" variant="primary" size="lg" loading={busy} onClick={onRetry}>
          {t("join.retry")}
        </Button>
      ) : reason === "not_enrolled" && studentHome ? (
        // D6: her own series is on «اختاري حلقتك».
        <MySeriesLink />
      ) : (
        <Link to="/" className="font-semibold text-[var(--color-primary)] hover:underline">
          {t("join.home")}
        </Link>
      )}
    </div>
  );
}

/** D6 / AF-046 (build notes 1.8): «اختاري حلقتك», at the مقرر of her seat when
 * more than one مقرر is open (the refusal itself names nothing, by design);
 * with one مقرر, or no seat, the plain page as before. */
function MySeriesLink() {
  const { t } = useTranslation();
  const open = useOpenCourses();
  const several = severalOpen(open);
  const mine = several?.find((c) => c.my_seat) ?? null;
  return (
    <Link
      to={chooseSeriesHref(mine?.id, Boolean(several))}
      className="font-semibold text-[var(--color-primary)] hover:underline"
    >
      {t("join.mySeries")}
    </Link>
  );
}

function SeriesHeading({ answer }: { answer: JoinAnswer }) {
  const title = answer.session?.title?.trim();
  return (
    <div className="min-w-0">
      <p className="break-words text-lg font-semibold text-[var(--color-text)]">
        <bdi>{answer.series_title}</bdi>
      </p>
      {title ? (
        <p className="break-words text-sm text-[var(--color-text-muted)]">
          <bdi>{title}</bdi>
        </p>
      ) : null}
    </div>
  );
}

function ModeLine({ answer }: { answer: JoinAnswer }) {
  const { t } = useTranslation();
  if (answer.relation !== "teacher" && !answer.can_manage) return null;
  if (!answer.mode && !answer.room_id) return null;
  const changeTo = answer.session ? `/sessions/${answer.session.id}` : answer.room_id ? `/rooms/${answer.room_id}` : null;
  return (
    <p className="flex flex-wrap items-center justify-center gap-x-2 gap-y-1 text-sm text-[var(--color-text-muted)]" data-testid="join-mode-line">
      {answer.mode ? <span>{t("join.modeNow", { mode: t(modeLabelKey(answer.mode)) })}</span> : null}
      {answer.can_manage && changeTo ? (
        <Link to={changeTo} className="font-semibold text-[var(--color-primary)] hover:underline">
          {t("join.change")}
        </Link>
      ) : null}
    </p>
  );
}

function AnswerView({
  answer,
  lang,
  busy,
  meetUrl,
  startNotice,
  sameAccountEmail,
  onStart,
  onRetry,
}: {
  answer: JoinAnswer;
  lang: string;
  busy: boolean;
  meetUrl: string | null;
  startNotice: StartNotice | null;
  sameAccountEmail: string | null;
  onStart: () => void;
  onRetry: () => void;
}) {
  const { t } = useTranslation();
  const session = answer.session;
  const when = session ? formatJoinWhen(session.scheduled_at, session.timezone, lang) : "";
  const nextLine = answer.next
    ? t("join.next", { when: formatJoinWhen(answer.next.scheduled_at, answer.next.timezone, lang) })
    : null;

  let body: ReactNode;
  switch (answer.state) {
    case "enter":
      if (answer.mode === "google_meet") {
        body = meetUrl ? (
          <>
            {answer.start_refused ? (
              <p className="text-sm text-[var(--color-gold-text)]" role="alert" data-testid="join-start-refused">
                {t(`join.startRefused.${answer.start_refused}`)}
              </p>
            ) : null}
            {answer.relation === "teacher" ? <StartNotices notice={startNotice} reconnectInNewTab /> : null}
            <MeetEnter
              url={meetUrl}
              recorded={answer.relation === "student"}
              noAutoMove={!!answer.start_refused || !!startNotice}
            />
            <SameAccountLine email={sameAccountEmail} />
          </>
        ) : answer.needs_start ? (
          <div className="flex flex-col items-center gap-3" data-testid="join-needs-start">
            <Video className="size-10 text-[var(--color-primary)]" aria-hidden />
            {answer.start_refused ? (
              <p className="text-sm text-[var(--color-gold-text)]" role="alert" data-testid="join-start-refused">
                {t(`join.startRefused.${answer.start_refused}`)}
              </p>
            ) : null}
            <Button type="button" variant="primary" size="xl" fullWidth loading={busy} onClick={onStart} data-testid="join-start-meet">
              {t("join.teacherStartMeet")}
            </Button>
            <p className="text-xs text-[var(--color-text-muted)]">{t("join.teacherStartHint")}</p>
          </div>
        ) : (
          <div className="flex flex-col items-center gap-3" data-testid="join-meet-missing">
            <p className="text-sm text-[var(--color-text)]" role="alert">
              {t("join.noMeetLink")}
            </p>
            <Button type="button" variant="primary" size="lg" loading={busy} onClick={onRetry}>
              {t("join.retry")}
            </Button>
          </div>
        );
      } else {
        // Afifa room: the page has already moved on (or will on the next answer).
        body = (
          <p className="text-sm text-[var(--color-text-muted)]" role="status">
            {t("join.loading")}
          </p>
        );
      }
      break;
    case "wait_start":
      body = (
        <div className="flex flex-col items-center gap-3" data-testid="join-wait-start">
          <Hourglass className="size-10 animate-pulse text-[var(--color-primary)]" aria-hidden />
          <p className="text-base font-semibold text-[var(--color-text)]">{t("join.waitingTitle")}</p>
          <p className="text-sm text-[var(--color-text-muted)]" role="status">
            {/* AF-035: a phone never moves on by itself (app links need a tap), so it says where the button will be. */}
            {answer.mode === "google_meet" && !isDesktopPointer() ? t("join.waitingTeacherPhone") : t("join.waitingTeacher")}
          </p>
          {when ? <p className="text-sm text-[var(--color-text)]">{when}</p> : null}
          <SameAccountLine email={sameAccountEmail} />
        </div>
      );
      break;
    case "not_open":
      body = <NotOpen answer={answer} when={when} lang={lang} />;
      break;
    case "ended":
    case "cancelled":
    case "none":
      body = (
        <div className="flex flex-col items-center gap-3" data-testid={`join-${answer.state}`}>
          <CalendarClock className="size-10 text-[var(--color-text-muted)]" aria-hidden />
          <p className="text-base font-semibold text-[var(--color-text)]">{t(`join.${answer.state}`)}</p>
          {nextLine ? <p className="text-sm text-[var(--color-text)]">{nextLine}</p> : null}
        </div>
      );
      break;
    case "in_person":
      body = (
        <div className="flex flex-col items-center gap-3" data-testid="join-in-person">
          <MapPin className="size-10 text-[var(--color-primary)]" aria-hidden />
          <p className="text-base font-semibold text-[var(--color-text)]">
            {answer.place_name ? t("join.inPerson", { place: answer.place_name }) : t("join.inPersonNoPlace")}
          </p>
          {when ? <p className="text-sm text-[var(--color-text)]">{when}</p> : null}
        </div>
      );
      break;
    default:
      body = null;
  }

  return (
    <div className="flex flex-col items-center gap-4">
      <SeriesHeading answer={answer} />
      {body}
      <ModeLine answer={answer} />
      {answer.relation !== "student" && session && answer.state !== "enter" ? (
        <Link to={`/sessions/${session.id}`} className="text-sm font-medium text-[var(--color-primary)] hover:underline">
          {t("join.toSession")}
        </Link>
      ) : null}
    </div>
  );
}

/** «ادخلي Google Meet بحساب Google نفسه …» with her Afifa e-mail (never the Meet address). */
function SameAccountLine({ email }: { email: string | null }) {
  const { t } = useTranslation();
  if (!email) return null;
  return (
    <p
      className="w-full min-w-0 break-words rounded-xl bg-[var(--color-primary)]/5 px-3 py-2 text-sm text-[var(--color-text)]"
      data-testid="join-same-account"
    >
      {t("join.sameAccount", { email: `⁨${email}⁩` })}
    </p>
  );
}

function MeetEnter({ url, recorded, noAutoMove = false }: { url: string; recorded: boolean; noAutoMove?: boolean }) {
  const { t } = useTranslation();
  const auto = isDesktopPointer() && !noAutoMove;
  return (
    <div className="flex w-full flex-col items-center gap-3" data-testid="join-meet">
      {recorded ? (
        <p className="flex items-center gap-2 text-base font-semibold text-[var(--color-primary)]" role="status">
          <CheckCircle2 className="size-6 shrink-0" aria-hidden />
          {t("join.recorded")}
        </p>
      ) : null}
      {/* A real link: a phone opens the Meet app only from a tap. */}
      <a
        href={url}
        rel="noopener noreferrer"
        data-testid="join-meet-link"
        className={cn(
          "inline-flex min-h-14 w-full items-center justify-center gap-2 rounded-2xl bg-[var(--color-primary)] px-5 py-4 text-lg font-semibold text-white shadow-sm",
          "hover:opacity-95 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--color-primary)]",
        )}
      >
        <Video className="size-6 shrink-0" aria-hidden />
        {t("join.goMeet")}
      </a>
      <p className="text-xs text-[var(--color-text-muted)]">{auto ? t("join.autoMove") : t("join.tapHint")}</p>
    </div>
  );
}

function NotOpen({ answer, when, lang }: { answer: JoinAnswer; when: string; lang: string }) {
  const { t } = useTranslation();
  const opensAt = answer.opens_at ? Date.parse(answer.opens_at) : NaN;
  const near = Number.isFinite(opensAt) && opensAt - Date.now() < 60 * 60_000;
  const now = useNowTick(near ? 1_000 : 30_000);
  const remaining = Number.isFinite(opensAt) ? formatRemaining(opensAt, now, lang) : null;
  return (
    <div className="flex flex-col items-center gap-3" data-testid="join-not-open">
      <Clock className="size-10 text-[var(--color-primary)]" aria-hidden />
      <p className="text-base font-semibold text-[var(--color-text)]">{t("join.notOpenTitle")}</p>
      {when ? <p className="text-sm text-[var(--color-text)]">{when}</p> : null}
      {remaining ? (
        <p className="text-2xl font-bold tabular-nums text-[var(--color-primary)]" data-testid="join-countdown">
          {t("join.opensIn", { time: remaining })}
        </p>
      ) : null}
      <p className="text-sm text-[var(--color-text-muted)]">{t("join.notOpen")}</p>
    </div>
  );
}
