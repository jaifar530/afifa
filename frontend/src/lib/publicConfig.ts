// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useState } from "react";
import { getApiBaseUrl } from "./api";

export interface PublicConfig {
  google_client_id: string | null;
  /** AF-009: Google Calendar sync is configured and on. */
  google_calendar_enabled?: boolean;
  /** AF-009: Google Meet can be chosen as a venue. AF-030: no longer read (stays false). */
  google_meet_enabled?: boolean;
  /** AF-030: admin switch: Google Meet may be chosen with a pasted link (default on). */
  meet_delivery_enabled?: boolean;
  /** "all": every role may sign in with a password; "staff_only": admins only. */
  password_login: "all" | "staff_only";
  /** Whether e-mail and password sign-up is open. */
  password_registration: boolean;
  /** AF-020: admin switch; when off the profile forms fix the gender to female. */
  male_registration_open: boolean;
  /** AF-007: live sessions can be recorded on this server. */
  recording_enabled?: boolean;
}

const FALLBACK: PublicConfig = {
  google_client_id: null,
  password_login: "staff_only",
  password_registration: false,
  male_registration_open: false,
};

let cached: Promise<PublicConfig> | null = null;

/** Public backend config (`GET /api/config`). Cached for the session. */
export function loadPublicConfig(): Promise<PublicConfig> {
  if (!cached) {
    cached = fetch(`${getApiBaseUrl()}/config`)
      .then(async (res) => {
        if (!res.ok) {
          return FALLBACK;
        }
        const data = (await res.json()) as {
          google_client_id?: string | null;
          google_calendar_enabled?: boolean;
          google_meet_enabled?: boolean;
          meet_delivery_enabled?: boolean;
          password_login?: string;
          password_registration?: boolean;
          male_registration_open?: boolean;
          recording_enabled?: boolean;
        };
        return {
          google_client_id: data.google_client_id?.trim() || null,
          google_calendar_enabled: data.google_calendar_enabled === true,
          google_meet_enabled: data.google_meet_enabled === true,
          // Default on: only an explicit `false` switches Meet off.
          meet_delivery_enabled: data.meet_delivery_enabled !== false,
          password_login: data.password_login === "all" ? "all" : "staff_only",
          password_registration: data.password_registration === true,
          male_registration_open: data.male_registration_open === true,
          recording_enabled: data.recording_enabled === true,
        } satisfies PublicConfig;
      })
      .catch(() => FALLBACK);
  }
  return cached;
}

/** Forget the cached config (after an admin changes a setting it reports). */
export function clearPublicConfigCache(): void {
  cached = null;
}

/** The public config once loaded (null while loading). */
export function usePublicConfig(): PublicConfig | null {
  const [config, setConfig] = useState<PublicConfig | null>(null);
  useEffect(() => {
    let cancelled = false;
    void loadPublicConfig().then((c) => {
      if (!cancelled) setConfig(c);
    });
    return () => {
      cancelled = true;
    };
  }, []);
  return config;
}

/**
 * May this role use a password? The super admin (`admin`) always may; other
 * roles, AF-031 platform staff included, only when the backend allows password
 * sign-in for every role (local development and demo stacks).
 */
export function passwordLoginAllowed(config: PublicConfig | null, role: string | undefined): boolean {
  if (role === "admin") return true;
  return config?.password_login === "all";
}

/**
 * AF-031: the profile's password section. By role list as above, and only for
 * an account that has a password: the backend refuses to add a first password
 * to any account without one (`403 password_not_set`, plan 3.3), whatever its
 * role, so the form would only ever be refused.
 */
export function passwordSectionShown(
  config: PublicConfig | null,
  user: { role: string; has_password: boolean } | null | undefined,
): boolean {
  if (!user) return false;
  if (!user.has_password) return false;
  return passwordLoginAllowed(config, user.role);
}
