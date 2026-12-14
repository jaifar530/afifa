// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (contract 2.4): `venue-changed` reaches the page with the join code
// (never a Meet address); an `error` with `code: "venue_is_meet"` stops the
// socket for good (the page sends her to the join link).

import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useSessionWebSocket } from "./useSessionWebSocket";

class FakeWebSocket {
  static CONNECTING = 0;
  static OPEN = 1;
  static CLOSING = 2;
  static CLOSED = 3;
  static instances: FakeWebSocket[] = [];

  readyState = FakeWebSocket.CONNECTING;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((ev: { data: string }) => void) | null = null;
  url: string;

  constructor(url: string) {
    this.url = url;
    FakeWebSocket.instances.push(this);
  }

  send() {}

  close() {
    if (this.readyState === FakeWebSocket.CLOSED) return;
    this.readyState = FakeWebSocket.CLOSED;
    this.onclose?.();
  }

  accept() {
    this.readyState = FakeWebSocket.OPEN;
    this.onopen?.();
  }

  message(payload: unknown) {
    this.onmessage?.({ data: JSON.stringify(payload) });
  }
}

const last = () => FakeWebSocket.instances[FakeWebSocket.instances.length - 1]!;

beforeEach(() => {
  FakeWebSocket.instances = [];
  vi.useFakeTimers();
  vi.stubGlobal("WebSocket", FakeWebSocket);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("useSessionWebSocket: AF-030 venue messages", () => {
  it("passes venue-changed on with its join code", () => {
    const onVenueChanged = vi.fn();
    renderHook(() => useSessionWebSocket({ sessionId: "s-1", token: "tok", onVenueChanged }));
    act(() => last().accept());
    act(() => last().message({ type: "venue-changed", venue: "google_meet", join_code: "k7m2-p9xd" }));
    expect(onVenueChanged).toHaveBeenCalledWith("google_meet", "k7m2-p9xd");
    act(() => last().message({ type: "venue-changed", venue: "livekit", join_code: "k7m2-p9xd" }));
    expect(onVenueChanged).toHaveBeenLastCalledWith("livekit", "k7m2-p9xd");
    // Anything else is ignored.
    act(() => last().message({ type: "venue-changed", venue: "zoom" }));
    expect(onVenueChanged).toHaveBeenCalledTimes(2);
  });

  it("stops for good on venue_is_meet", () => {
    const onVenueIsMeet = vi.fn();
    const onError = vi.fn();
    const { result } = renderHook(() =>
      useSessionWebSocket({ sessionId: "s-1", token: "tok", onVenueIsMeet, onError }),
    );
    act(() => last().accept());
    act(() => last().message({ type: "error", message: "This session is on Google Meet", code: "venue_is_meet" }));
    expect(onVenueIsMeet).toHaveBeenCalledTimes(1);
    expect(result.current.status).toBe("disconnected");
    const count = FakeWebSocket.instances.length;
    act(() => {
      vi.advanceTimersByTime(60_000);
    });
    expect(FakeWebSocket.instances.length).toBe(count);
  });

  it("keeps other errors as before (no code)", () => {
    const onVenueIsMeet = vi.fn();
    const onError = vi.fn();
    renderHook(() => useSessionWebSocket({ sessionId: "s-1", token: "tok", onVenueIsMeet, onError }));
    act(() => last().accept());
    act(() => last().message({ type: "error", message: "Something else" }));
    expect(onError).toHaveBeenCalledWith("Something else");
    expect(onVenueIsMeet).not.toHaveBeenCalled();
  });
});
