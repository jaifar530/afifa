// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * True for a Google Meet address: `https://meet.google.com/<path>` (scheme
 * https, host exactly meet.google.com, no user or port). The backend stores
 * only such links; this check keeps the join button from opening anything
 * else if one ever slips through.
 */
export function isMeetUrl(raw: string | null | undefined): raw is string {
  if (!raw) return false;
  let url: URL;
  try {
    url = new URL(raw.trim());
  } catch {
    return false;
  }
  return (
    url.protocol === "https:" &&
    url.hostname === "meet.google.com" &&
    url.port === "" &&
    url.username === "" &&
    url.password === "" &&
    url.pathname.replace(/\//g, "").length > 0
  );
}
