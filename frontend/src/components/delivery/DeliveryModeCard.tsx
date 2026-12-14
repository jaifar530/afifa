// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 4.1, 5.3): «طريقة الحلقة» of a series, replacing AF-009's
// «مكان الحلقة». Three cards: حضوري / غرفة عفيفة / Google Meet. حضوري is
// information only here (switching online ↔ in person stays in the AF-024
// series form); the Meet card needs a pasted link and is hidden while the
// admin's switch is off.
// AF-035 (plan 5.5): new lines under the three names, and under Google Meet
// the two sources of the link (`MeetLinkPicker`) when row A is offered;
// otherwise AF-030's field exactly as before.
// W4: a change that lands a running حلقة of the series on a Google-made room
// opens it; the answer's `meet_open` shows the start's lines on this card.

import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { MapPin, Mic, Video } from "lucide-react";
import axios from "axios";
import { cn } from "@/lib/utils";
import { Button } from "../ui/Button";
import { useRoomVenue, useSetRoomVenue } from "../../data/venue";
import { useGoogleStatus } from "../../data/google";
import { useAuthStore } from "../../stores/authStore";
import { MeetLinkPicker, meetAutoAvailability } from "./MeetLinkPicker";
import { normalizeMeetLink } from "../../lib/meetLink";
import type { SessionVenue } from "../../types";
import { MeetLinkField } from "./MeetLinkField";
import { StartNotices } from "../session/StartNotices";
import { startNoticeFrom, type StartNotice } from "../../lib/startNotices";

type Choice = "in_person" | SessionVenue;

export function ModeOption({
  value,
  label,
  hint,
  icon,
  selected,
  disabled,
  onSelect,
}: {
  value: string;
  label: string;
  hint: string;
  icon: ReactNode;
  selected: boolean;
  disabled: boolean;
  onSelect?: () => void;
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      disabled={disabled}
      data-testid={`mode-${value}`}
      onClick={onSelect}
      className={cn(
        "flex min-w-0 items-start gap-3 rounded-xl border px-4 py-3 text-start transition-colors",
        selected
          ? "border-[var(--color-primary)] bg-[var(--color-primary-tint)]"
          : "border-gray-200 hover:border-[var(--color-primary-light)]",
        disabled && !selected && "cursor-not-allowed opacity-60",
        disabled && selected && "cursor-default",
      )}
    >
      <span className={cn("mt-0.5 shrink-0", selected ? "text-[var(--color-primary)]" : "text-[var(--color-text-muted)]")}>
        {icon}
      </span>
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="text-sm font-semibold text-[var(--color-text)]">{label}</span>
        <span className="text-xs text-[var(--color-text-muted)]">{hint}</span>
      </span>
    </button>
  );
}

export interface DeliveryModeCardProps {
  roomId: string;
  isArchived?: boolean;
  /** The place of a حضوري series, for the information line. */
  placeName?: string | null;
  /** AF-035: the series' أميرة (row A uses her Google account). */
  teacherId?: string | null;
}

export function DeliveryModeCard({ roomId, isArchived = false, placeName, teacherId }: DeliveryModeCardProps) {
  const { t } = useTranslation();
  const query = useRoomVenue(roomId);
  const data = query.data;
  const viewerId = useAuthStore((s) => s.user?.id ?? null);
  const googleStatus = useGoogleStatus(!!data && data.meet_delivery_enabled && data.delivery_mode !== "in_person");
  const [draft, setDraft] = useState("");
  const [meetChosen, setMeetChosen] = useState(false);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const [openNotice, setOpenNotice] = useState<StartNotice | null>(null);

  const save = useSetRoomVenue(
    roomId,
    (next) => {
      setDraft(next.meet_link ?? "");
      setMeetChosen(next.venue === "google_meet");
      setMessage({ kind: "ok", text: t("delivery.saved") });
      setOpenNotice(startNoticeFrom({ meet_open: next.meet_open ?? null }));
    },
    (text) => setMessage({ kind: "error", text }),
  );

  useEffect(() => {
    if (!data) return;
    setDraft(data.meet_link ?? "");
    setMeetChosen(data.venue === "google_meet");
  }, [data]);

  if (query.isPending) return null;
  if (query.isError || !data) {
    const status = axios.isAxiosError(query.error) ? query.error.response?.status : undefined;
    // Not hers to see (403) or an older server (404): nothing.
    if (status === 403 || status === 404) return null;
    return (
      <div className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm">
        <p className="text-sm text-red-600" role="alert">
          {t("delivery.errors.generic")}
        </p>
      </div>
    );
  }

  const inPerson = data.delivery_mode === "in_person";
  const meetAllowed = data.meet_delivery_enabled;
  const stored: Choice = inPerson ? "in_person" : data.venue;
  // With the admin's switch off every حلقة is held in the Afifa room.
  const shown: Choice = inPerson ? "in_person" : meetAllowed && meetChosen ? "google_meet" : "livekit";
  const busy = save.isPending;
  const locked = isArchived || inPerson || busy;
  const normalized = normalizeMeetLink(draft);
  const linkChanged = (normalized ?? draft.trim()) !== (data.meet_link ?? "");
  const canSaveMeet = normalized !== null && (stored !== "google_meet" || linkChanged);
  const availability = meetAutoAvailability({
    status: googleStatus.data,
    viewerId,
    teacherId,
    source: data.meet_link_source,
    createOffered: data.meet_create_offered,
  });

  const chooseAfifa = () => {
    setMessage(null);
    setMeetChosen(false);
    if (data.venue !== "livekit") save.mutate({ venue: "livekit" });
  };
  const chooseMeet = () => {
    setMessage(null);
    setMeetChosen(true);
    // A stored link is used at once; otherwise she pastes one first.
    if (data.venue !== "google_meet" && data.meet_link) save.mutate({ venue: "google_meet" });
  };

  return (
    <section
      className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm"
      aria-labelledby={`delivery-${roomId}`}
      data-testid="delivery-mode-card"
    >
      <h2 id={`delivery-${roomId}`} className="text-lg font-semibold text-[var(--color-text)]">
        {t("delivery.title")}
      </h2>
      <p className="mt-1 mb-4 text-sm text-[var(--color-text-muted)]">{t("delivery.description")}</p>

      <div role="radiogroup" aria-label={t("delivery.title")} className={cn("grid gap-3", meetAllowed ? "sm:grid-cols-3" : "sm:grid-cols-2")}>
        <ModeOption
          value="in_person"
          label={t("delivery.inPerson")}
          hint={t("delivery.inPersonHint")}
          icon={<MapPin className="size-5" aria-hidden />}
          selected={shown === "in_person"}
          disabled
        />
        <ModeOption
          value="livekit"
          label={t("delivery.afifa")}
          hint={t("delivery.afifaHint")}
          icon={<Mic className="size-5" aria-hidden />}
          selected={shown === "livekit"}
          disabled={locked}
          onSelect={chooseAfifa}
        />
        {meetAllowed ? (
          <ModeOption
            value="google_meet"
            label={t("delivery.meet")}
            hint={t("delivery.meetHint")}
            icon={<Video className="size-5" aria-hidden />}
            selected={shown === "google_meet"}
            disabled={locked}
            onSelect={chooseMeet}
          />
        ) : null}
      </div>

      {inPerson ? (
        <p className="mt-3 text-sm text-[var(--color-text-muted)]" data-testid="delivery-in-person">
          {t("delivery.inPersonCurrent")}
          {placeName ? ` ${t("courses.inPerson.at", { place: placeName })}` : ""}
        </p>
      ) : null}

      {!meetAllowed && data.venue === "google_meet" && !inPerson ? (
        <p className="mt-3 text-xs text-[var(--color-text-muted)]" data-testid="delivery-meet-off">
          {t("delivery.meetOff")}
        </p>
      ) : null}

      {shown === "google_meet" && availability.shown ? (
        <MeetLinkPicker
          scope="room"
          roomId={roomId}
          link={data.meet_link}
          source={data.meet_link_source ?? (data.meet_link ? "pasted" : null)}
          space={data.meet_space}
          availability={availability}
          venueIsMeet={stored === "google_meet"}
          disabled={isArchived || busy}
          onSave={(input) => save.mutateAsync({ venue: "google_meet", ...input })}
        />
      ) : shown === "google_meet" ? (
        <form
          className="mt-4 space-y-3"
          onSubmit={(e) => {
            e.preventDefault();
            if (!canSaveMeet || !normalized) return;
            setMessage(null);
            save.mutate({ venue: "google_meet", meet_link: normalized });
          }}
        >
          <MeetLinkField value={draft} onChange={setDraft} disabled={isArchived || busy} />
          <Button type="submit" size="sm" disabled={!canSaveMeet || isArchived} loading={busy} data-testid="delivery-save-meet">
            {stored === "google_meet" ? t("delivery.saveLink") : t("delivery.save")}
          </Button>
        </form>
      ) : null}

      {message ? (
        <p
          className={cn("mt-3 text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
          role={message.kind === "ok" ? "status" : "alert"}
        >
          {message.text}
        </p>
      ) : null}
      {openNotice ? (
        <div className="mt-3">
          <StartNotices notice={openNotice} onClose={() => setOpenNotice(null)} />
        </div>
      ) : null}
    </section>
  );
}
