// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020: site settings an admin can switch (`GET/PUT /api/admin/settings`).
// AF-026: plus the support contact (switch, WhatsApp number, e-mail).

import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { adminKeys, googleKeys, supportKeys } from "../lib/queryKeys";
import { clearPublicConfigCache } from "../lib/publicConfig";
import { useApiMutation } from "../lib/useApiMutation";

export interface AdminSettings {
  /** Off by default: the profile forms fix the gender to female and the API refuses male. */
  male_registration_open: boolean;
  /**
   * AF-024: students prove a university e-mail at sign-up when their
   * institution has e-mail domains. On by default; older servers omit it.
   */
  university_email_check?: boolean;
  /** AF-026: show the support button and the contact values to visitors. */
  support_enabled: boolean;
  /** AF-026: digits with the country code (`wa.me` format); "" when not set. */
  support_whatsapp: string;
  /** AF-026: "" when not set. */
  support_email: string;
  /** AF-030: sessions may be held on Google Meet with a pasted link (default on). Older servers omit it. */
  meet_delivery_enabled?: boolean;
  // AF-035 (contract 1.2): Google switches, super admin only. Older servers omit them.
  meet_auto_mode?: GoogleMode;
  calendar_sync_mode?: GoogleMode;
  google_verified?: boolean;
  google_cap_guard_lifted?: boolean;
  meet_rest_access?: MeetRestAccess;
  meet_attendance_enabled?: boolean;
  /** 0 = never, 0..720. */
  meet_attendance_auto_close_hours?: number;
  meet_self_confirm_absent?: boolean;
  // AF-036: the two reminder stages.
  reminder_a_enabled?: boolean;
  /** 60..1440. */
  reminder_a_minutes?: number;
  reminder_b_enabled?: boolean;
  /** 5..60. */
  reminder_b_minutes?: number;
  /** AF-036: read only, the e-mails sent this month and the monthly budget. */
  email_month?: { sent: number; budget: number };
}

/** AF-035: who a Google feature is offered to. */
export type GoogleMode = "off" | "testers" | "on";
export const GOOGLE_MODES: readonly GoogleMode[] = ["off", "testers", "on"];

/** AF-035 (D1): the access type of a Google-made room between حلقات. */
export type MeetRestAccess = "TRUSTED" | "RESTRICTED" | "none";
export const MEET_REST_ACCESS: readonly MeetRestAccess[] = ["TRUSTED", "RESTRICTED", "none"];

/** The server's ranges (contract 1.2): out of range is 400 `invalid_setting`. */
export const SETTING_RANGES = {
  meet_attendance_auto_close_hours: [0, 720],
  reminder_a_minutes: [60, 1440],
  reminder_b_minutes: [5, 60],
} as const;

/** A whole number inside the server's range, else null. */
export function parseRangedInt(raw: string, key: keyof typeof SETTING_RANGES): number | null {
  const text = raw.trim();
  if (!/^\d+$/.test(text)) return null;
  const n = Number(text);
  const [min, max] = SETTING_RANGES[key];
  return n >= min && n <= max ? n : null;
}

export function useAdminSettings() {
  return useQuery({
    queryKey: adminKeys.settings(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<AdminSettings>("admin/settings", { signal });
      return data;
    },
  });
}

export function useUpdateAdminSettings(
  onSuccess?: (settings: AdminSettings) => void,
  onError?: (message: string, code?: string) => void,
) {
  return useApiMutation<AdminSettings, Partial<AdminSettings>>({
    mutationFn: async (input) => {
      const { data } = await api.put<AdminSettings>("admin/settings", input);
      return data;
    },
    invalidates: [adminKeys.settings(), supportKeys.contact(), googleKeys.publicConfig()],
    onSuccess: (settings) => {
      // `/api/config` reports the switch: read it again on the next form.
      clearPublicConfigCache();
      onSuccess?.(settings);
    },
    // AF-026: the API refuses a bad number or address with `{"error": "invalid_whatsapp" | "invalid_email"}`.
    onError: (message, error) => onError?.(message, apiErrorCode(error)),
  });
}

function apiErrorCode(error: unknown): string | undefined {
  const data = (error as { response?: { data?: { error?: unknown; code?: unknown } } } | null)?.response?.data;
  // AF-035: `invalid_setting` may come as `code`.
  if (typeof data?.code === "string") return data.code;
  return typeof data?.error === "string" ? data.error : undefined;
}
