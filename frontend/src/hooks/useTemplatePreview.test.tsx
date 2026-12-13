// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the builder's preview waits for 250 ms of quiet, aborts the earlier
// request when a newer one starts, and swaps the image when the answer comes.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { useTemplatePreview, PREVIEW_DEBOUNCE_MS } from "./useTemplatePreview";
import { emptyDoc, type CertificateDoc, type PreviewResponse } from "../lib/certificates";
import type { PreviewRequest } from "../data/certificates";

vi.mock("../data/certificates", () => ({ fetchTemplatePreview: vi.fn() }));

type Call = { body: PreviewRequest; signal: AbortSignal; resolve: (r: PreviewResponse) => void };

function answer(tag: string): PreviewResponse {
  return { png_base64: tag, width_px: 1400, height_px: 990, boxes: [], errors: [] };
}

function docWith(color: string): CertificateDoc {
  const d = emptyDoc();
  return { ...d, page: { ...d.page, background_color: color } };
}

describe("useTemplatePreview", () => {
  let calls: Call[];
  let fetcher: (body: PreviewRequest, signal: AbortSignal) => Promise<PreviewResponse>;

  beforeEach(() => {
    vi.useFakeTimers();
    calls = [];
    fetcher = (body, signal) =>
      new Promise<PreviewResponse>((resolve) => {
        calls.push({ body, signal, resolve });
      });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("sends one request after 250 ms of quiet, with the last document", () => {
    const { rerender } = renderHook(({ doc }) => useTemplatePreview(doc, { fetcher }), {
      initialProps: { doc: docWith("#000001") },
    });
    act(() => vi.advanceTimersByTime(100));
    rerender({ doc: docWith("#000002") });
    act(() => vi.advanceTimersByTime(100));
    rerender({ doc: docWith("#000003") });
    act(() => vi.advanceTimersByTime(PREVIEW_DEBOUNCE_MS - 1));
    expect(calls).toHaveLength(0);
    act(() => vi.advanceTimersByTime(1));
    expect(calls).toHaveLength(1);
    expect(calls[0]!.body.doc.page.background_color).toBe("#000003");
    expect(calls[0]!.body).toMatchObject({ long_name: false, width_px: 1400 });
    expect(calls[0]!.body.sample).toBeUndefined();
  });

  it("aborts the earlier request and ignores its late answer", async () => {
    const first = docWith("#000001");
    const second = docWith("#000002");
    const { result, rerender } = renderHook(({ doc }) => useTemplatePreview(doc, { fetcher }), {
      initialProps: { doc: first },
    });
    act(() => vi.advanceTimersByTime(PREVIEW_DEBOUNCE_MS));
    expect(calls).toHaveLength(1);
    rerender({ doc: second });
    // Still in flight until the next request starts.
    expect(calls[0]!.signal.aborted).toBe(false);
    act(() => vi.advanceTimersByTime(PREVIEW_DEBOUNCE_MS));
    expect(calls).toHaveLength(2);
    expect(calls[0]!.signal.aborted).toBe(true);

    await act(async () => {
      calls[0]!.resolve(answer("OLD"));
      await Promise.resolve();
    });
    expect(result.current.imageSrc).toBeNull();

    await act(async () => {
      calls[1]!.resolve(answer("NEW"));
      await Promise.resolve();
    });
    expect(result.current.imageSrc).toBe("data:image/png;base64,NEW");
    expect(result.current.renderedDoc).toBe(second);
    expect(result.current.loading).toBe(false);
  });

  it("keeps the old image while the next one renders, and sends the sample options", async () => {
    const { result, rerender } = renderHook(
      ({ doc, longName, student }) => useTemplatePreview(doc, { fetcher, longName, sampleStudentId: student }),
      { initialProps: { doc: docWith("#000001"), longName: false, student: null as string | null } },
    );
    act(() => vi.advanceTimersByTime(PREVIEW_DEBOUNCE_MS));
    await act(async () => {
      calls[0]!.resolve(answer("A"));
      await Promise.resolve();
    });
    rerender({ doc: docWith("#000001"), longName: true, student: "s-9" });
    act(() => vi.advanceTimersByTime(PREVIEW_DEBOUNCE_MS));
    expect(result.current.imageSrc).toBe("data:image/png;base64,A");
    expect(result.current.loading).toBe(true);
    expect(calls[1]!.body).toMatchObject({ long_name: true, sample: { student_id: "s-9" } });
  });

  it("does nothing while disabled, and aborts on unmount", () => {
    const { rerender, unmount } = renderHook(({ enabled }) => useTemplatePreview(docWith("#1"), { fetcher, enabled }), {
      initialProps: { enabled: false },
    });
    act(() => vi.advanceTimersByTime(1000));
    expect(calls).toHaveLength(0);
    rerender({ enabled: true });
    act(() => vi.advanceTimersByTime(PREVIEW_DEBOUNCE_MS));
    expect(calls).toHaveLength(1);
    unmount();
    expect(calls[0]!.signal.aborted).toBe(true);
  });
});
