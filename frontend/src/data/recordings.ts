// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-007/008: session recordings (`/api/sessions/{id}/recording*`,
// `/api/recordings/{id}*`, `/api/admin/recordings/usage`).

import axios from "axios";
import { useQuery } from "@tanstack/react-query";
import { api, userFacingApiError } from "../lib/api";
import { recordingKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";

export type RecordingStatus = "starting" | "active" | "ending" | "ready" | "failed";

export interface RecordingView {
  id: string;
  status: RecordingStatus;
  mode: "video" | "audio";
  started_at: string;
  ended_at: string | null;
  duration_ms: number | null;
  bytes: number;
  keep: boolean;
  /** When the server deletes it; null when kept. */
  delete_after: string | null;
  started_by_name: string | null;
  can_manage: boolean;
}

export interface CurrentRecording {
  /** Recording can be started on this server. */
  enabled: boolean;
  /** The caller may start and stop it. */
  can_manage: boolean;
  /** The unfinished recording, if any. */
  current: RecordingView | null;
}

export interface RecordingLink {
  url: string;
  expires_at: string;
}

export interface RecordingUsage {
  used_bytes: number;
  limit_bytes: number;
  count: number;
  running: number;
}

export function isUnfinished(status: RecordingStatus): boolean {
  return status === "starting" || status === "active" || status === "ending";
}

/** Error codes the recording endpoints answer with (`{"error": code}`). */
const ERROR_CODES = new Set([
  "recording_disabled",
  "session_not_live",
  "already_recording",
  "recording_finishing",
  "too_many_recordings",
  "recording_storage_full",
  "recorder_unavailable",
  "not_recording",
  "download_not_allowed",
  "recording_not_ready",
  "recording_in_progress",
  "storage_unavailable",
  "storage_error",
]);

/** The API error code of a failed request, if any. */
export function recordingErrorCode(err: unknown): string | null {
  if (!axios.isAxiosError(err)) return null;
  const code = (err.response?.data as { error?: unknown } | undefined)?.error;
  return typeof code === "string" ? code : null;
}

/** A localized message for a failed recording request (`t` from the caller). */
export function recordingErrorMessage(err: unknown, t: (key: string) => string): string {
  const code = recordingErrorCode(err);
  if (code && ERROR_CODES.has(code)) return t(`recording.errors.${code}`);
  return userFacingApiError(err);
}

export function useCurrentRecording(sessionId: string | undefined, enabled: boolean) {
  return useQuery({
    queryKey: recordingKeys.current(sessionId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<CurrentRecording>(`sessions/${sessionId}/recording`, { signal });
      return data;
    },
    enabled: enabled && !!sessionId,
    // The status moves on the server (starting -> active -> ending).
    refetchInterval: (q) => (q.state.data?.current ? 10_000 : false),
    retry: false,
  });
}

export function useSessionRecordings(sessionId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: recordingKeys.list(sessionId ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<RecordingView[]>(`sessions/${sessionId}/recordings`, { signal });
      return data;
    },
    enabled: enabled && !!sessionId,
    refetchInterval: (q) => (q.state.data?.some((r) => isUnfinished(r.status)) ? 10_000 : false),
    retry: false,
  });
}

export async function fetchRecordingLink(recordingId: string, download = false): Promise<RecordingLink> {
  const { data } = await api.get<RecordingLink>(`recordings/${recordingId}/link`, {
    params: download ? { download: 1 } : undefined,
  });
  return data;
}

export function useStartRecording(sessionId: string, onError?: (err: unknown) => void) {
  return useApiMutation<RecordingView, void>({
    mutationFn: async () => {
      const { data } = await api.post<RecordingView>(`sessions/${sessionId}/recording/start`);
      return data;
    },
    invalidates: [recordingKeys.current(sessionId), recordingKeys.list(sessionId)],
    onError: (_message, err) => onError?.(err),
  });
}

export function useStopRecording(sessionId: string, onError?: (err: unknown) => void) {
  return useApiMutation<RecordingView, void>({
    mutationFn: async () => {
      const { data } = await api.post<RecordingView>(`sessions/${sessionId}/recording/stop`);
      return data;
    },
    invalidates: [recordingKeys.current(sessionId), recordingKeys.list(sessionId)],
    onError: (_message, err) => onError?.(err),
  });
}

export function useSetRecordingKeep(sessionId: string, onError?: (err: unknown) => void) {
  return useApiMutation<RecordingView, { id: string; keep: boolean }>({
    mutationFn: async ({ id, keep }) => {
      const { data } = await api.patch<RecordingView>(`recordings/${id}`, { keep });
      return data;
    },
    invalidates: [recordingKeys.list(sessionId)],
    onError: (_message, err) => onError?.(err),
  });
}

export function useDeleteRecording(sessionId: string, onError?: (err: unknown) => void) {
  return useApiMutation<void, string>({
    mutationFn: async (id) => {
      await api.delete(`recordings/${id}`);
    },
    invalidates: [recordingKeys.list(sessionId), recordingKeys.usage()],
    onError: (_message, err) => onError?.(err),
  });
}

export function useRecordingUsage() {
  return useQuery({
    queryKey: recordingKeys.usage(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<RecordingUsage>("admin/recordings/usage", { signal });
      return data;
    },
    retry: false,
  });
}
