// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 / AF-035 W4: the live room's "moved to Google Meet" state. Two
// messages fill it, in either order, for the أميرة who switched: the server's
// `venue-changed` broadcast (everyone gets it: the join code) and the answer
// of her own venue PUT (the join code and the `meet_open` lines). Neither may
// wipe what the other brought.

import type { StartNotice } from "./startNotices";

export interface MovedToMeet {
  code: string | null;
  /** The switch answer's `meet_open` lines, for the one who switched. */
  notice?: StartNotice | null;
}

/** The `venue-changed` broadcast: its code; lines her own answer brought stay. */
export function afterBroadcast(prev: MovedToMeet | null, joinCode: string | null): MovedToMeet {
  return { code: joinCode ?? prev?.code ?? null, notice: prev?.notice ?? null };
}

/** Her own switch answer: its code (else the broadcast's) and its lines. */
export function afterOwnSwitch(
  prev: MovedToMeet | null,
  joinCode: string | null | undefined,
  notice: StartNotice | null,
): MovedToMeet {
  return { code: joinCode ?? prev?.code ?? null, notice };
}
