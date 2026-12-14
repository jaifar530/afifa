// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 5 fix-up (browser pass): after a refused reconnect the live
// page asks the server (`GET /sessions/{id}`) whether she may still listen.
// 404/403, or `capabilities` without `live_observe`: she lost it, the page
// stops retrying and says so. A network error or a 5xx: keep retrying (a
// blip). Only an observer is checked; the admin keeps listening.

import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const get = vi.fn();
vi.mock("../lib/api", () => ({
  api: { get: (url: string) => get(url) },
}));

import { observeAccessFrom } from "../lib/observeAccess";
import { useObserveAccessCheck } from "./useObserveAccessCheck";

const live = (capabilities?: string[]) => ({
  id: "s-1",
  status: "in_progress",
  teacher_id: "t-1",
  ...(capabilities ? { capabilities } : {}),
});
const httpError = (status: number) => Object.assign(new Error(`HTTP ${status}`), { response: { status } });

beforeEach(() => {
  get.mockReset();
});

describe("observeAccessFrom", () => {
  it.each([
    ["404 (outside her scope)", { status: 404 }, "lost"],
    ["403 (no relation any more)", { status: 403 }, "lost"],
    ["no live_observe in capabilities", { status: 200, session: live(["enrollments_view"]) }, "lost"],
    ["live_observe in capabilities", { status: 200, session: live(["enrollments_view", "live_observe"]) }, "observes"],
    ["no capabilities (older server)", { status: 200, session: live() }, "observes"],
    ["the session ended meanwhile", { status: 200, session: { ...live(["live_observe"]), status: "completed" } }, "ended"],
    ["a server error", { status: 502 }, "unknown"],
    ["no answer (network)", { status: 0 }, "unknown"],
    ["401 (sign-in expired, handled elsewhere)", { status: 401 }, "unknown"],
  ] as const)("%s → %s", (_label, answer, expected) => {
    expect(observeAccessFrom(answer)).toBe(expected);
  });
});

describe("useObserveAccessCheck", () => {
  it("does not ask when she is not an observer (teacher, student)", async () => {
    const { result } = renderHook(() =>
      useObserveAccessCheck({ sessionId: "s-1", isObserving: () => false }),
    );
    act(() => result.current.check());
    await Promise.resolve();
    expect(get).not.toHaveBeenCalled();
    expect(result.current.lost).toBe(false);
  });

  it("a supervisor whose teacher moved away (404): lost", async () => {
    get.mockRejectedValue(httpError(404));
    const { result } = renderHook(() =>
      useObserveAccessCheck({ sessionId: "s-1", isObserving: () => true }),
    );
    act(() => result.current.check());
    await waitFor(() => expect(result.current.lost).toBe(true));
    expect(get).toHaveBeenCalledWith("/sessions/s-1");
  });

  it("the session answers without live_observe: lost", async () => {
    get.mockResolvedValue({ data: live(["enrollments_view"]) });
    const { result } = renderHook(() =>
      useObserveAccessCheck({ sessionId: "s-1", isObserving: () => true }),
    );
    act(() => result.current.check());
    await waitFor(() => expect(result.current.lost).toBe(true));
  });

  it("a network blip, then the admin still observes: never lost", async () => {
    get.mockRejectedValueOnce(new Error("Network Error"));
    get.mockResolvedValueOnce({ data: live(["session_run", "live_observe"]) });
    const { result } = renderHook(() =>
      useObserveAccessCheck({ sessionId: "s-1", isObserving: () => true }),
    );
    act(() => result.current.check());
    await waitFor(() => expect(get).toHaveBeenCalledTimes(1));
    await act(async () => {
      await Promise.resolve();
    });
    act(() => result.current.check());
    await waitFor(() => expect(get).toHaveBeenCalledTimes(2));
    await act(async () => {
      await Promise.resolve();
    });
    expect(result.current.lost).toBe(false);
  });

  it("asks once at a time", async () => {
    let resolve!: (v: unknown) => void;
    get.mockReturnValue(new Promise((r) => (resolve = r)));
    const { result } = renderHook(() =>
      useObserveAccessCheck({ sessionId: "s-1", isObserving: () => true }),
    );
    act(() => {
      result.current.check();
      result.current.check();
    });
    expect(get).toHaveBeenCalledTimes(1);
    await act(async () => {
      resolve({ data: live(["live_observe"]) });
    });
    expect(result.current.lost).toBe(false);
  });

  it("the session ended meanwhile: hands the fresh session to the page", async () => {
    const ended = { ...live(["live_observe"]), status: "completed" };
    get.mockResolvedValue({ data: ended });
    const onEnded = vi.fn();
    const { result } = renderHook(() =>
      useObserveAccessCheck({ sessionId: "s-1", isObserving: () => true, onEnded }),
    );
    act(() => result.current.check());
    await waitFor(() => expect(onEnded).toHaveBeenCalledWith(ended));
    expect(result.current.lost).toBe(false);
  });
});
