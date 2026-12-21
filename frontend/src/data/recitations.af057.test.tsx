// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-057 (fault 2): the student Sheet asked `GET /recitations?from=limit:10`.
// The server reads `from` as a date, so every Sheet showed «بيانات غير صالحة»
// (400). The list now sends a real `limit` and never a non-date `from`.

import { describe, expect, it, vi, beforeEach } from "vitest";
import { renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";

const get = vi.fn();
vi.mock("../lib/api", () => ({ api: { get: (...args: unknown[]) => get(...args) } }));

import { useRecitationsList } from "./recitations";

function wrapper({ children }: { children: ReactNode }) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
}

describe("useRecitationsList limit (AF-057 fault 2)", () => {
  beforeEach(() => {
    get.mockReset();
    get.mockResolvedValue({ data: { items: [], total: 0, limit: 10, offset: 0 } });
  });

  it("sends limit as limit, not as from", async () => {
    renderHook(() => useRecitationsList({ student: "st1", session: "s1", limit: 10 }), { wrapper });
    await waitFor(() => expect(get).toHaveBeenCalledTimes(1));
    const params = (get.mock.calls[0]![1] as { params: Record<string, string> }).params;
    expect(params).toEqual({ student_id: "st1", session_id: "s1", limit: "10" });
    expect(params.from).toBeUndefined();
  });

  it("still sends a date from unchanged", async () => {
    renderHook(() => useRecitationsList({ room: "r1", from: "2026-12-01T00:00:00Z" }), { wrapper });
    await waitFor(() => expect(get).toHaveBeenCalledTimes(1));
    const params = (get.mock.calls[0]![1] as { params: Record<string, string> }).params;
    expect(params).toEqual({ room_id: "r1", from: "2026-12-01T00:00:00Z" });
  });
});
