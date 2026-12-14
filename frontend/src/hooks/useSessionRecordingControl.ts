// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-007: the teacher's record control in a live session. The server decides
// who may record (`can_manage`); LiveKit's room flag says whether the room is
// being recorded and is the trigger to read the server's state again.

import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  recordingErrorMessage,
  useCurrentRecording,
  useStartRecording,
  useStopRecording,
} from "@/data/recordings";
import { elapsedSince } from "@/lib/recordingFormat";

export interface UseSessionRecordingControlOptions {
  sessionId: string | undefined;
  /** `/api/config` says recording is available. */
  enabled: boolean;
  /** The user joined as the session's teacher (or an admin). */
  isTeacher: boolean;
  /** LiveKit's `room.isRecording`. */
  roomIsRecording: boolean;
}

export interface SessionRecordingControl {
  /** Show the record control: recording is available and the server lets this user manage it. */
  canRecord: boolean;
  /** A recording of this session is starting or running. */
  isRecording: boolean;
  /** A request is on its way, or the recording is finishing. */
  busy: boolean;
  /** Time since the recording started, e.g. `12:04`. */
  elapsedLabel: string;
  start: () => void;
  stop: () => void;
  /** Localized message of the last failed start or stop. */
  error: string | null;
  clearError: () => void;
}

export function useSessionRecordingControl({
  sessionId,
  enabled,
  isTeacher,
  roomIsRecording,
}: UseSessionRecordingControlOptions): SessionRecordingControl {
  const { t } = useTranslation();
  const [error, setError] = useState<string | null>(null);
  const query = useCurrentRecording(sessionId, enabled && isTeacher);
  const onError = (err: unknown) => setError(recordingErrorMessage(err, t));
  const startMutation = useStartRecording(sessionId ?? "", onError);
  const stopMutation = useStopRecording(sessionId ?? "", onError);

  const { refetch } = query;
  const queryEnabled = enabled && isTeacher && !!sessionId;
  // The room flag changed (started, stopped, or stopped by the server at the
  // session end or the time limit): read the server's state again.
  useEffect(() => {
    if (queryEnabled) void refetch();
  }, [roomIsRecording, queryEnabled, refetch]);

  const current = query.data?.current ?? null;
  const status = current?.status;
  const isRecording = status === "starting" || status === "active";
  const busy = startMutation.isPending || stopMutation.isPending || status === "ending";

  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!isRecording) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [isRecording]);

  const { mutate: mutateStart } = startMutation;
  const { mutate: mutateStop } = stopMutation;
  const start = useCallback(() => {
    setError(null);
    mutateStart();
  }, [mutateStart]);
  const stop = useCallback(() => {
    setError(null);
    mutateStop();
  }, [mutateStop]);
  const clearError = useCallback(() => setError(null), []);

  return {
    canRecord: queryEnabled && query.data?.enabled === true && query.data.can_manage === true,
    isRecording,
    busy,
    elapsedLabel: current ? elapsedSince(current.started_at, now) : "",
    start,
    stop,
    error,
    clearError,
  };
}
