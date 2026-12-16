// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: the admin's role switches (`GET/PUT /api/admin/role-settings`).

import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { adminKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";

/**
 * The switches, in the server's order. `supervisor_manage` (phase 5): her
 * organising of her teachers' halaqat.
 */
export const ROLE_SWITCH_KEYS = [
  "teacher_create_rooms",
  "teacher_public_rooms",
  "teacher_invite_students",
  "teacher_manage_enrollments",
  "teacher_manage_sessions",
  "teacher_archive_rooms",
  "supervisor_manage",
  // AF-024: a whole-series time change by request (off; used later) and
  // the place of a حضوري حلقة (on).
  "teacher_change_series_time",
  "teacher_change_place",
  // AF-024 phase D: a مشرفة takes and changes her teachers' attendance (on).
  "supervisor_edit_attendance",
  // AF-047: who issues certificates. مشرفات الأميرات (on): issue and hand
  // over in their scope; الأميرات (off): prepare from opened templates only.
  "supervisor_issue_certificates",
  "teacher_issue_certificates",
] as const;

export type RoleSwitchKey = (typeof ROLE_SWITCH_KEYS)[number];

export interface RoleSwitchState {
  key: RoleSwitchKey;
  enabled: boolean;
  default: boolean;
  /** The role it narrows: "teacher", or "supervisor" (no supervisors yet). */
  applies_to: string;
  updated_at: string | null;
}

export interface RoleSettingsResponse {
  switches: RoleSwitchState[];
}

export function useRoleSettings(enabled = true) {
  return useQuery({
    queryKey: adminKeys.roleSettings(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<RoleSettingsResponse>("admin/role-settings", { signal });
      return data;
    },
    enabled,
  });
}

export function useUpdateRoleSetting(
  onSuccess?: (settings: RoleSettingsResponse) => void,
  onError?: (message: string) => void,
) {
  return useApiMutation<RoleSettingsResponse, { key: RoleSwitchKey; enabled: boolean }>({
    mutationFn: async (input) => {
      const { data } = await api.put<RoleSettingsResponse>("admin/role-settings", input);
      return data;
    },
    invalidates: [adminKeys.roleSettings(), adminKeys.auditLogAll()],
    onSuccess: (settings) => onSuccess?.(settings),
    onError: (message) => onError?.(message),
  });
}
