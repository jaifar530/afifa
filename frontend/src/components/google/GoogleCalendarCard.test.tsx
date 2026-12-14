// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-035 (plan 5.4, 5.6): the profile's «ربط Google» card with both permissions.

import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../i18n";

const get = vi.fn();
const post = vi.fn();
const del = vi.fn();
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: (url: string, body: unknown) => post(url, body),
    delete: (url: string) => del(url),
  },
  userFacingApiError: () => "generic error",
}));
const requestMeetCode = vi.fn();
const requestCalendarCode = vi.fn();
vi.mock("../../lib/googleAuth", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/googleAuth")>()),
  requestMeetCode: (hint?: string) => requestMeetCode(hint),
  requestCalendarCode: (hint?: string) => requestCalendarCode(hint),
  preloadCalendarPopup: () => undefined,
}));

import { GoogleCalendarCard } from "./GoogleCalendarCard";
import { CalendarCodeError } from "../../lib/googleAuth";

function status(over: Record<string, unknown> = {}) {
  return {
    connected: false,
    google_email: null,
    calendar: false,
    meet: false,
    meet_offered: true,
    calendar_offered: true,
    google_verified: false,
    meet_paused: false,
    ...over,
  };
}

let statusData: Record<string, unknown> | null = status();

function renderCard() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <GoogleCalendarCard email="amal@example.com" />
    </QueryClientProvider>,
  );
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  statusData = status();
  get.mockReset();
  post.mockReset();
  del.mockReset();
  requestMeetCode.mockReset();
  requestCalendarCode.mockReset();
  get.mockImplementation((url: string) => {
    if (url === "google/status") return Promise.resolve({ data: statusData });
    if (url === "google/calendar/status")
      return Promise.resolve({
        data: { enabled: true, meet_enabled: false, connected: true, status: "active", google_email: "a@example.com", connected_at: null, last_sync_at: null, last_error: null, paused_until: null, pending_jobs: 0, failed_jobs: 0 },
      });
    return Promise.reject(new Error(url));
  });
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("profile «ربط Google» (AF-035)", () => {
  it("shows both permissions with a connect button each when offered", async () => {
    renderCard();
    expect(await screen.findByTestId("google-permission-calendar-state")).toHaveTextContent("غير ممنوح");
    expect(screen.getByTestId("google-permission-meet-state")).toHaveTextContent("غير ممنوح");
    expect(screen.getByTestId("google-connect-calendar")).toBeInTheDocument();
    expect(screen.getByTestId("google-connect-meet")).toBeInTheDocument();
    expect(screen.queryByTestId("google-disconnect")).toBeNull();
  });

  it("each button follows its own *_offered", async () => {
    statusData = status({ calendar_offered: false });
    renderCard();
    await screen.findByTestId("google-connect-meet");
    expect(screen.queryByTestId("google-connect-calendar")).toBeNull();
  });

  it("nothing offered and not connected: no card", async () => {
    statusData = status({ calendar_offered: false, meet_offered: false });
    const { container } = renderCard();
    await waitFor(() => expect(get).toHaveBeenCalledWith("google/status"));
    expect(container.innerHTML).toBe("");
  });

  it("paused by the guard: the paused line instead of the Meet button", async () => {
    statusData = status({ meet_paused: true });
    renderCard();
    expect(await screen.findByTestId("google-meet-paused")).toHaveTextContent("متوقف مؤقتًا");
    expect(screen.queryByTestId("google-connect-meet")).toBeNull();
  });

  it("connect Meet: explanation, warning while unverified, Meet popup, connect with purpose meet", async () => {
    requestMeetCode.mockResolvedValue("c-1");
    post.mockResolvedValue({ data: status({ connected: true, meet: true, google_email: "amal@example.com" }) });
    renderCard();
    fireEvent.click(await screen.findByTestId("google-connect-meet"));
    fireEvent.click(await screen.findByTestId("meet-explain-continue"));
    expect(await screen.findByTestId("meet-unverified")).toBeInTheDocument();
    // No row B on the profile: no «أفضّل لصق رابطي الآن».
    expect(screen.queryByTestId("meet-prefer-paste")).toBeNull();
    fireEvent.click(screen.getByTestId("meet-unverified-continue"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("google/connect", { code: "c-1", purpose: "meet" }));
    expect(requestMeetCode).toHaveBeenCalledWith("amal@example.com");
    expect(await screen.findByText("رُبط Google Meet.")).toBeInTheDocument();
  });

  it("Meet popup closed: the denied line, nothing posted", async () => {
    statusData = status({ google_verified: true });
    requestMeetCode.mockRejectedValue(new CalendarCodeError("closed"));
    renderCard();
    fireEvent.click(await screen.findByTestId("google-connect-meet"));
    fireEvent.click(await screen.findByTestId("meet-explain-continue"));
    expect(await screen.findByText(i18n.t("meetLink.denied"))).toBeInTheDocument();
    expect(post).not.toHaveBeenCalled();
  });

  it("connect Calendar asks for the calendar purpose", async () => {
    requestCalendarCode.mockResolvedValue("c-2");
    post.mockResolvedValue({ data: status({ connected: true, calendar: true }) });
    renderCard();
    fireEvent.click(await screen.findByTestId("google-connect-calendar"));
    fireEvent.click(await screen.findByTestId("google-calendar-continue"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("google/connect", { code: "c-2", purpose: "calendar" }));
  });

  it("disconnect: the dialog says it covers both and what happens to her rooms; DELETE /api/google", async () => {
    statusData = status({ connected: true, calendar: true, meet: true, google_email: "amal@example.com" });
    del.mockResolvedValue({ data: {} });
    renderCard();
    expect(await screen.findByTestId("google-connected-as")).toHaveTextContent("amal@example.com");
    fireEvent.click(screen.getByTestId("google-disconnect"));
    const dialog = await screen.findByTestId("google-disconnect-dialog");
    expect(dialog).toHaveTextContent("قطع الربط يشمل التقويم و Google Meet معًا.");
    expect(dialog).toHaveTextContent("ستبقى غرف Meet في حسابكِ لكن عفيفة لن تفتحها عند بدء الحلقة");
    fireEvent.click(screen.getByTestId("google-disconnect-confirm"));
    await waitFor(() => expect(del).toHaveBeenCalledWith("google"));
  });

  it("a dead connection: the banner and «أعيدي الربط» through the Meet permission", async () => {
    statusData = status({ connected: true, meet: true, calendar: false, google_verified: true });
    get.mockImplementation((url: string) => {
      if (url === "google/status") return Promise.resolve({ data: statusData });
      return Promise.resolve({
        data: { enabled: false, meet_enabled: true, connected: false, status: "error", google_email: "a@example.com", connected_at: null, last_sync_at: null, last_error: "invalid_grant", paused_until: null, pending_jobs: 0, failed_jobs: 0 },
      });
    });
    requestMeetCode.mockResolvedValue("c-3");
    post.mockResolvedValue({ data: status({ connected: true, meet: true, google_verified: true }) });
    renderCard();
    expect(await screen.findByTestId("google-connection-error")).toHaveTextContent("انقطع الربط مع Google");
    fireEvent.click(screen.getByTestId("google-reconnect"));
    fireEvent.click(await screen.findByTestId("meet-explain-continue"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("google/connect", { code: "c-3", purpose: "meet" }));
  });

  it("a working connection: no reconnect banner", async () => {
    statusData = status({ connected: true, calendar: true, meet: true });
    renderCard();
    await screen.findByTestId("google-connected-as");
    await waitFor(() => expect(get).toHaveBeenCalledWith("google/calendar/status"));
    expect(screen.queryByTestId("google-connection-error")).toBeNull();
  });

  it("an older server without /api/google/status keeps AF-009's calendar card", async () => {
    get.mockImplementation((url: string) => {
      if (url === "google/status") return Promise.reject({ response: { status: 404 } });
      return Promise.resolve({
        data: { enabled: true, meet_enabled: false, connected: false, status: null, google_email: null, connected_at: null, last_sync_at: null, last_error: null, paused_until: null, pending_jobs: 0, failed_jobs: 0 },
      });
    });
    renderCard();
    expect(await screen.findByText(i18n.t("googleCalendar.title"))).toBeInTheDocument();
    expect(screen.queryByTestId("google-permissions")).toBeNull();
  });
});
