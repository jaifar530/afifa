// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 5.3): the pasted Google Meet link. Mirrors the server's
// normaliser so the أميرة sees the link that will be stored before she saves;
// the server decides.
//
// Accepted: `https://meet.google.com/<code>` where the code is
// `[a-z]+-[a-z]+-[a-z]+` (at most 128 characters). Forgiving on input:
// surrounding spaces, capitals, a missing `https://`, a query or fragment, and
// a whole pasted "joining info" text (the first `meet.google.com/...` in it).
// Refused: `http`, other hosts (also `meet.google.com.evil.example`), a port,
// user info, paths that are not exactly one meeting code (`/new`, `/landing`,
// `/lookup/...`).

const MEET_HOST = "meet.google.com";
const CODE_RE = /^[a-z]+-[a-z]+-[a-z]+$/;
const MAX_CODE_LEN = 128;

/** The example shown beside the field and in the error. */
export const MEET_LINK_EXAMPLE = "https://meet.google.com/abc-defg-hij";

/** The first thing in a pasted text that looks like a Meet address. */
function pickCandidate(text: string): string | null {
  if (!/\s/.test(text)) return text;
  const match = /(?:[a-z][a-z0-9+.-]*:\/\/)?meet\.google\.com[^\s<>"'()]*/i.exec(text);
  return match ? match[0] : null;
}

/**
 * The canonical form `https://meet.google.com/abc-defg-hij`, or null when the
 * input is not a Meet meeting link.
 */
export function normalizeMeetLink(raw: string | null | undefined): string | null {
  const text = (raw ?? "").trim();
  if (!text) return null;
  let candidate = pickCandidate(text);
  if (!candidate) return null;

  const scheme = /^([a-z][a-z0-9+.-]*):\/\//i.exec(candidate);
  if (scheme) {
    if (scheme[1]!.toLowerCase() !== "https") return null;
    candidate = candidate.slice(scheme[0].length);
  }

  // Drop a query or fragment, then split the authority from the path.
  const cut = candidate.search(/[?#]/);
  const withoutQuery = cut === -1 ? candidate : candidate.slice(0, cut);
  const slash = withoutQuery.indexOf("/");
  if (slash === -1) return null;
  const authority = withoutQuery.slice(0, slash).toLowerCase();
  // Exactly the host: no user info, no port, no longer host name.
  if (authority !== MEET_HOST) return null;

  const code = withoutQuery.slice(slash + 1).toLowerCase();
  if (code.length === 0 || code.length > MAX_CODE_LEN) return null;
  if (!CODE_RE.test(code)) return null;
  return `https://${MEET_HOST}/${code}`;
}

/** True when the input normalises to a Meet link. */
export function isValidMeetLink(raw: string | null | undefined): boolean {
  return normalizeMeetLink(raw) !== null;
}
