// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 4.2, 4.3): «طريقة هذه الحلقة» on the حلقة's page, for whoever
// manages its sessions. Before the start: follow the series / غرفة عفيفة /
// Google Meet (with its own optional link). While it runs: the switch, and
// «العودة إلى غرفة عفيفة» when it is on Meet.
// AF-035 (plan 5.5, 5.8): the two sources of the link for this حلقة
// (`MeetLinkPicker`, with «رابط السلسلة»), and while a Google-made room is in
// effect: «رابط جديد الآن» and the 60-minute guidance.
// W4: a switch of the running حلقة onto a Google-made room opens it; its
// `meet_open` shows the start's lines here (`failed`, `unmanaged`).

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { AlertTriangle, Mic, RefreshCw, Repeat, Video } from "lucide-react";
import axios from "axios";
import { cn } from "@/lib/utils";
import { Button } from "../ui/Button";
import { useCreateMeetSpace, useMeetLinkInEffect, useSessionVenue, useSetSessionVenue } from "../../data/venue";
import { useGoogleStatus, useMeetDeliveryEnabled } from "../../data/google";
import { useAuthStore } from "../../stores/authStore";
import { MeetLinkPicker, meetAutoAvailability } from "./MeetLinkPicker";
import { normalizeMeetLink } from "../../lib/meetLink";
import type { SessionVenue } from "../../types";
import { MeetLinkField } from "./MeetLinkField";
import { ModeOption } from "./DeliveryModeCard";
import { SwitchToMeetDialog } from "./SwitchToMeetDialog";
import { StartNotices } from "../session/StartNotices";
import { recordVenueSwitch, type StartNotice } from "../../lib/startNotices";

type Choice = "follow" | SessionVenue;

function modeKey(venue: SessionVenue | null | undefined): string {
  return venue === "google_meet" ? "delivery.meet" : "delivery.afifa";
}

export interface SessionDeliveryCardProps {
  sessionId: string;
  roomId: string;
  /** The series' own mode, for «كما في السلسلة (…)». */
  seriesVenue?: SessionVenue | null;
  /** AF-035: the حلقة's أميرة (row A uses her Google account). */
  teacherId?: string | null;
}

export function SessionDeliveryCard({ sessionId, roomId, seriesVenue, teacherId }: SessionDeliveryCardProps) {
  const { t } = useTranslation();
  const meetOn = useMeetDeliveryEnabled();
  const query = useSessionVenue(sessionId);
  const data = query.data;
  const viewerId = useAuthStore((s) => s.user?.id ?? null);
  const live = data?.status === "in_progress";
  const googleStatus = useGoogleStatus(meetOn && !!data && !live);
  const inEffect = useMeetLinkInEffect(sessionId, roomId, meetOn && live && data?.venue === "google_meet");
  const [choice, setChoice] = useState<Choice>("follow");
  const [draft, setDraft] = useState("");
  const [switchOpen, setSwitchOpen] = useState(false);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string; live?: boolean } | null>(null);
  const [openNotice, setOpenNotice] = useState<StartNotice | null>(null);
  const replace = useCreateMeetSpace(
    roomId,
    sessionId,
    () => setMessage({ kind: "ok", text: t("meetLink.newNowDone") }),
    (text) => setMessage({ kind: "error", text }),
  );

  const save = useSetSessionVenue(
    sessionId,
    roomId,
    (next) => {
      const backInRoom = next.status === "in_progress" && next.venue === "livekit";
      setMessage({ kind: "ok", text: backInRoom ? t("switch.toAfifaDone") : t("delivery.saved"), live: backInRoom });
      if (next.status === "in_progress") setOpenNotice(recordVenueSwitch(sessionId, next));
    },
    (text) => setMessage({ kind: "error", text }),
  );

  useEffect(() => {
    if (!data) return;
    setChoice(data.venue_override ?? "follow");
    setDraft(data.meet_link ?? "");
  }, [data]);

  if (query.isPending) return null;
  if (query.isError || !data) {
    const status = axios.isAxiosError(query.error) ? query.error.response?.status : undefined;
    if (status === 403 || status === 404) return null;
    return (
      <div className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm">
        <p className="text-sm text-red-600" role="alert">
          {t("delivery.errors.generic")}
        </p>
      </div>
    );
  }
  if (data.status !== "scheduled" && data.status !== "in_progress") return null;

  const busy = save.isPending;
  const running = data.status === "in_progress";
  const onMeet = meetOn && data.venue === "google_meet";

  if (running) {
    return (
      <section className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm" data-testid="session-delivery-card">
        <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("delivery.thisSession")}</h2>
        <p className="mt-1 text-sm text-[var(--color-text-muted)]">
          {t("delivery.inEffect", { mode: t(modeKey(onMeet ? "google_meet" : "livekit")) })}
        </p>
        <div className="mt-3 flex flex-wrap gap-2">
          {onMeet ? (
            <Button
              type="button"
              variant="secondary"
              loading={busy}
              data-testid="session-back-to-afifa"
              onClick={() => {
                if (!window.confirm(t("switch.toAfifaConfirm"))) return;
                setMessage(null);
                save.mutate({ venue: "livekit" });
              }}
            >
              <Mic aria-hidden />
              {t("switch.toAfifa")}
            </Button>
          ) : meetOn ? (
            <Button type="button" variant="outline" onClick={() => setSwitchOpen(true)} data-testid="session-switch-to-meet">
              <Video aria-hidden />
              {t("switch.toMeet")}
            </Button>
          ) : null}
          {onMeet && inEffect.source === "google" && inEffect.target ? (
            <Button
              type="button"
              variant="outline"
              loading={replace.isPending}
              data-testid="session-meet-new-now"
              onClick={() => {
                if (!inEffect.target || !window.confirm(t("meetLink.newConfirm"))) return;
                setMessage(null);
                replace.mutate(inEffect.target);
              }}
            >
              <RefreshCw aria-hidden />
              {t("meetLink.newNow")}
            </Button>
          ) : null}
        </div>
        {onMeet && inEffect.source === "google" ? (
          <p className="mt-3 flex items-start gap-2 text-xs text-[var(--color-gold-text)]" data-testid="session-meet-sixty">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            <span>{t("meetLink.sixtyMinutes")}</span>
          </p>
        ) : null}
        {message ? (
          <p
            className={cn("mt-3 text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
            role={message.kind === "ok" ? "status" : "alert"}
          >
            {message.text}{" "}
            {message.live ? (
              <Link to={`/sessions/${sessionId}/live`} className="font-semibold underline">
                {t("liveSession.enterLive")}
              </Link>
            ) : null}
          </p>
        ) : null}
        {openNotice ? (
          <div className="mt-3">
            <StartNotices notice={openNotice} onClose={() => setOpenNotice(null)} />
          </div>
        ) : null}
        <SwitchToMeetDialog
          open={switchOpen}
          onOpenChange={setSwitchOpen}
          sessionId={sessionId}
          roomId={roomId}
          teacherId={teacherId}
          onSwitched={(result) => {
            setMessage({ kind: "ok", text: t("switch.notice") });
            setOpenNotice(recordVenueSwitch(sessionId, result));
          }}
        />
      </section>
    );
  }

  const followLabel = seriesVenue ? t("delivery.followSeriesValue", { mode: t(modeKey(seriesVenue)) }) : t("delivery.followSeries");
  const normalized = normalizeMeetLink(draft);
  const draftEmpty = draft.trim() === "";
  const draftInvalid = !draftEmpty && normalized === null;
  const linkChanged = (draftEmpty ? null : normalized) !== (data.meet_link ?? null);
  const dirty = choice !== (data.venue_override ?? "follow") || (choice === "google_meet" && linkChanged);
  const needsLink = choice === "google_meet" && draftEmpty && !data.room_meet_link;
  // The venue answer's source and room describe the link in effect (the
  // حلقة's own, else the series'); the picker works on this حلقة's own link.
  const ownSource = data.meet_link ? (data.meet_link_source ?? "pasted") : null;
  const ownSpace = data.meet_link ? data.meet_space : null;
  const availability = meetAutoAvailability({
    status: googleStatus.data,
    viewerId,
    teacherId,
    source: ownSource,
    createOffered: data.meet_create_offered,
  });
  const usePicker = choice === "google_meet" && availability.shown;

  return (
    <section className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm" data-testid="session-delivery-card">
      <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("delivery.thisSession")}</h2>
      <p className="mt-1 mb-4 text-sm text-[var(--color-text-muted)]">{t("delivery.thisSessionHint")}</p>
      <div role="radiogroup" aria-label={t("delivery.thisSession")} className={cn("grid gap-3", meetOn ? "sm:grid-cols-3" : "sm:grid-cols-2")}>
        <ModeOption
          value="follow"
          label={followLabel}
          hint={t("delivery.inEffect", { mode: t(modeKey(data.venue)) })}
          icon={<Repeat className="size-5" aria-hidden />}
          selected={choice === "follow"}
          disabled={busy}
          onSelect={() => setChoice("follow")}
        />
        <ModeOption
          value="livekit"
          label={t("delivery.afifa")}
          hint={t("delivery.afifaHint")}
          icon={<Mic className="size-5" aria-hidden />}
          selected={choice === "livekit"}
          disabled={busy}
          onSelect={() => setChoice("livekit")}
        />
        {meetOn ? (
          <ModeOption
            value="google_meet"
            label={t("delivery.meet")}
            hint={t("delivery.meetHint")}
            icon={<Video className="size-5" aria-hidden />}
            selected={choice === "google_meet"}
            disabled={busy}
            onSelect={() => setChoice("google_meet")}
          />
        ) : null}
      </div>

      {usePicker ? (
        <MeetLinkPicker
          scope="session"
          roomId={roomId}
          sessionId={sessionId}
          link={data.meet_link}
          source={ownSource}
          space={ownSpace}
          seriesLink={data.room_meet_link}
          availability={availability}
          venueIsMeet={data.venue_override === "google_meet"}
          disabled={busy}
          onSave={(input) => save.mutateAsync({ venue: "google_meet", ...input })}
        />
      ) : choice === "google_meet" ? (
        <div className="mt-4">
          <MeetLinkField
            value={draft}
            onChange={setDraft}
            label={t("delivery.sessionMeetLink")}
            hint={
              data.room_meet_link
                ? `${t("delivery.sessionMeetLinkHint")} ${t("delivery.seriesLink", { link: data.room_meet_link })}`
                : undefined
            }
            optional={!!data.room_meet_link}
            disabled={busy}
          />
        </div>
      ) : null}

      <div className={usePicker ? "hidden" : "mt-4"}>
        <Button
          type="button"
          size="sm"
          disabled={!dirty || draftInvalid || needsLink}
          loading={busy}
          data-testid="session-delivery-save"
          onClick={() => {
            setMessage(null);
            if (choice === "follow") save.mutate({ venue: null });
            else if (choice === "livekit") save.mutate({ venue: "livekit" });
            else save.mutate({ venue: "google_meet", meet_link: draftEmpty ? null : normalized });
          }}
        >
          {t("delivery.save")}
        </Button>
      </div>
      {message ? (
        <p
          className={cn("mt-3 text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
          role={message.kind === "ok" ? "status" : "alert"}
        >
          {message.text}
        </p>
      ) : null}
    </section>
  );
}
