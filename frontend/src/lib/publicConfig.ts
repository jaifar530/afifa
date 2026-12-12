// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useState } from "react";
import { getApiBaseUrl } from "./api";

export interface PublicConfig {
  google_client_id: string | null;
  /** AF-009: Google Calendar sync is configured and on. */
  google_calendar_enabled?: boolean;
  /** AF-009: Google Meet can be chosen as a venue. */
  google_meet_enabled?: boolean;
  /** "all": every role may sign in with a password; "staff_only": admins only. */
  password_login: "all" | "staff_only";
  /** Whether e-mail and password sign-up is open. */
  password_registration: boolean;
  /** AF-020: admin switch; when off the profile forms fix the gender to female. */
  male_registration_open: boolean;
  /** AF-019: whether someone may sign up as a teacher herself (off by default). */
  teacher_signup: boolean;
}

const FALLBACK: PublicConfig = {
  google_client_id: null,
  password_login: "staff_only",
  password_registration: false,
  male_registration_open: false,
  teacher_signup: false,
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
          password_login?: string;
          password_registration?: boolean;
          male_registration_open?: boolean;
          teacher_signup?: boolean;
        };
        return {
          google_client_id: data.google_client_id?.trim() || null,
          google_calendar_enabled: data.google_calendar_enabled === true,
          google_meet_enabled: data.google_meet_enabled === true,
          password_login: data.password_login === "all" ? "all" : "staff_only",
          password_registration: data.password_registration === true,
          male_registration_open: data.male_registration_open === true,
          teacher_signup: data.teacher_signup === true,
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
 * May this role use a password? Admins always may; other roles only when the
 * backend allows password sign-in for every role (local development).
 */
export function passwordLoginAllowed(config: PublicConfig | null, role: string | undefined): boolean {
  if (role === "admin") return true;
  return config?.password_login === "all";
}
