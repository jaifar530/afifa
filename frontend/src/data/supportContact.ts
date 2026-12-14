// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-026: the public support contact (`GET /api/support-contact`), set by an
// admin. Both values are null while the admin switch is off.

import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { supportKeys } from "../lib/queryKeys";

export interface SupportContact {
  /** Digits with the country code, ready for `https://wa.me/<number>`. */
  whatsapp: string | null;
  email: string | null;
}

export function useSupportContact() {
  return useQuery({
    queryKey: supportKeys.contact(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<SupportContact>("support-contact", { signal });
      return data;
    },
    staleTime: 5 * 60 * 1000,
    retry: false,
  });
}

export function whatsappHref(number: string): string {
  return `https://wa.me/${encodeURIComponent(number)}`;
}

export function mailtoHref(email: string): string {
  return `mailto:${email}`;
}
