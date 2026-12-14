// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 5 fix-up (browser pass): when the server drops an observer
// (her teacher moved away, her role changed) it closes her socket and refuses
// every reconnect at the HTTP upgrade. The browser cannot tell that refusal
// from a network failure, so the hook reports every attempt that closes before
// it opens (`onConnectFailed`) and keeps retrying; the page asks the server and
// stops the hook (`enabled: false`) once she may no longer listen.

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
  sent: string[] = [];
  url: string;

  constructor(url: string) {
    this.url = url;
    FakeWebSocket.instances.push(this);
  }

  send(data: string) {
    this.sent.push(data);
  }

  close() {
    if (this.readyState === FakeWebSocket.CLOSED) return;
    this.readyState = FakeWebSocket.CLOSED;
    this.onclose?.();
  }

  /** The server accepted the upgrade. */
  accept() {
    this.readyState = FakeWebSocket.OPEN;
    this.onopen?.();
  }

  /** The server refused the upgrade (or the network is down): error, then close, never open. */
  refuse() {
    this.onerror?.();
    this.readyState = FakeWebSocket.CLOSED;
    this.onclose?.();
  }

  /** The server closed an open socket. */
  serverClose() {
    this.readyState = FakeWebSocket.CLOSED;
    this.onclose?.();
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

describe("useSessionWebSocket: refused reconnects (AF-019 phase 5 fix-up)", () => {
  it("reports a reconnect that closes before it opens, and keeps retrying", () => {
    const onConnectFailed = vi.fn();
    const { result } = renderHook(() =>
      useSessionWebSocket({ sessionId: "s-1", token: "tok", onConnectFailed }),
    );

    act(() => last().accept());
    expect(result.current.status).toBe("connected");

    // The server drops her: an open socket closing is not a refusal.
    act(() => last().serverClose());
    expect(result.current.status).toBe("reconnecting");
    expect(onConnectFailed).not.toHaveBeenCalled();

    // First retry after 1 s: refused at the upgrade.
    act(() => vi.advanceTimersByTime(1000));
    expect(FakeWebSocket.instances).toHaveLength(2);
    act(() => last().refuse());
    expect(onConnectFailed).toHaveBeenCalledTimes(1);
    expect(result.current.status).toBe("reconnecting");

    // Still retrying (a network blip must recover on its own).
    act(() => vi.advanceTimersByTime(2000));
    expect(FakeWebSocket.instances).toHaveLength(3);
    act(() => last().accept());
    expect(result.current.status).toBe("connected");
    expect(onConnectFailed).toHaveBeenCalledTimes(1);
  });

  it("stops retrying once the page turns it off", () => {
    const onConnectFailed = vi.fn();
    const { result, rerender } = renderHook(
      ({ enabled }: { enabled: boolean }) =>
        useSessionWebSocket({ sessionId: "s-1", token: "tok", enabled, onConnectFailed }),
      { initialProps: { enabled: true } },
    );
    act(() => last().accept());
    act(() => last().serverClose());
    act(() => vi.advanceTimersByTime(1000));
    act(() => last().refuse());
    expect(onConnectFailed).toHaveBeenCalledTimes(1);
    const sockets = FakeWebSocket.instances.length;

    rerender({ enabled: false });
    act(() => vi.advanceTimersByTime(120_000));
    expect(FakeWebSocket.instances).toHaveLength(sockets);
    expect(result.current.status).toBe("disconnected");
  });
});
