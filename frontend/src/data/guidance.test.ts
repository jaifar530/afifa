// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan D20): the last facts are kept per user as a placeholder.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { emptyFacts } from "../test/guidanceFixture";

const get = vi.fn();
vi.mock("../lib/api", () => ({ api: { get: (url: string, o: unknown) => get(url, o) } }));

import { fetchGuidance, readStoredGuidance, storeGuidance } from "./guidance";

/** In-memory `localStorage` (the test environment may not provide one). */
function memoryStorage(): Storage {
  const m = new Map<string, string>();
  return {
    get length() {
      return m.size;
    },
    clear: () => m.clear(),
    getItem: (k) => m.get(k) ?? null,
    key: (i) => [...m.keys()][i] ?? null,
    removeItem: (k) => void m.delete(k),
    setItem: (k, v) => void m.set(k, String(v)),
  };
}

describe("guidance facts store", () => {
  beforeEach(() => {
    vi.stubGlobal("localStorage", memoryStorage());
    get.mockReset();
  });

  it("writes a copy on success and reads it back for the same user only", async () => {
    const facts = emptyFacts("student", { help_videos: 4 });
    get.mockResolvedValue({ data: facts });
    const got = await fetchGuidance("u1");
    expect(get).toHaveBeenCalledWith("me/guidance", { signal: undefined });
    expect(got).toEqual(facts);
    expect(readStoredGuidance("u1")).toEqual(facts);
    expect(readStoredGuidance("u2")).toBeUndefined();
  });

  it("ignores a broken copy", () => {
    localStorage.setItem("afifa.guidance.v1.u1", "{not json");
    expect(readStoredGuidance("u1")).toBeUndefined();
    localStorage.setItem("afifa.guidance.v1.u1", JSON.stringify({ hello: 1 }));
    expect(readStoredGuidance("u1")).toBeUndefined();
    storeGuidance("u1", emptyFacts("admin"));
    expect(readStoredGuidance("u1")?.platform).not.toBeNull();
  });
});
