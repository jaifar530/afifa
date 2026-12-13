// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: autosave 2 s after the last change, with the version from the
// last answer; one PUT at a time; a 409 stops saving and says so.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { AxiosError, AxiosHeaders } from "axios";
import { useTemplateAutosave, AUTOSAVE_DELAY_MS } from "./useTemplateAutosave";
import { emptyDoc, type CertificateTemplate } from "../lib/certificates";
import type { SaveTemplateBody } from "../data/certificates";

vi.mock("../data/certificates", () => ({ saveTemplate: vi.fn() }));

const doc = emptyDoc();
const body = { name: "T", kind: "completion" as const, teachers_can_issue: false, doc };

function saved(version: number): CertificateTemplate {
  return { id: "tpl", name: "T", kind: "completion", status: "draft", teachers_can_issue: false, version, doc, created_at: "", updated_at: "" };
}

describe("useTemplateAutosave", () => {
  let calls: { body: SaveTemplateBody; resolve: (t: CertificateTemplate) => void; reject: (e: unknown) => void }[];
  const saver = (_id: string, b: SaveTemplateBody) =>
    new Promise<CertificateTemplate>((resolve, reject) => {
      calls.push({ body: b, resolve, reject });
    });

  beforeEach(() => {
    vi.useFakeTimers();
    calls = [];
  });
  afterEach(() => vi.useRealTimers());

  function setup() {
    return renderHook(
      ({ revision }) => useTemplateAutosave({ templateId: "tpl", body, revision, initialVersion: 4, saver }),
      { initialProps: { revision: 0 } },
    );
  }

  it("saves 2 s after the last change, with the version", async () => {
    const { result, rerender } = setup();
    rerender({ revision: 1 });
    expect(result.current.state).toBe("dirty");
    act(() => vi.advanceTimersByTime(1500));
    rerender({ revision: 2 });
    act(() => vi.advanceTimersByTime(AUTOSAVE_DELAY_MS - 1));
    expect(calls).toHaveLength(0);
    act(() => vi.advanceTimersByTime(1));
    expect(calls).toHaveLength(1);
    expect(calls[0]!.body.version).toBe(4);
    expect(result.current.state).toBe("saving");
    await act(async () => calls[0]!.resolve(saved(5)));
    expect(result.current.state).toBe("saved");
  });

  it("a change made while saving is saved again with the new version", async () => {
    const { result, rerender } = setup();
    rerender({ revision: 1 });
    act(() => vi.advanceTimersByTime(AUTOSAVE_DELAY_MS));
    expect(calls).toHaveLength(1);
    rerender({ revision: 2 });
    act(() => vi.advanceTimersByTime(AUTOSAVE_DELAY_MS));
    // Still one request in flight.
    expect(calls).toHaveLength(1);
    await act(async () => calls[0]!.resolve(saved(5)));
    expect(calls).toHaveLength(2);
    expect(calls[1]!.body.version).toBe(5);
    await act(async () => calls[1]!.resolve(saved(6)));
    expect(result.current.state).toBe("saved");
  });

  it("stops on 409 certificate_template_conflict", async () => {
    const { result, rerender } = setup();
    rerender({ revision: 1 });
    act(() => vi.advanceTimersByTime(AUTOSAVE_DELAY_MS));
    const conflict = new AxiosError("x", "ERR", undefined, undefined, {
      status: 409,
      statusText: "",
      headers: {},
      config: { headers: new AxiosHeaders() },
      data: { error: "certificate_template_conflict" },
    });
    await act(async () => calls[0]!.reject(conflict));
    expect(result.current.state).toBe("conflict");
    rerender({ revision: 2 });
    act(() => vi.advanceTimersByTime(AUTOSAVE_DELAY_MS * 2));
    expect(calls).toHaveLength(1);
    let ok = true;
    await act(async () => {
      ok = await result.current.flush();
    });
    expect(ok).toBe(false);
  });

  it("flush saves at once", async () => {
    const { result, rerender } = setup();
    rerender({ revision: 1 });
    let done: Promise<boolean> = Promise.resolve(false);
    act(() => {
      done = result.current.flush();
    });
    expect(calls).toHaveLength(1);
    await act(async () => calls[0]!.resolve(saved(5)));
    await expect(done).resolves.toBe(true);
  });
});
