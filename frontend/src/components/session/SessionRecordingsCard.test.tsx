// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-007: «التسجيلات» on the session page, as a manager and as a viewer.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { RecordingView } from "@/data/recordings";

let rows: RecordingView[] = [];
let linkCount = 0;
const get = vi.fn(async (url: string, opts?: { params?: { download?: number } }) => {
  if (url.endsWith("/recordings")) return { data: rows };
  if (url.endsWith("/link")) {
    linkCount += 1;
    const dl = opts?.params?.download ? "&download" : "";
    return {
      data: {
        url: `http://files.test/afifa-recordings/r.mp4?n=${linkCount}${dl}`,
        expires_at: new Date(Date.now() + 600_000).toISOString(),
      },
    };
  }
  throw new Error(`unexpected GET ${url}`);
});
const patch = vi.fn(async (url: string, body: { keep: boolean }) => ({
  data: { ...rows[0], id: url.split("/").pop() ?? "", keep: body.keep },
}));
const del = vi.fn(async (url: string) => ({ data: { deleted: url } }));
vi.mock("@/lib/api", () => ({
  api: {
    get: (url: string, opts?: { params?: { download?: number } }) => get(url, opts),
    patch: (url: string, body: { keep: boolean }) => patch(url, body),
    delete: (url: string) => del(url),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, string>) => (opts ? `${key} ${JSON.stringify(opts)}` : key),
    i18n: { language: "en" },
  }),
}));

import { SessionRecordingsCard } from "./SessionRecordingsCard";

function recording(over: Partial<RecordingView> = {}): RecordingView {
  return {
    id: "rec-1",
    status: "ready",
    mode: "video",
    started_at: "2026-12-13T10:00:00Z",
    ended_at: "2026-12-13T10:45:00Z",
    duration_ms: 45 * 60_000,
    bytes: 300 * 1024 * 1024,
    keep: false,
    delete_after: "2027-03-13T10:00:00Z",
    started_by_name: "Teacher A",
    can_manage: false,
    ...over,
  };
}

function renderCard(showWhenEmpty = false) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <SessionRecordingsCard sessionId="s1" showWhenEmpty={showWhenEmpty} />
    </QueryClientProvider>,
  );
}

describe("SessionRecordingsCard", () => {
  beforeEach(() => {
    rows = [];
    linkCount = 0;
    get.mockClear();
    patch.mockClear();
    del.mockClear();
  });

  it("viewer: plays, but no download, keep or delete", async () => {
    rows = [recording({ can_manage: false })];
    renderCard();
    const item = await screen.findByTestId("recording-item");
    expect(within(item).getByText("recording.play")).toBeInTheDocument();
    expect(within(item).queryByTestId("recording-download")).toBeNull();
    expect(within(item).queryByTestId("recording-keep")).toBeNull();
    expect(within(item).queryByTestId("recording-delete")).toBeNull();
    expect(within(item).getByTestId("recording-retention")).toHaveTextContent("recording.deleteAfter");
    expect(item).toHaveTextContent("45:00");
    expect(item).toHaveTextContent("300 MB");
    expect(item).toHaveTextContent('recording.by {"name":"Teacher A"}');
  });

  it("plays through a fresh link and fetches a new one when the link fails", async () => {
    rows = [recording()];
    const { container } = renderCard();
    fireEvent.click(await screen.findByText("recording.play"));
    await waitFor(() => expect(container.querySelector("video")).not.toBeNull());
    const video = container.querySelector("video")!;
    expect(video).toHaveAttribute("src", "http://files.test/afifa-recordings/r.mp4?n=1");
    expect(video).toHaveAttribute("controls");
    expect(video).toHaveAttribute("playsinline");
    expect(get).toHaveBeenCalledWith("recordings/rec-1/link", { params: undefined });
    // The link expired or failed: a new one is asked for.
    fireEvent.error(video);
    await waitFor(() => expect(container.querySelector("video")).toHaveAttribute("src", expect.stringContaining("n=2")));
    fireEvent.click(screen.getByText("recording.hide"));
    expect(container.querySelector("video")).toBeNull();
  });

  it("manager: download, keep and delete with confirmation", async () => {
    rows = [recording({ can_manage: true })];
    const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    renderCard();
    const item = await screen.findByTestId("recording-item");

    fireEvent.click(within(item).getByTestId("recording-download"));
    await waitFor(() => expect(click).toHaveBeenCalled());
    expect(get).toHaveBeenCalledWith("recordings/rec-1/link", { params: { download: 1 } });
    click.mockRestore();

    const keep = within(item).getByTestId("recording-keep");
    expect(keep).toHaveAttribute("aria-checked", "false");
    fireEvent.click(keep);
    await waitFor(() => expect(patch).toHaveBeenCalledWith("recordings/rec-1", { keep: true }));

    fireEvent.click(within(item).getByTestId("recording-delete"));
    expect(del).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByTestId("recording-delete-confirm"));
    await waitFor(() => expect(del).toHaveBeenCalledWith("recordings/rec-1"));
  });

  it("manager: a kept recording says it is not deleted automatically", async () => {
    rows = [recording({ can_manage: true, keep: true, delete_after: null })];
    renderCard();
    expect(await screen.findByTestId("recording-retention")).toHaveTextContent("recording.kept");
    expect(screen.getByTestId("recording-keep")).toHaveAttribute("aria-checked", "true");
  });

  it("manager: a running recording shows its status and cannot be deleted or played", async () => {
    rows = [recording({ can_manage: true, status: "active", duration_ms: null, bytes: 0 })];
    renderCard();
    const item = await screen.findByTestId("recording-item");
    expect(within(item).getByTestId("recording-status")).toHaveTextContent("recording.status.active");
    expect(within(item).queryByText("recording.play")).toBeNull();
    expect(within(item).queryByTestId("recording-delete")).toBeNull();
  });

  it("is hidden without recordings for viewers, and shows an empty state for managers", async () => {
    const { container, unmount } = renderCard(false);
    await waitFor(() => expect(get).toHaveBeenCalled());
    expect(container).toBeEmptyDOMElement();
    unmount();
    renderCard(true);
    expect(await screen.findByText("recording.empty")).toBeInTheDocument();
    expect(screen.getByText("recording.title")).toBeInTheDocument();
  });

  it("is hidden when the server says no access (404)", async () => {
    const err = Object.assign(new Error("nf"), { isAxiosError: true, response: { status: 404, data: { error: "not_found" } } });
    get.mockImplementationOnce(async () => {
      throw err;
    });
    const { container } = renderCard(true);
    await waitFor(() => expect(get).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 20));
    expect(container).toBeEmptyDOMElement();
  });
});
