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
  const data = (error as { response?: { data?: { error?: unknown } } } | null)?.response?.data;
  return typeof data?.error === "string" ? data.error : undefined;
}
