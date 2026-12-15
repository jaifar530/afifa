// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-039 / AF-035: what a start answered that she must read: her earlier حلقة
// ended automatically (`ended_previous`), a Google-made room that could not be
// opened (`meet_open: "failed"`, retried by the server), and (W3) a room Afifa
// no longer manages because her Google permission is dead (`meet_open:
// "unmanaged"`: nobody will open it, she opens it herself in Meet). The answer arrives on the page that
// started (the حلقة page or the join page); it is kept for this tab
// (sessionStorage) so the حلقة page still shows it when she comes back from
// Google Meet.

import type { EndedPrevious, MeetOpenResult } from "../types";

export interface StartNotice {
  endedPrevious: EndedPrevious | null;
  meetOpenFailed: boolean;
  /** W3: optional, so a notice stored by the earlier shape still reads. */
  meetOpenUnmanaged?: boolean;
  at: number;
}

/** Kept for the length of a long حلقة. */
const MAX_AGE_MS = 6 * 60 * 60_000;

function key(sessionId: string): string {
  return `afifa.startNotice.${sessionId}`;
}

/** The notice in a start answer, or null when there is nothing to say. */
export function startNoticeFrom(
  answer: { ended_previous?: EndedPrevious | null; meet_open?: MeetOpenResult | null } | null | undefined,
  now: number = Date.now(),
): StartNotice | null {
  if (!answer) return null;
  const endedPrevious = answer.ended_previous ?? null;
  const meetOpenFailed = answer.meet_open === "failed";
  const meetOpenUnmanaged = answer.meet_open === "unmanaged";
  if (!endedPrevious && !meetOpenFailed && !meetOpenUnmanaged) return null;
  return { endedPrevious, meetOpenFailed, meetOpenUnmanaged, at: now };
}

export function saveStartNotice(sessionId: string, notice: StartNotice): void {
  try {
    window.sessionStorage.setItem(key(sessionId), JSON.stringify(notice));
  } catch {
    // Private mode or full storage: the notice is still shown where it arrived.
  }
}

export function readStartNotice(sessionId: string, now: number = Date.now()): StartNotice | null {
  try {
    const raw = window.sessionStorage.getItem(key(sessionId));
    if (!raw) return null;
    const notice = JSON.parse(raw) as StartNotice;
    if (typeof notice?.at !== "number" || now - notice.at > MAX_AGE_MS) {
      window.sessionStorage.removeItem(key(sessionId));
      return null;
    }
    return notice;
  } catch {
    return null;
  }
}

/**
 * W4: a venue PUT that lands a running حلقة on a Google-made room opens it, as
 * a start does, and answers `meet_open`. The opening lines are replaced in the
 * stored notice (the start's ended حلقة is kept), so the حلقة page shows them
 * when she comes back from Meet; `ok` clears an earlier `failed` line. Answers
 * the lines to show where the switch was made (without the ended حلقة, which
 * was shown at the start), or null: nothing for `ok`, null or a missing field
 * (a pasted link, back to the Afifa room, an older server).
 */
export function recordVenueSwitch(
  sessionId: string,
  answer: { meet_open?: MeetOpenResult | null } | null | undefined,
  now: number = Date.now(),
): StartNotice | null {
  const meetOpen = answer?.meet_open ?? null;
  if (meetOpen === null) return null;
  const shown = startNoticeFrom({ meet_open: meetOpen }, now);
  const stored = readStartNotice(sessionId, now);
  const endedPrevious = stored?.endedPrevious ?? null;
  if (!shown && !endedPrevious) {
    clearStartNotice(sessionId);
    return null;
  }
  saveStartNotice(sessionId, {
    endedPrevious,
    meetOpenFailed: shown?.meetOpenFailed ?? false,
    meetOpenUnmanaged: shown?.meetOpenUnmanaged ?? false,
    at: shown ? now : (stored?.at ?? now),
  });
  return shown;
}

export function clearStartNotice(sessionId: string): void {
  try {
    window.sessionStorage.removeItem(key(sessionId));
  } catch {
    // Nothing to do.
  }
}
