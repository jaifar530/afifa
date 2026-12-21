// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-035 (plan 5.5): the two sources of the Meet link on «طريقة الحلقة».

import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../i18n";
import { useAuthStore } from "../../stores/authStore";
import { testUser } from "../../test/af031Users";

const get = vi.fn();
const put = vi.fn();
const post = vi.fn();
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    put: (url: string, body: unknown) => put(url, body),
    post: (url: string, body: unknown) => post(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("../../data/google", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../data/google")>()),
  useMeetDeliveryEnabled: () => true,
}));
const requestMeetCode = vi.fn();
vi.mock("../../lib/googleAuth", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/googleAuth")>()),
  requestMeetCode: (hint?: string) => requestMeetCode(hint),
  preloadGooglePopup: () => undefined,
}));

import { DeliveryModeCard } from "./DeliveryModeCard";
import { SessionDeliveryCard } from "./SessionDeliveryCard";
import { CalendarCodeError } from "../../lib/googleAuth";
import { meetAutoAvailability, preselectRow } from "./MeetLinkPicker";

const PASTED = "https://meet.google.com/abc-defg-hij";
const MADE = "https://meet.google.com/xyz-mnop-qrs";
const TEACHER = "teacher-1";

function status(over: Record<string, unknown> = {}) {
  return {
    connected: false,
    google_email: null,
    calendar: false,
    meet: false,
    meet_offered: true,
    calendar_offered: false,
    google_verified: false,
    meet_paused: false,
    ...over,
  };
}

function room(over: Record<string, unknown> = {}) {
  return {
    room_id: "r1",
    venue: "google_meet",
    delivery_mode: "online",
    meet_link: null,
    meet_delivery_enabled: true,
    meet_link_source: null,
    meet_space: null,
    ...over,
  };
}

function space(over: Record<string, unknown> = {}) {
  return {
    state: "active",
    access_type: "TRUSTED",
    rest_closed: true,
    created_at: "2026-12-14T10:00:00Z",
    checked_at: "2026-12-14T11:00:00Z",
    last_error: null,
    ...over,
  };
}

function answer(over: Record<string, unknown> = {}) {
  return {
    meet_link_source: "google",
    has_meet_link: true,
    meet_link: MADE,
    space: space(),
    notice: null,
    ...over,
  };
}

function axiosError(status: number, code: string) {
  return Object.assign(new Error(code), { isAxiosError: true, response: { status, data: { error: code, code } } });
}

let roomData: Record<string, unknown> = room();
let statusData: Record<string, unknown> | null = status();

function routeGet() {
  get.mockImplementation((url: string) => {
    if (url === "google/status") return Promise.resolve({ data: statusData });
    if (url === "rooms/r1/venue") return Promise.resolve({ data: roomData });
    return Promise.reject(axiosError(404, "not_found"));
  });
}

function wrap(node: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>{node}</MemoryRouter>
    </QueryClientProvider>,
  );
}

function asTeacher() {
  useAuthStore.setState({ user: testUser("teacher", ["meet_connect", "calendar_connect", "room_edit"], TEACHER) });
}

function asSupervisor() {
  useAuthStore.setState({ user: testUser("supervisor", ["room_edit"], "sup-1") });
}

async function seriesCard() {
  wrap(<DeliveryModeCard roomId="r1" teacherId={TEACHER} />);
  return screen.findByTestId("delivery-mode-card");
}

function selected(row: string): boolean {
  return screen.getByTestId(`meet-row-${row}-radio`).getAttribute("aria-checked") === "true";
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  get.mockReset();
  put.mockReset();
  post.mockReset();
  requestMeetCode.mockReset();
  roomData = room();
  statusData = status();
  routeGet();
  asTeacher();
});

afterEach(() => {
  vi.restoreAllMocks();
  useAuthStore.setState({ user: null });
});

describe("the three cards (plan 5.5)", () => {
  it("shows the new one-line hints", async () => {
    roomData = room({ venue: "livekit" });
    await seriesCard();
    expect(screen.getByTestId("mode-in_person")).toHaveTextContent("في مكان الحلقة.");
    expect(screen.getByTestId("mode-livekit")).toHaveTextContent("داخل المنصة، بلا حد زمني.");
    expect(screen.getByTestId("mode-google_meet")).toHaveTextContent("تنتقل الطالبات إلى Google Meet من رابط عفيفة.");
  });
});

describe("preselection (plan 5.5)", () => {
  it("a Google-made link: row A, ready", async () => {
    roomData = room({ meet_link: MADE, meet_link_source: "google", meet_space: space() });
    statusData = status({ connected: true, meet: true });
    await seriesCard();
    await screen.findByTestId("meet-auto-ready");
    expect(selected("auto")).toBe(true);
    expect(selected("paste")).toBe(false);
  });

  it("a pasted link: row B, the field holds it", async () => {
    roomData = room({ meet_link: PASTED, meet_link_source: "pasted" });
    statusData = status({ connected: true, meet: true });
    await seriesCard();
    await screen.findByTestId("meet-link-picker");
    expect(selected("paste")).toBe(true);
    expect(screen.getByRole("textbox")).toHaveValue(PASTED);
  });

  it("no link and connected with Meet: row A", async () => {
    statusData = status({ connected: true, meet: true });
    await seriesCard();
    await waitFor(() => expect(selected("auto")).toBe(true));
    expect(screen.queryByTestId("meet-auto-connect")).toBeNull();
  });

  it("no link and not connected: neither, «حفظ» disabled until a row is picked", async () => {
    await seriesCard();
    await screen.findByTestId("meet-link-picker");
    expect(selected("auto")).toBe(false);
    expect(selected("paste")).toBe(false);
    expect(screen.getByTestId("meet-pick-source")).toBeInTheDocument();
    expect(screen.getByTestId("meet-picker-save")).toBeDisabled();
    fireEvent.click(screen.getByTestId("meet-row-paste-radio"));
    expect(screen.queryByTestId("meet-pick-source")).toBeNull();
    fireEvent.change(screen.getByRole("textbox"), { target: { value: PASTED } });
    expect(screen.getByTestId("meet-picker-save")).toBeEnabled();
  });

  it("calendar only (no Meet grant) is not connected for Meet: nothing preselected", async () => {
    statusData = status({ connected: true, calendar: true, meet: false });
    await seriesCard();
    await screen.findByTestId("meet-link-picker");
    expect(selected("auto")).toBe(false);
    fireEvent.click(screen.getByTestId("meet-row-auto-radio"));
    expect(screen.getByTestId("meet-auto-connect")).toHaveTextContent("اربطي Google وأنشئي الرابط");
  });

  it("pure rule", () => {
    const owner = meetAutoAvailability({ status: status({ meet: true }) as never, viewerId: "t", teacherId: "t", source: null });
    expect(preselectRow({ source: null, link: null, availability: owner })).toBe("auto");
    expect(preselectRow({ source: null, link: null, seriesLink: PASTED, availability: owner })).toBe("series");
    const notConnected = meetAutoAvailability({ status: status() as never, viewerId: "t", teacherId: "t", source: null });
    expect(preselectRow({ source: null, link: null, availability: notConnected })).toBeNull();
    const staff = meetAutoAvailability({ status: null, viewerId: "s", teacherId: "t", source: null });
    expect(staff.shown).toBe(true);
    expect(preselectRow({ source: null, link: null, availability: staff })).toBeNull();
  });
});

describe("W4: the card look follows the radio only (both languages, both widths)", () => {
  const LOOK = "bg-[var(--color-primary-tint)]";
  function card(row: string) {
    return screen.getByTestId(`meet-row-${row}`);
  }
  function expectLook(row: string, on: boolean) {
    const c = card(row);
    expect(c.getAttribute("data-state"), row).toBe(on ? "checked" : "unchecked");
    expect(c.className.includes(LOOK), `${row} tint`).toBe(on);
    expect(c.className.includes("border-[var(--color-primary)]"), `${row} border`).toBe(on);
    expect(screen.getByTestId(`meet-row-${row}-radio`).getAttribute("aria-checked"), `${row} radio`).toBe(on ? "true" : "false");
    // The look changes in the same frame as the radio (no colour fade a
    // screenshot can catch half-way), and nothing in it depends on the width.
    expect(c.className).not.toMatch(/\btransition/);
    expect(c.className).not.toMatch(/\b(sm|md|lg):/);
  }

  for (const lang of ["ar", "en"] as const) {
    it(`${lang}: a Google-made link, then «ألصق رابطي»: row A loses the look, row B takes it`, async () => {
      await i18n.changeLanguage(lang);
      try {
        roomData = room({ meet_link: MADE, meet_link_source: "google", meet_space: space() });
        statusData = status({ connected: true, meet: true });
        await seriesCard();
        await screen.findByTestId("meet-auto-ready");
        expectLook("auto", true);
        expectLook("paste", false);
        fireEvent.click(screen.getByTestId("meet-row-paste-radio"));
        expectLook("auto", false);
        expectLook("paste", true);
        // The ready state shows only inside the selected row A.
        expect(screen.queryByTestId("meet-auto-ready")).toBeNull();
        fireEvent.click(screen.getByTestId("meet-row-auto-radio"));
        expectLook("auto", true);
        expectLook("paste", false);
      } finally {
        await i18n.changeLanguage("ar");
      }
    });
  }
});

describe("row A hidden when not offered", () => {
  it("meet_offered false: AF-030's field only, no radio rows", async () => {
    statusData = status({ meet_offered: false });
    await seriesCard();
    await waitFor(() => expect(get).toHaveBeenCalledWith("google/status"));
    expect(await screen.findByTestId("meet-link-field")).toBeInTheDocument();
    expect(screen.queryByTestId("meet-link-picker")).toBeNull();
    expect(screen.queryByTestId("meet-row-auto")).toBeNull();
  });

  it("an older server without the status endpoint: AF-030's field only", async () => {
    statusData = null;
    get.mockImplementation((url: string) =>
      url === "rooms/r1/venue" ? Promise.resolve({ data: roomData }) : Promise.reject(axiosError(404, "not_found")),
    );
    await seriesCard();
    expect(await screen.findByTestId("meet-link-field")).toBeInTheDocument();
    expect(screen.queryByTestId("meet-row-auto")).toBeNull();
  });

  it("a Google-made link while the switch is off: shown ready, without «رابط جديد»", async () => {
    roomData = room({ meet_link: MADE, meet_link_source: "google", meet_space: space() });
    statusData = status({ meet_offered: false, meet: true, connected: true });
    await seriesCard();
    await screen.findByTestId("meet-auto-ready");
    expect(screen.queryByTestId("meet-auto-new")).toBeNull();
  });
});

describe("row A states", () => {
  it("guard reached: disabled with the paused line", async () => {
    statusData = status({ meet_paused: true });
    await seriesCard();
    await screen.findByTestId("meet-link-picker");
    expect(screen.getByTestId("meet-row-auto-radio")).toBeDisabled();
    expect(screen.getByTestId("meet-auto-paused")).toHaveTextContent(
      "إنشاء الرابط تلقائيًا متوقف مؤقتًا إلى أن تنتهي مراجعة Google. يمكنكِ لصق رابطكِ.",
    );
    expect(selected("auto")).toBe(false);
    expect(selected("paste")).toBe(false);
  });

  it("ready: the address, copy, «رابط جديد», the last check", async () => {
    roomData = room({ meet_link: MADE, meet_link_source: "google", meet_space: space() });
    statusData = status({ connected: true, meet: true });
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });
    await seriesCard();
    const ready = await screen.findByTestId("meet-auto-ready");
    expect(within(ready).getByText("الرابط جاهز")).toBeInTheDocument();
    expect(screen.getByTestId("meet-auto-address")).toHaveTextContent(MADE);
    expect(screen.getByTestId("meet-auto-checked")).toHaveTextContent("آخر فحص");
    fireEvent.click(screen.getByTestId("meet-auto-copy"));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(MADE));
  });

  it("«رابط جديد» asks first, then replaces the room", async () => {
    roomData = room({ meet_link: MADE, meet_link_source: "google", meet_space: space() });
    statusData = status({ connected: true, meet: true });
    const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
    post.mockResolvedValue({ data: answer() });
    await seriesCard();
    fireEvent.click(await screen.findByTestId("meet-auto-new"));
    expect(confirm).toHaveBeenLastCalledWith(i18n.t("meetLink.newConfirm"));
    expect(post).not.toHaveBeenCalled();
    fireEvent.click(screen.getByTestId("meet-auto-new"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("rooms/r1/meet-space", {}));
    expect(await screen.findByTestId("meet-picker-message")).toHaveTextContent("أُنشئ الرابط.");
  });

  it("closing refused at rest: the not-closed line; a creation notice not_open", async () => {
    roomData = room({ meet_link: MADE, meet_link_source: "google", meet_space: space({ rest_closed: false }) });
    statusData = status({ connected: true, meet: true });
    vi.spyOn(window, "confirm").mockReturnValue(true);
    post.mockResolvedValue({ data: answer({ notice: "not_open" }) });
    await seriesCard();
    expect(await screen.findByText(i18n.t("meetLink.notClosed"))).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("meet-auto-new"));
    expect(await screen.findByText(i18n.t("meetLink.notOpen"))).toBeInTheDocument();
  });

  it("unmanaged (she disconnected): the broken line and the connect button", async () => {
    roomData = room({ meet_link: MADE, meet_link_source: "google", meet_space: space({ state: "unmanaged" }) });
    await seriesCard();
    expect(await screen.findByTestId("meet-auto-broken")).toHaveTextContent("انقطع الربط مع Google");
    expect(screen.getByTestId("meet-auto-connect")).toBeInTheDocument();
  });
});

describe("moving between the sources", () => {
  it("B → A asks with toAuto; refused changes nothing, agreed makes the room then sets Meet", async () => {
    roomData = room({ venue: "livekit", meet_link: PASTED, meet_link_source: "pasted" });
    statusData = status({ connected: true, meet: true });
    put.mockResolvedValue({ data: room({ meet_link: MADE, meet_link_source: "google", meet_space: space() }) });
    post.mockResolvedValue({ data: answer() });
    const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
    await seriesCard();
    // The stored link is used at once when Meet is chosen (AF-030); then she switches source.
    fireEvent.click(screen.getByTestId("mode-google_meet"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("rooms/r1/venue", { venue: "google_meet" }));
    put.mockClear();
    await screen.findByTestId("meet-link-picker");
    fireEvent.click(screen.getByTestId("meet-row-auto-radio"));
    fireEvent.click(screen.getByTestId("meet-picker-save"));
    expect(confirm).toHaveBeenLastCalledWith(i18n.t("meetLink.toAuto"));
    expect(post).not.toHaveBeenCalled();
    fireEvent.click(screen.getByTestId("meet-picker-save"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("rooms/r1/meet-space", {}));
  });

  it("A → B asks with toPaste, then saves the pasted link (never sent while row A is chosen)", async () => {
    roomData = room({ meet_link: MADE, meet_link_source: "google", meet_space: space() });
    statusData = status({ connected: true, meet: true });
    put.mockResolvedValue({ data: room({ meet_link: PASTED, meet_link_source: "pasted" }) });
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(true);
    await seriesCard();
    await screen.findByTestId("meet-auto-ready");
    expect(screen.getByTestId("meet-picker-save")).toBeDisabled();
    fireEvent.click(screen.getByTestId("meet-row-paste-radio"));
    // Row B starts empty over a Google-made link.
    expect(screen.getByRole("textbox")).toHaveValue("");
    fireEvent.change(screen.getByRole("textbox"), { target: { value: PASTED } });
    fireEvent.click(screen.getByTestId("meet-picker-save"));
    expect(confirm).toHaveBeenCalledWith(i18n.t("meetLink.toPaste"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("rooms/r1/venue", { venue: "google_meet", meet_link: PASTED }));
  });
});

describe("connecting from row A (not connected)", () => {
  async function openExplain() {
    await seriesCard();
    await screen.findByTestId("meet-link-picker");
    fireEvent.click(screen.getByTestId("meet-row-auto-radio"));
    expect(screen.queryByTestId("meet-picker-save")).toBeNull();
    fireEvent.click(screen.getByTestId("meet-auto-connect"));
    expect(await screen.findByTestId("meet-explain")).toHaveTextContent("ستنشئ عفيفة غرفة Google Meet واحدة");
  }

  it("not verified: the warning step with the picture box and «أفضّل لصق رابطي الآن»", async () => {
    statusData = status({ google_verified: false });
    await openExplain();
    fireEvent.click(screen.getByTestId("meet-explain-continue"));
    expect(await screen.findByTestId("meet-unverified")).toHaveTextContent("مراجعة Google لتطبيق عفيفة جارية");
    // AF-057: no placeholder for a picture of Google's warning page.
    expect(screen.queryByTestId("meet-unverified-screenshot")).toBeNull();
    expect(screen.getByTestId("meet-unverified")).not.toHaveTextContent("T2");
    expect(requestMeetCode).not.toHaveBeenCalled();
    fireEvent.click(screen.getByTestId("meet-prefer-paste"));
    await waitFor(() => expect(screen.queryByTestId("meet-unverified")).toBeNull());
    expect(selected("paste")).toBe(true);
  });

  it("verified: no warning step; the popup asks for Meet, then connect, room and mode", async () => {
    statusData = status({ google_verified: true });
    requestMeetCode.mockResolvedValue("code-1");
    post.mockImplementation((url: string) =>
      url === "google/connect"
        ? Promise.resolve({ data: status({ google_verified: true, connected: true, meet: true }) })
        : Promise.resolve({ data: answer() }),
    );
    put.mockResolvedValue({ data: room({ meet_link: MADE, meet_link_source: "google", meet_space: space() }) });
    roomData = room({ venue: "livekit" });
    await seriesCard();
    fireEvent.click(screen.getByTestId("mode-google_meet"));
    await screen.findByTestId("meet-link-picker");
    fireEvent.click(screen.getByTestId("meet-row-auto-radio"));
    fireEvent.click(screen.getByTestId("meet-auto-connect"));
    fireEvent.click(await screen.findByTestId("meet-explain-continue"));
    expect(screen.queryByTestId("meet-unverified")).toBeNull();
    await waitFor(() => expect(post).toHaveBeenCalledWith("google/connect", { code: "code-1", purpose: "meet" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("rooms/r1/meet-space", {}));
    await waitFor(() => expect(put).toHaveBeenCalledWith("rooms/r1/venue", { venue: "google_meet" }));
  });

  it("popup closed: denied line, row B selected, nothing stored, not asked again", async () => {
    statusData = status({ google_verified: true });
    requestMeetCode.mockRejectedValue(new CalendarCodeError("closed"));
    await openExplain();
    fireEvent.click(screen.getByTestId("meet-explain-continue"));
    expect(await screen.findByTestId("meet-picker-message")).toHaveTextContent("لم تُمنح الصلاحية");
    expect(selected("paste")).toBe(true);
    expect(post).not.toHaveBeenCalled();
    expect(requestMeetCode).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId("meet-explain")).toBeNull();
  });

  it("scope_missing from the server is the same denied flow", async () => {
    statusData = status({ google_verified: true });
    requestMeetCode.mockResolvedValue("code-2");
    post.mockRejectedValue(axiosError(400, "scope_missing"));
    await openExplain();
    fireEvent.click(screen.getByTestId("meet-explain-continue"));
    expect(await screen.findByTestId("meet-picker-message")).toHaveTextContent("لم تُمنح الصلاحية");
    expect(selected("paste")).toBe(true);
    expect(post).toHaveBeenCalledTimes(1);
  });
});

describe("staff editing an أميرة's series", () => {
  it("row A is offered; teacher_not_connected shows the line and selects row B", async () => {
    asSupervisor();
    statusData = status({ meet_offered: false });
    post.mockRejectedValue(axiosError(409, "teacher_not_connected"));
    await seriesCard();
    await screen.findByTestId("meet-link-picker");
    expect(screen.getByTestId("meet-row-auto")).toHaveTextContent("تنشئه عفيفة في حساب الأميرة على Google");
    // Staff never get the connect button (it would connect their own account).
    fireEvent.click(screen.getByTestId("meet-row-auto-radio"));
    expect(screen.queryByTestId("meet-auto-connect")).toBeNull();
    fireEvent.click(screen.getByTestId("meet-picker-save"));
    expect(await screen.findByTestId("meet-picker-message")).toHaveTextContent("لم تربط الأميرة حسابها بـ Google Meet بعد.");
    expect(screen.queryByTestId("meet-row-auto")).toBeNull();
    expect(screen.getByTestId("meet-link-field")).toBeInTheDocument();
  });
});

describe("one حلقة (session card)", () => {
  function sessionVenue(over: Record<string, unknown> = {}) {
    return {
      session_id: "s1",
      status: "scheduled",
      venue_override: null,
      venue: "google_meet",
      meet_link: null,
      room_meet_link: PASTED,
      venue_changed_at: null,
      join_code: "k7m2-p9xd",
      meet_link_source: null,
      meet_space: null,
      ...over,
    };
  }

  it("«رابط السلسلة» is preselected; row A makes a room for this حلقة only", async () => {
    statusData = status({ connected: true, meet: true });
    get.mockImplementation((url: string) => {
      if (url === "google/status") return Promise.resolve({ data: statusData });
      if (url === "sessions/s1/venue") return Promise.resolve({ data: sessionVenue() });
      return Promise.reject(axiosError(404, "not_found"));
    });
    post.mockResolvedValue({ data: answer() });
    put.mockResolvedValue({ data: sessionVenue({ venue_override: "google_meet", meet_link: MADE, meet_link_source: "google" }) });
    wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" teacherId={TEACHER} />);
    fireEvent.click(await screen.findByTestId("mode-google_meet"));
    await screen.findByTestId("meet-link-picker");
    expect(selected("series")).toBe(true);
    expect(screen.getByTestId("session-delivery-save").parentElement).toHaveClass("hidden");
    fireEvent.click(screen.getByTestId("meet-row-auto-radio"));
    fireEvent.click(screen.getByTestId("meet-picker-save"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("sessions/s1/meet-space", {}));
    await waitFor(() => expect(put).toHaveBeenCalledWith("sessions/s1/venue", { venue: "google_meet" }));
  });

  it("running on a Google-made series room: «رابط جديد الآن» replaces the series' room, with the 60-minute line", async () => {
    get.mockImplementation((url: string) => {
      if (url === "sessions/s1/venue")
        return Promise.resolve({ data: sessionVenue({ status: "in_progress", room_meet_link: MADE }) });
      if (url === "rooms/r1/venue")
        return Promise.resolve({ data: room({ meet_link: MADE, meet_link_source: "google", meet_space: space() }) });
      return Promise.reject(axiosError(404, "not_found"));
    });
    post.mockResolvedValue({ data: answer() });
    vi.spyOn(window, "confirm").mockReturnValue(true);
    wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" teacherId={TEACHER} />);
    fireEvent.click(await screen.findByTestId("session-meet-new-now"));
    expect(screen.getByTestId("session-meet-sixty")).toHaveTextContent("60 دقيقة");
    await waitFor(() => expect(post).toHaveBeenCalledWith("rooms/r1/meet-space", {}));
    expect(await screen.findByText(i18n.t("meetLink.newNowDone"))).toBeInTheDocument();
  });

  it("running on a pasted link: no «رابط جديد الآن»", async () => {
    get.mockImplementation((url: string) => {
      if (url === "sessions/s1/venue") return Promise.resolve({ data: sessionVenue({ status: "in_progress" }) });
      if (url === "rooms/r1/venue") return Promise.resolve({ data: room({ meet_link: PASTED, meet_link_source: "pasted" }) });
      return Promise.reject(axiosError(404, "not_found"));
    });
    wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" teacherId={TEACHER} />);
    await screen.findByTestId("session-delivery-card");
    await waitFor(() => expect(get).toHaveBeenCalledWith("rooms/r1/venue"));
    expect(screen.queryByTestId("session-meet-new-now")).toBeNull();
  });
});

describe("narrow screens", () => {
  it("rows and the address may shrink and wrap (no sideways scroll at 360 px)", async () => {
    roomData = room({ meet_link: MADE, meet_link_source: "google", meet_space: space() });
    statusData = status({ connected: true, meet: true });
    await seriesCard();
    await screen.findByTestId("meet-auto-ready");
    expect(screen.getByTestId("meet-row-auto")).toHaveClass("min-w-0");
    expect(screen.getByTestId("meet-auto-address")).toHaveClass("break-all");
    expect(screen.getByTestId("meet-link-picker")).toHaveClass("min-w-0");
  });
});

describe("one حلقة following a Google-made series room", () => {
  it("the answer's source is the series' (in effect): «رابط السلسلة» stays selected, no ready state for the حلقة", async () => {
    statusData = status({ connected: true, meet: true });
    get.mockImplementation((url: string) => {
      if (url === "google/status") return Promise.resolve({ data: statusData });
      if (url === "sessions/s1/venue")
        return Promise.resolve({
          data: {
            session_id: "s1",
            status: "scheduled",
            venue_override: "google_meet",
            venue: "google_meet",
            meet_link: null,
            room_meet_link: MADE,
            venue_changed_at: null,
            join_code: "k7m2-p9xd",
            meet_link_source: "google",
            meet_space: space(),
          },
        });
      return Promise.reject(axiosError(404, "not_found"));
    });
    wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" teacherId={TEACHER} />);
    await screen.findByTestId("meet-link-picker");
    expect(selected("series")).toBe(true);
    expect(screen.queryByTestId("meet-auto-ready")).toBeNull();
    expect(screen.getByTestId("meet-picker-save")).toBeDisabled();
  });
});

describe("one حلقة with its own Google-made room → «رابط السلسلة»", () => {
  it("asks with toSeries before clearing (the server retires the room)", async () => {
    statusData = status({ connected: true, meet: true });
    const own = {
      session_id: "s1",
      status: "scheduled",
      venue_override: "google_meet",
      venue: "google_meet",
      meet_link: MADE,
      room_meet_link: PASTED,
      venue_changed_at: null,
      join_code: "k7m2-p9xd",
      meet_link_source: "google",
      meet_space: space(),
    };
    get.mockImplementation((url: string) => {
      if (url === "google/status") return Promise.resolve({ data: statusData });
      if (url === "sessions/s1/venue") return Promise.resolve({ data: own });
      return Promise.reject(axiosError(404, "not_found"));
    });
    put.mockResolvedValue({ data: { ...own, meet_link: null, meet_link_source: "pasted", meet_space: null } });
    const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
    wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" teacherId={TEACHER} />);
    await screen.findByTestId("meet-auto-ready");
    fireEvent.click(screen.getByTestId("meet-row-series-radio"));
    fireEvent.click(screen.getByTestId("meet-picker-save"));
    expect(confirm).toHaveBeenLastCalledWith(i18n.t("meetLink.toSeries"));
    expect(put).not.toHaveBeenCalled();
    fireEvent.click(screen.getByTestId("meet-picker-save"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("sessions/s1/venue", { venue: "google_meet", meet_link: null }));
  });
});

describe("W2: staff and the venue's meet_create_offered (B2)", () => {
  it("pure rule: true shows row A; false hides it unless the link is Google-made (then no «رابط جديد»); absent keeps W1's rule", () => {
    const base = { status: null, viewerId: "sup-1", teacherId: TEACHER };
    const on = meetAutoAvailability({ ...base, source: null, createOffered: true });
    expect(on).toMatchObject({ shown: true, isOwner: false, canCreate: true });
    const off = meetAutoAvailability({ ...base, source: null, createOffered: false });
    expect(off).toMatchObject({ shown: false, canCreate: false });
    const offMade = meetAutoAvailability({ ...base, source: "google", createOffered: false });
    expect(offMade).toMatchObject({ shown: true, canCreate: false });
    // An older server (field absent): W1's D1, offered with a known أميرة.
    expect(meetAutoAvailability({ ...base, source: null })).toMatchObject({ shown: true, canCreate: true });
    expect(meetAutoAvailability({ ...base, teacherId: null, source: null })).toMatchObject({ shown: false });
    // Her own view is not changed by the field.
    const own = meetAutoAvailability({
      status: status({ meet_offered: true, meet: true, connected: true }) as never,
      viewerId: TEACHER,
      teacherId: TEACHER,
      source: null,
      createOffered: false,
    });
    expect(own).toMatchObject({ shown: true, isOwner: true, canCreate: true });
  });

  it("flag true: row A for the مشرفة, worded for the أميرة's account", async () => {
    asSupervisor();
    statusData = status({ meet_offered: false });
    roomData = room({ meet_create_offered: true });
    await seriesCard();
    await screen.findByTestId("meet-link-picker");
    expect(screen.getByTestId("meet-row-auto")).toHaveTextContent("تنشئه عفيفة في حساب الأميرة على Google");
  });

  it("flag false: AF-030's field only, no failed save first", async () => {
    asSupervisor();
    statusData = status({ meet_offered: false });
    roomData = room({ meet_create_offered: false });
    await seriesCard();
    await screen.findByTestId("meet-link-field");
    expect(screen.queryByTestId("meet-row-auto")).toBeNull();
    expect(post).not.toHaveBeenCalled();
  });

  it("flag false over a Google-made link: row A shown ready, without «رابط جديد»", async () => {
    asSupervisor();
    statusData = status({ meet_offered: false });
    roomData = room({ meet_create_offered: false, meet_link: MADE, meet_link_source: "google", meet_space: space() });
    await seriesCard();
    await screen.findByTestId("meet-link-picker");
    expect(selected("auto")).toBe(true);
    expect(screen.getByTestId("meet-row-auto")).toHaveTextContent(MADE);
    expect(screen.queryByTestId("meet-auto-new")).toBeNull();
  });

  it("field absent (older server): W1's rule, row A offered to staff with a known أميرة", async () => {
    asSupervisor();
    statusData = status({ meet_offered: false });
    roomData = room();
    await seriesCard();
    await screen.findByTestId("meet-link-picker");
    expect(screen.getByTestId("meet-row-auto")).toBeInTheDocument();
  });
});
