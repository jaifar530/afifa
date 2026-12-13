// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-023: universities, colleges and schools an admin manages.
// Public list: `GET /api/institutions` (enabled ones, `?include=<code>` adds a
// user's own stored one even when disabled). Admin: `/api/admin/institutions`.

import axios from "axios";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { institutionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";

export const INSTITUTION_KINDS = ["university", "college", "school"] as const;

export type InstitutionKind = (typeof INSTITUTION_KINDS)[number];

export interface Institution {
  code: string;
  name_ar: string;
  name_en: string | null;
  kind: InstitutionKind;
  enabled: boolean;
}

export interface AdminInstitution extends Institution {
  users_count: number;
  created_at: string;
  updated_at: string;
}

export interface NewInstitutionInput {
  name_ar: string;
  name_en?: string | null;
  kind: InstitutionKind;
  enabled?: boolean;
}

/** Only the keys present change; `name_en` null or "" clears it. */
export type InstitutionPatch = Partial<Pick<Institution, "name_ar" | "name_en" | "kind" | "enabled">>;

/** Arabic name in Arabic; English name in English and French (Arabic when it has none). */
export function institutionLabel(
  institution: Pick<Institution, "name_ar" | "name_en">,
  language: string | undefined,
): string {
  if ((language ?? "ar").toLowerCase().startsWith("ar")) return institution.name_ar;
  return institution.name_en?.trim() || institution.name_ar;
}

/** `institutions.kind.<kind>`: جامعة / كلية / مدرسة. */
export function kindLabelKey(kind: InstitutionKind): string {
  return `institutions.kind.${kind}`;
}

/** `institutions.group.<kind>`: جامعات / كليات / مدارس (select groups). */
export function kindGroupKey(kind: InstitutionKind): string {
  return `institutions.group.${kind}`;
}

/** Groups in display order (university, college, school), only non-empty ones. */
export function groupByKind<T extends Pick<Institution, "kind">>(
  list: readonly T[],
): { kind: InstitutionKind; items: T[] }[] {
  return INSTITUTION_KINDS.map((kind) => ({ kind, items: list.filter((i) => i.kind === kind) })).filter(
    (g) => g.items.length > 0,
  );
}

const ADMIN_ERROR_CODES = new Set([
  "invalid_name",
  "invalid_kind",
  "duplicate_institution",
  "institution_in_use",
  "last_enabled_institution",
]);

/**
 * The `institutions.errors.*` key for an admin API error (`{"error": code}`),
 * or null (then the generic API message applies).
 */
export function institutionErrorKey(err: unknown): string | null {
  if (!axios.isAxiosError(err)) return null;
  const code = (err.response?.data as { error?: unknown } | undefined)?.error;
  if (typeof code === "string" && ADMIN_ERROR_CODES.has(code)) return `institutions.errors.${code}`;
  if (err.response?.status === 404) return "institutions.errors.not_found";
  return null;
}

/** The public list; `include` adds the user's own stored code even when disabled. */
export function usePublicInstitutions(include?: string | null, enabled = true) {
  const code = include?.trim() || null;
  return useQuery({
    queryKey: institutionKeys.publicList(code),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Institution[]>("institutions", {
        signal,
        params: code ? { include: code } : undefined,
      });
      return Array.isArray(data) ? data : [];
    },
    enabled,
    staleTime: 60_000,
    // After a save the user's code (and so the key) can change: keep showing the last list.
    placeholderData: (previous) => previous,
  });
}

export function useAdminInstitutions() {
  return useQuery({
    queryKey: institutionKeys.admin(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<AdminInstitution[]>("admin/institutions", { signal });
      return Array.isArray(data) ? data : [];
    },
  });
}

type Callbacks<T> = {
  onSuccess?: (value: T) => void;
  /** `message`: the generic API message; `err`: for [`institutionErrorKey`]. */
  onError?: (message: string, err: unknown) => void;
};

export function useCreateInstitution({ onSuccess, onError }: Callbacks<AdminInstitution> = {}) {
  return useApiMutation<AdminInstitution, NewInstitutionInput>({
    mutationFn: async (input) => {
      const { data } = await api.post<AdminInstitution>("admin/institutions", input);
      return data;
    },
    invalidates: [institutionKeys.all],
    onSuccess: (row) => onSuccess?.(row),
    onError: (message, err) => onError?.(message, err),
  });
}

export function useUpdateInstitution({ onSuccess, onError }: Callbacks<AdminInstitution> = {}) {
  return useApiMutation<AdminInstitution, { code: string; patch: InstitutionPatch }>({
    mutationFn: async ({ code, patch }) => {
      const { data } = await api.put<AdminInstitution>(`admin/institutions/${encodeURIComponent(code)}`, patch);
      return data;
    },
    invalidates: [institutionKeys.all],
    onSuccess: (row) => onSuccess?.(row),
    onError: (message, err) => onError?.(message, err),
  });
}

export function useDeleteInstitution({ onSuccess, onError }: Callbacks<string> = {}) {
  return useApiMutation<string, string>({
    mutationFn: async (code) => {
      await api.delete(`admin/institutions/${encodeURIComponent(code)}`);
      return code;
    },
    invalidates: [institutionKeys.all],
    onSuccess: (code) => onSuccess?.(code),
    onError: (message, err) => onError?.(message, err),
  });
}
