// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { MutationCache, QueryClient } from "@tanstack/react-query";
import { guidanceKeys } from "./queryKeys";

/**
 * App-wide TanStack Query client.
 *
 * Defaults are tuned for "mostly fresh, retry-on-network-error" behaviour:
 * - `staleTime`: 30s — most lists are fine to serve from cache for half a minute.
 * - `gcTime`: 5 min — keep dropped queries in cache briefly so back-navigation is instant.
 * - `retry`: only retry on network errors; do not retry 4xx responses.
 * - `refetchOnWindowFocus`: true — matches the existing `LiveSessionsContext` behaviour.
 *
 * AF-050: every successful change marks the guidance facts stale («ابدئي من
 * هنا» and the menu follow a completed step without a reload). Every write of
 * the website goes through `useMutation` (`useApiMutation`), so this one hook
 * covers them all.
 */
export const queryClient: QueryClient = new QueryClient({
  mutationCache: new MutationCache({
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: guidanceKeys.all });
    },
  }),
  defaultOptions: {
    queries: {
      staleTime: 30_000,
      gcTime: 5 * 60_000,
      retry: (failureCount, error) => {
        const status = (error as { response?: { status?: number } }).response?.status;
        // Don't retry client errors (auth, validation, 404). Retry network errors up to 2x.
        if (status && status >= 400 && status < 500) return false;
        return failureCount < 2;
      },
      refetchOnWindowFocus: true,
    },
    mutations: {
      retry: false,
    },
  },
});
