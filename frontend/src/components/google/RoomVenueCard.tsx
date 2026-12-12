// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-009: Room → "مكان الحصة": Afifa audio room (default) or Google Meet.

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { AlertTriangle, Mic, Video } from "lucide-react";
import i18n from "../../i18n";
import { cn } from "@/lib/utils";
import { useCalendarStatus, usePublicGoogleFeatures, useSetRoomVenue } from "../../data/google";
import type { Room, SessionVenue } from "../../types";

function venueErrorMessage(code: string | null, fallback: string): string {
  if (code) {
    const key = `venue.errors.${code}`;
    if (i18n.exists(key)) return i18n.t(key);
  }
  return fallback;
}

export interface RoomVenueCardProps {
  room: Room;
  userId: string;
  isArchived?: boolean;
}

export function RoomVenueCard({ room, userId, isArchived = false }: RoomVenueCardProps) {
  const { t } = useTranslation();
  const features = usePublicGoogleFeatures();
  const meetEnabled = features.data?.google_meet_enabled === true;
  const isOwnRoom = userId === room.teacher_id;
  const calendar = useCalendarStatus(isOwnRoom && meetEnabled);
  const current: SessionVenue = room.venue ?? "livekit";

  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [needsConnect, setNeedsConnect] = useState(false);

  const setVenue = useSetRoomVenue(
    room.id,
    () => {
      setSaved(true);
      setNeedsConnect(false);
    },
    (code, message) => {
      if (code === "calendar_not_connected") setNeedsConnect(true);
      else setError(venueErrorMessage(code, message));
    },
  );

  if (!meetEnabled && current !== "google_meet") return null;

  // The room's teacher has to have a working calendar connection for Meet.
  // An admin editing someone else's room learns it from the API (409).
  const teacherNotConnected =
    isOwnRoom && calendar.data != null && (!calendar.data.connected || calendar.data.status !== "active");
  const showConnectFirst = needsConnect || teacherNotConnected;
  const disabled = isArchived || setVenue.isPending;

  const choose = (venue: SessionVenue) => {
    if (venue === current || disabled) return;
    setError(null);
    setSaved(false);
    if (venue === "google_meet" && (!meetEnabled || teacherNotConnected)) {
      if (teacherNotConnected) setNeedsConnect(true);
      return;
    }
    setVenue.mutate(venue);
  };

  const options: { value: SessionVenue; label: string; hint: string; icon: typeof Mic; blocked: boolean }[] = [
    {
      value: "livekit",
      label: t("venue.livekit"),
      hint: t("venue.livekitHint"),
      icon: Mic,
      blocked: false,
    },
    {
      value: "google_meet",
      label: t("venue.meet"),
      hint: t("venue.meetHint"),
      icon: Video,
      blocked: !meetEnabled || teacherNotConnected,
    },
  ];

  return (
    <div className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm">
      <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("venue.title")}</h2>
      <p className="mt-1 mb-4 text-sm text-[var(--color-text-muted)]">{t("venue.description")}</p>

      <div role="radiogroup" aria-label={t("venue.title")} className="grid gap-3 sm:grid-cols-2">
        {options.map((opt) => {
          const selected = current === opt.value;
          const Icon = opt.icon;
          return (
            <button
              key={opt.value}
              type="button"
              role="radio"
              aria-checked={selected}
              disabled={disabled}
              onClick={() => choose(opt.value)}
              className={cn(
                "flex items-start gap-3 rounded-xl border px-4 py-3 text-start transition-colors",
                selected
                  ? "border-[var(--color-primary)] bg-[var(--color-primary-tint)]"
                  : "border-gray-200 hover:border-[var(--color-primary-light)]",
                opt.blocked && !selected && "opacity-70",
                disabled && "cursor-not-allowed",
              )}
            >
              <Icon
                className={cn(
                  "mt-0.5 size-5 shrink-0",
                  selected ? "text-[var(--color-primary)]" : "text-[var(--color-text-muted)]",
                )}
                aria-hidden
              />
              <span className="flex flex-col gap-0.5">
                <span className="text-sm font-semibold text-[var(--color-text)]">{opt.label}</span>
                <span className="text-xs text-[var(--color-text-muted)]">{opt.hint}</span>
              </span>
            </button>
          );
        })}
      </div>

      {meetEnabled || current === "google_meet" ? (
        <p className="mt-3 flex items-start gap-2 text-xs text-[var(--color-gold-text)]">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          <span>{t("venue.meetLimit")}</span>
        </p>
      ) : null}

      {showConnectFirst ? (
        <div className="mt-3 rounded-xl border border-[var(--color-primary)]/20 bg-[var(--color-primary-tint)] px-4 py-3 text-sm">
          {isOwnRoom ? (
            <Link to="/profile" className="font-semibold text-[var(--color-primary)] hover:underline">
              {t("venue.connectFirst")}
            </Link>
          ) : (
            <span className="font-semibold text-[var(--color-primary)]">{t("venue.connectFirst")}</span>
          )}
          <p className="mt-1 text-xs text-[var(--color-text-muted)]">
            {isOwnRoom ? t("venue.connectFirstHint") : t("venue.connectFirstTeacherHint")}
          </p>
        </div>
      ) : null}

      {!meetEnabled && current === "google_meet" ? (
        <p className="mt-3 text-xs text-[var(--color-text-muted)]">{t("venue.meetOff")}</p>
      ) : null}

      {error ? (
        <p className="mt-3 text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      {saved ? (
        <p className="mt-3 text-sm text-[var(--color-primary)]" role="status">
          {t("venue.saved")}
        </p>
      ) : null}
    </div>
  );
}
