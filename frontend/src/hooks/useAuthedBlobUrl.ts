// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: an image that needs the sign-in (a certificate thumbnail, an
// uploaded asset) is fetched with the bearer token as a blob and shown through
// an object URL, revoked when the image changes or the component goes away.

import { useEffect, useState } from "react";
import { fetchBlob } from "../data/certificates";
import { apiErrorStatus } from "../lib/certificateErrors";

export interface AuthedBlobUrl {
  src: string | null;
  loading: boolean;
  /** HTTP status of a failed load (403, 404, 410…), or 0 for a network error. */
  failedStatus: number | null;
}

export function useAuthedBlobUrl(path: string | null, params?: Record<string, string | number>): AuthedBlobUrl {
  const [state, setState] = useState<AuthedBlobUrl>({ src: null, loading: !!path, failedStatus: null });
  const paramsKey = params ? JSON.stringify(params) : "";

  useEffect(() => {
    if (!path) {
      setState({ src: null, loading: false, failedStatus: null });
      return;
    }
    const controller = new AbortController();
    let url: string | null = null;
    setState({ src: null, loading: true, failedStatus: null });
    fetchBlob(path, params, controller.signal)
      .then((blob) => {
        if (controller.signal.aborted) return;
        url = URL.createObjectURL(blob);
        setState({ src: url, loading: false, failedStatus: null });
      })
      .catch((err: unknown) => {
        if (controller.signal.aborted) return;
        setState({ src: null, loading: false, failedStatus: apiErrorStatus(err) ?? 0 });
      });
    return () => {
      controller.abort();
      if (url) URL.revokeObjectURL(url);
    };
  }, [path, paramsKey]);

  return state;
}
