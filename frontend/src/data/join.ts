// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030: the join link of a series (`/j/<code>`), contract sections 2.1-2.2 and 2.5.
// `POST /api/join/{code}` (logged opening), `GET /api/join/{code}/status`
// (read only, for the waiting screens), `GET /api/rooms/{id}/join-link`,
// `POST /api/rooms/{id}/join-link/regenerate` (admin), `GET /api/sessions/{id}/join-hits`.

import axios from "axios";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { courseKeys, roomKeys, sessionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import type { JoinAnswer, JoinHit, JoinLinkInfo } from "../types";

/** The API error code of a refusal (`{"error": "...", "code": "..."}`), else null. */
export function apiErrorCode(err: unknown): string | null {
  if (!axios.isAxiosError(err)) return null;
  const data = err.response?.data as { code?: unknown; error?: unknown } | undefined;
  if (typeof data?.code === "string") return data.code;
  if (typeof data?.error === "string") return data.error;
  return null;
}

/** The code as it goes into a URL path (the server ignores `-` and case). */
function codePath(code: string): string {
  return encodeURIComponent(code.trim());
}

/**
 * Open the link: the server resolves the حلقة, logs the opening and writes
 * attendance when due. `start` only matters for the room's teacher on a Meet
 * حلقة still `scheduled` (decision D1).
 */
export async function openJoinLink(code: string, opts: { start?: boolean } = {}): Promise<JoinAnswer> {
  const { data } = await api.post<JoinAnswer>(`join/${codePath(code)}`, opts.start ? { start: true } : {});
  return data;
}

/** The same resolution, read only: no log row, no attendance, never the Meet address. */
export async function fetchJoinStatus(code: string, signal?: AbortSignal): Promise<JoinAnswer> {
  const { data } = await api.get<JoinAnswer>(`join/${codePath(code)}/status`, { signal });
  return data;
}

export function useRoomJoinLink(roomId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: roomKeys.joinLink(roomId ?? ""),
    queryFn: async ({ signal }) => (await api.get<JoinLinkInfo>(`rooms/${roomId}/join-link`, { signal })).data,
    enabled: !!roomId && enabled,
    staleTime: 5 * 60_000,
  });
}

/** Admin: replace the code (the old link stops working at once). */
export function useRegenerateJoinLink(
  roomId: string,
  onSuccess?: (info: JoinLinkInfo) => void,
  onError?: (message: string) => void,
) {
  return useApiMutation<JoinLinkInfo, void>({
    mutationFn: async () => (await api.post<JoinLinkInfo>(`rooms/${roomId}/join-link/regenerate`)).data,
    invalidates: [roomKeys.joinLink(roomId), roomKeys.detail(roomId), roomKeys.lists(), sessionKeys.all, courseKeys.all],
    onSuccess: (info) => onSuccess?.(info),
    onError: (message) => onError?.(message),
  });
}

/** Who opened the link for one حلقة (whoever may see its attendance sheet). */
export function useJoinHits(sessionId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: sessionKeys.joinHits(sessionId ?? ""),
    queryFn: async ({ signal }) => (await api.get<JoinHit[]>(`sessions/${sessionId}/join-hits`, { signal })).data,
    enabled: !!sessionId && enabled,
    staleTime: 30_000,
  });
}
