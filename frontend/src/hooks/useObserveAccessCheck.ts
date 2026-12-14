// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { observeAccessFrom, type ObserveAnswer } from "../lib/observeAccess";
import type { SessionDetail } from "../types";

type Answer = ObserveAnswer & { session?: SessionDetail };

export interface UseObserveAccessCheckOptions {
  sessionId: string;
  /** Read when a check starts: is she in this session as an observer? */
  isObserving: () => boolean;
  /** The session is no longer in progress: the fresh answer, for the page's cache. */
  onEnded?: (session: SessionDetail) => void;
}

export interface UseObserveAccessCheckReturn {
  /** She may no longer listen: the page stops reconnecting and says so. */
  lost: boolean;
  /** Ask the server (after a refused reconnect). One request at a time; does nothing for a non-observer. */
  check: () => void;
}

/**
 * AF-019 phase 5: the server drops an observer whose scope or role changed
 * (closes her WebSocket, removes her from LiveKit) and refuses her reconnects.
 * The browser hides why a reconnect failed, so after each refused attempt the
 * live page asks `GET /sessions/{id}` ({@link observeAccessFrom}). A network
 * error keeps the retries going, so a blip still recovers on its own.
 */
export function useObserveAccessCheck({
  sessionId,
  isObserving,
  onEnded,
}: UseObserveAccessCheckOptions): UseObserveAccessCheckReturn {
  const [lostFor, setLostFor] = useState<string | null>(null);
  const inFlight = useRef(false);
  const mounted = useRef(true);
  const optsRef = useRef({ isObserving, onEnded });
  optsRef.current = { isObserving, onEnded };

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const check = useCallback(() => {
    if (!sessionId || inFlight.current || !optsRef.current.isObserving()) return;
    inFlight.current = true;
    const forSession = sessionId;
    void api
      .get<SessionDetail>(`/sessions/${forSession}`)
      .then(
        ({ data }): Answer => ({ status: 200, session: data }),
        (err: { response?: { status?: number } }): Answer => ({ status: err?.response?.status ?? 0 }),
      )
      .then((answer) => {
        if (!mounted.current) return;
        const access = observeAccessFrom(answer);
        if (access === "lost") setLostFor(forSession);
        else if (access === "ended" && answer.session) optsRef.current.onEnded?.(answer.session);
      })
      .finally(() => {
        inFlight.current = false;
      });
  }, [sessionId]);

  return { lost: lostFor !== null && lostFor === sessionId, check };
}
