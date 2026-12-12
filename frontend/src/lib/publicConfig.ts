// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { getApiBaseUrl } from "./api";

export interface PublicConfig {
  google_client_id: string | null;
  /** AF-009: Google Calendar sync is configured and on. */
  google_calendar_enabled?: boolean;
  /** AF-009: Google Meet can be chosen as a venue. */
  google_meet_enabled?: boolean;
}

let cached: Promise<PublicConfig> | null = null;

/** Public backend config (`GET /api/config`). Cached for the session. */
export function loadPublicConfig(): Promise<PublicConfig> {
  if (!cached) {
    cached = fetch(`${getApiBaseUrl()}/config`)
      .then(async (res) => {
        if (!res.ok) {
          return { google_client_id: null };
        }
        const data = (await res.json()) as {
          google_client_id?: string | null;
          google_calendar_enabled?: boolean;
          google_meet_enabled?: boolean;
        };
        const id = data.google_client_id?.trim() || null;
        return {
          google_client_id: id,
          google_calendar_enabled: data.google_calendar_enabled === true,
          google_meet_enabled: data.google_meet_enabled === true,
        };
      })
      .catch(() => ({ google_client_id: null }));
  }
  return cached;
}
