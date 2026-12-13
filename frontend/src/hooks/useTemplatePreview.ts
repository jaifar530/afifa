// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the builder's preview loop (plan section 5). Any change of the
// document waits for 250 ms of quiet, then posts it to the preview endpoint;
// a request still in flight is aborted when the next one starts, and the image
// is swapped only when an answer arrives (the old one stays until then).

import { useCallback, useEffect, useRef, useState } from "react";
import { fetchTemplatePreview, type PreviewRequest } from "../data/certificates";
import { isCancelled } from "../lib/certificateErrors";
import type { CertificateDoc, PreviewResponse } from "../lib/certificates";

export const PREVIEW_DEBOUNCE_MS = 250;
/** Previews render at this width (plan section 5); downloads use the full size. */
export const PREVIEW_WIDTH_PX = 1400;

export interface TemplatePreviewOptions {
  /** «اسم طويل»: swap in a name of the maximum length. */
  longName?: boolean;
  /** «طالبة حقيقية»: preview with this student's data. */
  sampleStudentId?: string | null;
  enabled?: boolean;
  delayMs?: number;
  /** For tests: the request function. */
  fetcher?: (body: PreviewRequest, signal: AbortSignal) => Promise<PreviewResponse>;
}

export interface TemplatePreviewState {
  /** `data:` URL of the last rendered PNG (kept while the next one loads). */
  imageSrc: string | null;
  result: PreviewResponse | null;
  /** The document the shown image was rendered from. */
  renderedDoc: CertificateDoc | null;
  loading: boolean;
  error: unknown;
  /** Render again now (no debounce). */
  refresh: () => void;
}

export function useTemplatePreview(doc: CertificateDoc | null, options: TemplatePreviewOptions = {}): TemplatePreviewState {
  const { longName = false, sampleStudentId = null, enabled = true, delayMs = PREVIEW_DEBOUNCE_MS } = options;
  const fetcher = options.fetcher ?? fetchTemplatePreview;
  const fetcherRef = useRef(fetcher);
  fetcherRef.current = fetcher;

  const [state, setState] = useState<Omit<TemplatePreviewState, "refresh">>({
    imageSrc: null,
    result: null,
    renderedDoc: null,
    loading: false,
    error: null,
  });
  const [nonce, setNonce] = useState(0);
  const controllerRef = useRef<AbortController | null>(null);
  const immediateRef = useRef(false);

  const refresh = useCallback(() => {
    immediateRef.current = true;
    setNonce((n) => n + 1);
  }, []);

  useEffect(() => {
    if (!enabled || !doc) return;
    const run = () => {
      controllerRef.current?.abort();
      const controller = new AbortController();
      controllerRef.current = controller;
      setState((s) => ({ ...s, loading: true }));
      const body: PreviewRequest = {
        doc,
        long_name: longName,
        width_px: PREVIEW_WIDTH_PX,
        ...(sampleStudentId ? { sample: { student_id: sampleStudentId } } : {}),
      };
      fetcherRef
        .current(body, controller.signal)
        .then((result) => {
          if (controller.signal.aborted) return;
          setState({
            imageSrc: result.png_base64 ? `data:image/png;base64,${result.png_base64}` : null,
            result,
            renderedDoc: doc,
            loading: false,
            error: null,
          });
        })
        .catch((error: unknown) => {
          if (controller.signal.aborted || isCancelled(error)) return;
          setState((s) => ({ ...s, loading: false, error }));
        });
    };
    const wait = immediateRef.current ? 0 : delayMs;
    immediateRef.current = false;
    const timer = window.setTimeout(run, wait);
    return () => window.clearTimeout(timer);
  }, [doc, longName, sampleStudentId, enabled, delayMs, nonce]);

  // Abort what is in flight when the builder closes.
  useEffect(() => () => controllerRef.current?.abort(), []);

  return { ...state, refresh };
}
