// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the builder saves the draft 2 s after the last change (plan section
// 5) with the template's `version` (optimistic lock). One PUT at a time: the
// answer's `version` goes into the next save, and a change made while saving
// is saved again when the answer arrives. A 409 stops autosaving and says so.

import { useCallback, useEffect, useRef, useState } from "react";
import { saveTemplate, type SaveTemplateBody } from "../data/certificates";
import { apiErrorCode, apiErrorStatus } from "../lib/certificateErrors";
import type { CertificateTemplate } from "../lib/certificates";

export const AUTOSAVE_DELAY_MS = 2000;

export type SaveState = "saved" | "dirty" | "saving" | "error" | "conflict";

export interface AutosaveOptions {
  templateId: string | undefined;
  /** What a save sends, without `version`. */
  body: Omit<SaveTemplateBody, "version"> | null;
  /** Grows with every change; 0 right after loading (nothing to save). */
  revision: number;
  /** The loaded template's version. */
  initialVersion: number | null;
  delayMs?: number;
  onSaved?: (template: CertificateTemplate) => void;
  /** For tests. */
  saver?: (id: string, body: SaveTemplateBody) => Promise<CertificateTemplate>;
}

export function useTemplateAutosave({
  templateId,
  body,
  revision,
  initialVersion,
  delayMs = AUTOSAVE_DELAY_MS,
  onSaved,
  saver = saveTemplate,
}: AutosaveOptions) {
  const [state, setState] = useState<SaveState>("saved");
  const [error, setError] = useState<unknown>(null);
  const version = useRef<number | null>(initialVersion);
  const latestBody = useRef(body);
  const latestRevision = useRef(revision);
  const savedRevision = useRef(revision);
  const inFlight = useRef<Promise<boolean> | null>(null);
  const timer = useRef<number | null>(null);
  const stopped = useRef(false);
  const onSavedRef = useRef(onSaved);
  latestBody.current = body;
  latestRevision.current = revision;
  onSavedRef.current = onSaved;

  useEffect(() => {
    if (initialVersion !== null && version.current === null) version.current = initialVersion;
  }, [initialVersion]);

  // The save itself lives in a ref so it can call itself again (a change made
  // while a save was in flight) and always sees the latest props.
  const saveRef = useRef<() => Promise<boolean>>(async () => false);
  saveRef.current = async (): Promise<boolean> => {
    if (stopped.current || !templateId || !latestBody.current || version.current === null) return false;
    if (inFlight.current) {
      await inFlight.current;
      return saveRef.current();
    }
    if (savedRevision.current === latestRevision.current) return true;
    const sending = latestRevision.current;
    setState("saving");
    const request = (async () => {
      try {
        const saved = await saver(templateId, { ...latestBody.current!, version: version.current! });
        version.current = saved.version;
        savedRevision.current = sending;
        setError(null);
        onSavedRef.current?.(saved);
        return true;
      } catch (err) {
        setError(err);
        if (apiErrorCode(err) === "certificate_template_conflict" || apiErrorStatus(err) === 409) {
          stopped.current = true;
          setState("conflict");
        } else {
          setState("error");
        }
        return false;
      }
    })();
    inFlight.current = request;
    const ok = await request;
    inFlight.current = null;
    if (!ok) return false;
    if (savedRevision.current !== latestRevision.current) return saveRef.current();
    setState("saved");
    return true;
  };
  const save = useCallback(() => saveRef.current(), []);

  // Debounced save after each change.
  useEffect(() => {
    if (revision === savedRevision.current || stopped.current) return;
    setState((s) => (s === "saving" ? s : "dirty"));
    if (timer.current) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      timer.current = null;
      void save();
    }, delayMs);
    return () => {
      if (timer.current) window.clearTimeout(timer.current);
    };
  }, [revision, delayMs, save]);

  /** Save now (before publishing or the PDF preview). True when everything is saved. */
  const flush = useCallback(async (): Promise<boolean> => {
    if (timer.current) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
    if (stopped.current) return false;
    return save();
  }, [save]);

  /** After loading: start counting from this revision and version. */
  const reset = useCallback((rev: number, ver: number) => {
    savedRevision.current = rev;
    latestRevision.current = rev;
    version.current = ver;
    stopped.current = false;
    setState("saved");
    setError(null);
  }, []);

  return { state, error, flush, reset, retry: save };
}
