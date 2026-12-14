// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 5.3): the pasted Google Meet link. Mirrors the server's
// normaliser so the أميرة sees the link that will be stored before she saves;
// the server decides.
//
// Accepted: `https://meet.google.com/<code>` where the code is
// `[a-z]+-[a-z]+-[a-z]+` (at most 128 characters). Forgiving on input:
// surrounding spaces, capitals, a missing `https://`, a query or fragment, one
// trailing slash, brackets, quotes or sentence punctuation around it, and a
// whole pasted "joining info" text (the first word that is a Meet link).
// Refused: `http`, other hosts (also `meet.google.com.evil.example`), a port,
// user info, paths that are not exactly one meeting code (`/new`, `/landing`,
// `/lookup/...`).

const MEET_HOST = "meet.google.com";
const MAX_CODE_LEN = 128;
/** Longest input read, in UTF-8 bytes (as the server counts). */
const MAX_INPUT_LEN = 4000;
/** Brackets, quotes and the punctuation of a sentence around the link. */
const TRIM_CHARS = new Set(["<", ">", "(", ")", "[", "]", '"', "'", ",", ";", ".", "!"]);

/** The example shown beside the field and in the error. */
export const MEET_LINK_EXAMPLE = "https://meet.google.com/abc-defg-hij";

/** ASCII-only lower case, as the server does (`to_ascii_lowercase`). */
function asciiLower(text: string): string {
  return text.replace(/[A-Z]/g, (c) => c.toLowerCase());
}

/** `[a-z]+-[a-z]+-[a-z]+`, at most 128 characters. */
function validMeetingCode(code: string): boolean {
  if (code.length === 0 || code.length > MAX_CODE_LEN) return false;
  const parts = code.split("-");
  return parts.length === 3 && parts.every((p) => /^[a-z]+$/.test(p));
}

function trimSurrounding(word: string): string {
  let a = 0;
  let b = word.length;
  while (a < b && TRIM_CHARS.has(word[a]!)) a += 1;
  while (b > a && TRIM_CHARS.has(word[b - 1]!)) b -= 1;
  return word.slice(a, b);
}

/** One word of the input (the server's `normalize_word`). */
function normalizeWord(raw: string): string | null {
  const lower = asciiLower(trimSurrounding(raw));
  let rest = lower;
  const sep = lower.indexOf("://");
  if (sep !== -1) {
    // `http`, any other scheme, or a scheme with odd characters.
    if (lower.slice(0, sep) !== "https") return null;
    rest = lower.slice(sep + 3);
  }
  // Authority: up to the first `/`, `?` or `#`; the host alone.
  const end = rest.search(/[/?#]/);
  const authority = end === -1 ? rest : rest.slice(0, end);
  const after = end === -1 ? "" : rest.slice(end);
  if (authority !== MEET_HOST) return null;
  // Path: up to `?` or `#` (both dropped); one trailing slash tolerated.
  const pathEnd = after.search(/[?#]/);
  const path = pathEnd === -1 ? after : after.slice(0, pathEnd);
  if (!path.startsWith("/")) return null;
  let code = path.slice(1);
  if (code.endsWith("/")) code = code.slice(0, -1);
  if (!validMeetingCode(code)) return null;
  return `https://${MEET_HOST}/${code}`;
}

/**
 * The canonical form `https://meet.google.com/abc-defg-hij`, or null when the
 * input is not a Meet meeting link. The same steps as the server
 * (`join_link/meet_link.rs`): the first word that is a Meet link.
 */
export function normalizeMeetLink(raw: string | null | undefined): string | null {
  const text = (raw ?? "").trim();
  if (!text || new TextEncoder().encode(text).length > MAX_INPUT_LEN) return null;
  for (const word of text.split(/\s+/)) {
    if (!asciiLower(word).includes(MEET_HOST)) continue;
    const link = normalizeWord(word);
    if (link) return link;
  }
  return null;
}

/** True when the input normalises to a Meet link. */
export function isValidMeetLink(raw: string | null | undefined): boolean {
  return normalizeMeetLink(raw) !== null;
}
