// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * AF-019 phase 5: may an observer (the admin, a supervisor in her teacher's
 * session) still listen to a live session? The live page asks after a refused
 * reconnect, because the browser hides why a WebSocket upgrade failed.
 *
 * - `lost`: the session is out of her reach (404 outside a supervisor's scope,
 *   403 with no relation), or its halaqah no longer gives her `live_observe`.
 * - `ended`: the session is no longer in progress.
 * - `observes`: she still may; the retries go on.
 * - `unknown`: no usable answer (network, 5xx, 401); the retries go on.
 */
export type ObserveAccess = "observes" | "lost" | "ended" | "unknown";

export interface ObserveAnswer {
  /** HTTP status of `GET /sessions/{id}`; 0 when there was no answer. */
  status: number;
  session?: { status: string; capabilities?: string[] } | null;
}

export function observeAccessFrom(answer: ObserveAnswer): ObserveAccess {
  if (answer.status === 403 || answer.status === 404) return "lost";
  if (answer.status !== 200 || !answer.session) return "unknown";
  if (answer.session.status !== "in_progress") return "ended";
  const caps = answer.session.capabilities;
  if (Array.isArray(caps) && !caps.includes("live_observe")) return "lost";
  return "observes";
}
