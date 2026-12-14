// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030: delivery mode and the pasted Meet link (contract 2.3, decision D3).
// `GET/PUT /api/rooms/{id}/venue` for the series, `GET/PUT /api/sessions/{id}/venue`
// for one حلقة (a PUT on a running حلقة is the switch of plan 4.3).

import { useQuery } from "@tanstack/react-query";
import i18n from "../i18n";
import { api } from "../lib/api";
import { attendanceKeys, courseKeys, roomKeys, sessionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import type { MeetSpaceAnswer, RoomVenueSettings, SessionVenue, SessionVenueSettings } from "../types";
import { apiErrorCode } from "./join";

/** Localised message for a venue refusal. */
export function venueErrorMessage(err: unknown, fallback?: string): string {
  const code = apiErrorCode(err);
  if (code) {
    const key = `delivery.errors.${code}`;
    if (i18n.exists(key)) return i18n.t(key);
  }
  return fallback || i18n.t("delivery.errors.generic");
}

export function useRoomVenue(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: roomKeys.venue(roomId ?? ""),
    queryFn: async ({ signal }) => (await api.get<RoomVenueSettings>(`rooms/${roomId}/venue`, { signal })).data,
    enabled: !!roomId && enabled,
  });
}

export interface RoomVenueInput {
  venue: SessionVenue;
  /** Absent keeps the stored link; null or "" clears it. */
  meet_link?: string | null;
}

export function useSetRoomVenue(
  roomId: string,
  onSuccess?: (data: RoomVenueSettings) => void,
  onError?: (message: string, err: unknown) => void,
) {
  return useApiMutation<RoomVenueSettings, RoomVenueInput>({
    mutationFn: async (input) => (await api.put<RoomVenueSettings>(`rooms/${roomId}/venue`, input)).data,
    invalidates: [roomKeys.venue(roomId), roomKeys.detail(roomId), sessionKeys.all, courseKeys.all],
    onSuccess: (data) => onSuccess?.(data),
    onError: (_message, err) => onError?.(venueErrorMessage(err), err),
  });
}

export function useSessionVenue(sessionId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: sessionKeys.venue(sessionId ?? ""),
    queryFn: async ({ signal }) =>
      (await api.get<SessionVenueSettings>(`sessions/${sessionId}/venue`, { signal })).data,
    enabled: !!sessionId && enabled,
  });
}

export interface SessionVenueInput {
  /** null follows the series. */
  venue: SessionVenue | null;
  /** Absent keeps this حلقة's stored link; null or "" clears it. */
  meet_link?: string | null;
  /** Also set the series (the switch dialog's «للحلقات القادمة أيضًا»). */
  apply_to_series?: boolean;
}

export function useSetSessionVenue(
  sessionId: string,
  roomId: string | undefined,
  onSuccess?: (data: SessionVenueSettings) => void,
  onError?: (message: string, err: unknown) => void,
) {
  return useApiMutation<SessionVenueSettings, SessionVenueInput>({
    mutationFn: async (input) =>
      (await api.put<SessionVenueSettings>(`sessions/${sessionId}/venue`, input)).data,
    invalidates: [
      sessionKeys.venue(sessionId),
      sessionKeys.detail(sessionId),
      sessionKeys.all,
      attendanceKeys.sheet(sessionId),
      ...(roomId ? [roomKeys.venue(roomId), roomKeys.detail(roomId)] : []),
    ],
    onSuccess: (data) => onSuccess?.(data),
    onError: (_message, err) => onError?.(venueErrorMessage(err), err),
  });
}

// ─── AF-035: Meet rooms made by Afifa ─────────────────────────────────────

/**
 * Localised message for a refused Meet-room or Google call. W3: the codes are
 * the server's (`google/meet_space.rs`, `google/connection.rs`); the ones a
 * venue change shares (`session_completed`, `meet_delivery_disabled`,
 * `in_person_session`, `permission_disabled`) read as `delivery.errors.*`.
 */
export function meetLinkErrorMessage(err: unknown): string {
  const code = apiErrorCode(err);
  if (code) {
    for (const key of [`meetLink.errors.${code}`, `delivery.errors.${code}`]) {
      if (i18n.exists(key)) return i18n.t(key);
    }
  }
  return i18n.t("meetLink.errors.generic");
}

/** `POST /api/rooms/{id}/meet-space`: create, or replace the active room («رابط جديد»). */
export async function createRoomMeetSpace(roomId: string): Promise<MeetSpaceAnswer> {
  return (await api.post<MeetSpaceAnswer>(`rooms/${roomId}/meet-space`, {})).data;
}

/** `POST /api/sessions/{id}/meet-space`: a room for this حلقة only (it wins over the series'). */
export async function createSessionMeetSpace(sessionId: string): Promise<MeetSpaceAnswer> {
  return (await api.post<MeetSpaceAnswer>(`sessions/${sessionId}/meet-space`, {})).data;
}

export interface MeetSpaceTarget {
  kind: "room" | "session";
  id: string;
}

/**
 * Create or replace a Google-made room for a series or one حلقة. The venue
 * caches are read again (the link and its source changed).
 */
export function useCreateMeetSpace(
  roomId: string,
  sessionId?: string,
  onSuccess?: (answer: MeetSpaceAnswer, target: MeetSpaceTarget) => void,
  onError?: (message: string, err: unknown) => void,
) {
  return useApiMutation<MeetSpaceAnswer, MeetSpaceTarget>({
    mutationFn: async (target) =>
      target.kind === "room" ? createRoomMeetSpace(target.id) : createSessionMeetSpace(target.id),
    invalidates: [
      roomKeys.venue(roomId),
      roomKeys.detail(roomId),
      sessionKeys.all,
      ...(sessionId ? [sessionKeys.venue(sessionId)] : []),
    ],
    onSuccess: (answer, target) => onSuccess?.(answer, target),
    onError: (_message, err) => onError?.(meetLinkErrorMessage(err), err),
  });
}

/**
 * AF-035: where the Meet link in effect for a حلقة comes from, and which
 * room «رابط جديد الآن» replaces: this حلقة's own Google-made room when it has
 * its own link, otherwise the series' (so a leaked series room is the one
 * closed). Staff only (both venue endpoints are).
 */
export function useMeetLinkInEffect(sessionId: string, roomId: string, enabled = true) {
  const sessionVenue = useSessionVenue(sessionId, enabled);
  const ownLink = !!sessionVenue.data?.meet_link;
  const roomVenue = useRoomVenue(roomId, enabled && !!sessionVenue.data && !ownLink);
  if (!sessionVenue.data) return { source: null, target: null } as const;
  if (ownLink) {
    return {
      source: sessionVenue.data.meet_link_source ?? "pasted",
      target: { kind: "session", id: sessionId } as MeetSpaceTarget,
    } as const;
  }
  const roomSource = roomVenue.data?.meet_link ? roomVenue.data.meet_link_source ?? "pasted" : null;
  return { source: roomSource, target: { kind: "room", id: roomId } as MeetSpaceTarget } as const;
}
