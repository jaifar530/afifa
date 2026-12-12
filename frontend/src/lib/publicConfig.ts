// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useState } from "react";
import { getApiBaseUrl } from "./api";

export interface PublicConfig {
  google_client_id: string | null;
  /** "all": every role may sign in with a password; "staff_only": admins only. */
  password_login: "all" | "staff_only";
  /** Whether e-mail and password sign-up is open. */
  password_registration: boolean;
}

const FALLBACK: PublicConfig = {
  google_client_id: null,
  password_login: "staff_only",
  password_registration: false,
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
          password_login?: string;
          password_registration?: boolean;
        };
        return {
          google_client_id: data.google_client_id?.trim() || null,
          password_login: data.password_login === "all" ? "all" : "staff_only",
          password_registration: data.password_registration === true,
        } satisfies PublicConfig;
      })
      .catch(() => FALLBACK);
  }
  return cached;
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
