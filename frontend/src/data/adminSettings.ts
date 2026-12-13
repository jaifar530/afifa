// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020: site settings an admin can switch (`GET/PUT /api/admin/settings`).

import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { adminKeys } from "../lib/queryKeys";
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
  onError?: (message: string) => void,
) {
  return useApiMutation<AdminSettings, Partial<AdminSettings>>({
    mutationFn: async (input) => {
      const { data } = await api.put<AdminSettings>("admin/settings", input);
      return data;
    },
    invalidates: [adminKeys.settings()],
    onSuccess: (settings) => {
      // `/api/config` reports the switch: read it again on the next form.
      clearPublicConfigCache();
      onSuccess?.(settings);
    },
    onError: (message) => onError?.(message),
  });
}
