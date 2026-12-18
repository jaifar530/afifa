// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-030 (plan 4.1, 4.2, 5.3): the mode pickers and the Meet link preview.

import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../i18n";

const get = vi.fn();
const put = vi.fn();
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    put: (url: string, body: unknown) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
let meetOn = true;
vi.mock("../../data/google", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../data/google")>()),
  useMeetDeliveryEnabled: () => meetOn,
}));

import { DeliveryModeCard } from "./DeliveryModeCard";
import { SessionDeliveryCard } from "./SessionDeliveryCard";

const LINK = "https://meet.google.com/abc-defg-hij";

function room(over: Record<string, unknown> = {}) {
  return {
    room_id: "r1",
    venue: "livekit",
    delivery_mode: "online",
    meet_link: null,
    meet_delivery_enabled: true,
    ...over,
  };
}

function session(over: Record<string, unknown> = {}) {
  return {
    session_id: "s1",
    status: "scheduled",
    venue_override: null,
    venue: "livekit",
    meet_link: null,
    room_meet_link: null,
    venue_changed_at: null,
    join_code: "k7m2-p9xd",
    ...over,
  };
}

function wrap(node: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>{node}</MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  get.mockReset();
  put.mockReset();
  meetOn = true;
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("DeliveryModeCard (series)", () => {
  it("shows the three cards; حضوري is information only", async () => {
    get.mockResolvedValue({ data: room() });
    wrap(<DeliveryModeCard roomId="r1" />);
    expect(await screen.findByText("طريقة الحلقة")).toBeInTheDocument();
    expect(screen.getByTestId("mode-in_person")).toBeDisabled();
    expect(screen.getByTestId("mode-livekit")).toHaveAttribute("aria-checked", "true");
    expect(screen.getByTestId("mode-google_meet")).toHaveAttribute("aria-checked", "false");
  });

  it("Meet without a stored link: paste, see the normalised link, then save", async () => {
    get.mockResolvedValue({ data: room() });
    put.mockResolvedValue({ data: room({ venue: "google_meet", meet_link: LINK }) });
    wrap(<DeliveryModeCard roomId="r1" />);
    fireEvent.click(await screen.findByTestId("mode-google_meet"));
    expect(put).not.toHaveBeenCalled();
    // Guidance and the 60-minute warning beside the field.
    const guide = screen.getByTestId("meet-link-guide");
    expect(guide).toHaveTextContent("meet.google.com ← اجتماع جديد ← إنشاء اجتماع لاستخدامه لاحقًا");
    expect(guide).toHaveTextContent("استخدمي الرابط نفسه كل أسبوع.");
    expect(guide).toHaveTextContent("60 دقيقة");
    const save = screen.getByTestId("delivery-save-meet");
    expect(save).toBeDisabled();
    fireEvent.change(screen.getByLabelText("رابط Google Meet"), {
      target: { value: "Google Meet joining info\nVideo call link: https://meet.google.com/ABC-defg-hij?pli=1\nOr dial…" },
    });
    expect(screen.getByTestId("meet-link-preview")).toHaveTextContent(LINK);
    fireEvent.click(save);
    await waitFor(() => expect(put).toHaveBeenCalledWith("rooms/r1/venue", { venue: "google_meet", meet_link: LINK }));
    expect(await screen.findByRole("status")).toHaveTextContent("تم حفظ طريقة الحلقة.");
  });

  it("an invalid link shows the expected form and cannot be saved", async () => {
    get.mockResolvedValue({ data: room() });
    wrap(<DeliveryModeCard roomId="r1" />);
    fireEvent.click(await screen.findByTestId("mode-google_meet"));
    fireEvent.change(screen.getByLabelText("رابط Google Meet"), { target: { value: "https://zoom.us/j/1" } });
    expect(screen.getByTestId("meet-link-invalid")).toHaveTextContent(
      "الصقي رابطًا بهذا الشكل: https://meet.google.com/abc-defg-hij",
    );
    expect(screen.getByTestId("delivery-save-meet")).toBeDisabled();
  });

  it("Meet with a stored link is chosen at once; Afifa goes back keeping the link", async () => {
    get.mockResolvedValue({ data: room({ meet_link: LINK }) });
    put.mockResolvedValue({ data: room({ venue: "google_meet", meet_link: LINK }) });
    wrap(<DeliveryModeCard roomId="r1" />);
    fireEvent.click(await screen.findByTestId("mode-google_meet"));
    // The server's answer and the refetch after it.
    get.mockResolvedValue({ data: room({ venue: "google_meet", meet_link: LINK }) });
    await waitFor(() => expect(put).toHaveBeenCalledWith("rooms/r1/venue", { venue: "google_meet" }));
    await waitFor(() => expect(screen.getByTestId("mode-google_meet")).toHaveAttribute("aria-checked", "true"));
    await waitFor(() => expect(screen.getByTestId("mode-livekit")).not.toBeDisabled());
    put.mockResolvedValue({ data: room({ meet_link: LINK }) });
    fireEvent.click(screen.getByTestId("mode-livekit"));
    await waitFor(() => expect(put).toHaveBeenLastCalledWith("rooms/r1/venue", { venue: "livekit" }));
  });

  it("the admin's switch off hides the Meet card", async () => {
    get.mockResolvedValue({ data: room({ venue: "google_meet", meet_link: LINK, meet_delivery_enabled: false }) });
    wrap(<DeliveryModeCard roomId="r1" />);
    await screen.findByText("طريقة الحلقة");
    expect(screen.queryByTestId("mode-google_meet")).toBeNull();
    expect(screen.getByTestId("mode-livekit")).toHaveAttribute("aria-checked", "true");
    expect(screen.getByTestId("delivery-meet-off")).toBeInTheDocument();
  });

  it("a حضوري series: cards locked, the place shown", async () => {
    get.mockResolvedValue({ data: room({ delivery_mode: "in_person" }) });
    wrap(<DeliveryModeCard roomId="r1" placeName="قاعة 3" />);
    await screen.findByText("طريقة الحلقة");
    expect(screen.getByTestId("mode-in_person")).toHaveAttribute("aria-checked", "true");
    expect(screen.getByTestId("mode-livekit")).toBeDisabled();
    expect(screen.getByTestId("mode-google_meet")).toBeDisabled();
    expect(screen.getByTestId("delivery-in-person")).toHaveTextContent("قاعة 3");
  });

  it("is hidden for someone the server refuses", async () => {
    get.mockRejectedValue({ isAxiosError: true, response: { status: 403, data: { error: "forbidden" } } });
    const { container } = wrap(<DeliveryModeCard roomId="r1" />);
    await waitFor(() => expect(get).toHaveBeenCalled());
    await waitFor(() => expect(container).toBeEmptyDOMElement());
  });
});

describe("SessionDeliveryCard (one حلقة)", () => {
  it("before the start: follow the series, Afifa or Meet with the series' link", async () => {
    get.mockResolvedValue({ data: session({ room_meet_link: LINK }) });
    put.mockResolvedValue({ data: session({ venue_override: "google_meet", venue: "google_meet", room_meet_link: LINK }) });
    wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" seriesVenue="livekit" />);
    expect(await screen.findByText("طريقة هذه الحلقة")).toBeInTheDocument();
    expect(screen.getByTestId("mode-follow")).toHaveTextContent("كما في بقية الحلقات (غرفة عفيفة)");
    expect(screen.getByTestId("session-delivery-save")).toBeDisabled();
    fireEvent.click(screen.getByTestId("mode-google_meet"));
    // The series' link is used when the field stays empty.
    expect(screen.getByText(/رابط الحلقات:/)).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("session-delivery-save"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("sessions/s1/venue", { venue: "google_meet", meet_link: null }));
  });

  it("Meet for one حلقة needs a link when the series has none", async () => {
    get.mockResolvedValue({ data: session() });
    wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" />);
    fireEvent.click(await screen.findByTestId("mode-google_meet"));
    expect(screen.getByTestId("session-delivery-save")).toBeDisabled();
    fireEvent.change(screen.getByLabelText("رابط Google Meet لهذه الحلقة (اختياري)"), { target: { value: LINK } });
    expect(screen.getByTestId("session-delivery-save")).not.toBeDisabled();
  });

  it("back to follow the series sends null", async () => {
    get.mockResolvedValue({ data: session({ venue_override: "livekit" }) });
    put.mockResolvedValue({ data: session() });
    wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" />);
    fireEvent.click(await screen.findByTestId("mode-follow"));
    fireEvent.click(screen.getByTestId("session-delivery-save"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("sessions/s1/venue", { venue: null }));
  });

  it("a running حلقة on Meet offers «العودة إلى غرفة عفيفة»", async () => {
    vi.spyOn(window, "confirm").mockReturnValue(true);
    get.mockResolvedValue({ data: session({ status: "in_progress", venue: "google_meet", venue_override: "google_meet", room_meet_link: LINK }) });
    put.mockResolvedValue({ data: session({ status: "in_progress", venue: "livekit", venue_override: "livekit", switched: true }) });
    wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" />);
    const back = await screen.findByTestId("session-back-to-afifa");
    expect(back).toHaveTextContent("العودة إلى غرفة عفيفة");
    fireEvent.click(back);
    await waitFor(() => expect(put).toHaveBeenCalledWith("sessions/s1/venue", { venue: "livekit" }));
    expect(await screen.findByRole("status")).toHaveTextContent("عادت الحلقة إلى غرفة عفيفة.");
    expect(screen.getByRole("link", { name: i18n.t("liveSession.enterLive") })).toHaveAttribute("href", "/sessions/s1/live");
  });

  it("a running حلقة in the Afifa room offers the switch", async () => {
    get.mockResolvedValue({ data: session({ status: "in_progress" }) });
    wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" />);
    expect(await screen.findByTestId("session-switch-to-meet")).toHaveTextContent("التحويل إلى Google Meet");
  });

  it("nothing for a finished حلقة", async () => {
    get.mockResolvedValue({ data: session({ status: "completed" }) });
    const { container } = wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" />);
    await waitFor(() => expect(get).toHaveBeenCalled());
    await waitFor(() => expect(container).toBeEmptyDOMElement());
  });
});
