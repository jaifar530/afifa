// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-030 (plan 4.3): the switch dialog of the live room and the notice everyone sees.

import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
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

import { SwitchToMeetDialog, VenueChangedNotice } from "./SwitchToMeetDialog";

const SAVED = "https://meet.google.com/abc-defg-hij";

function venueAnswer(over: Record<string, unknown> = {}) {
  return {
    session_id: "s1",
    status: "in_progress",
    venue_override: null,
    venue: "livekit",
    meet_link: null,
    room_meet_link: SAVED,
    venue_changed_at: null,
    join_code: "k7m2-p9xd",
    ...over,
  };
}

function renderDialog(onSwitched = vi.fn()) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <SwitchToMeetDialog open onOpenChange={() => undefined} sessionId="s1" roomId="r1" onSwitched={onSwitched} />
    </QueryClientProvider>,
  );
  return onSwitched;
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  get.mockReset();
  put.mockReset();
  put.mockImplementation(async () => ({ data: { ...venueAnswer({ venue: "google_meet" }), switched: true } }));
});

describe("SwitchToMeetDialog", () => {
  it("uses the series' saved link, for this حلقة only by default", async () => {
    get.mockResolvedValue({ data: venueAnswer() });
    const onSwitched = renderDialog();
    expect(await screen.findByText(SAVED)).toBeInTheDocument();
    expect(screen.getByText(/ستنتقل الحلقة الآن إلى Google Meet/)).toBeInTheDocument();
    const alsoNext = screen.getByTestId("switch-also-next");
    expect(alsoNext).not.toBeChecked();
    expect(screen.getByText("للحلقات القادمة أيضًا")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("switch-confirm"));
    await waitFor(() => expect(put).toHaveBeenCalled());
    expect(put).toHaveBeenCalledWith("sessions/s1/venue", { venue: "google_meet", apply_to_series: false });
    await waitFor(() => expect(onSwitched).toHaveBeenCalledWith(expect.objectContaining({ join_code: "k7m2-p9xd" })));
  });

  it("sends a pasted link, normalised, and «للحلقات القادمة أيضًا» when ticked", async () => {
    get.mockResolvedValue({ data: venueAnswer() });
    renderDialog();
    await screen.findByText(SAVED);
    fireEvent.click(screen.getByTestId("switch-paste-other"));
    const field = screen.getByLabelText("الصقي رابط Google Meet");
    fireEvent.change(field, { target: { value: "https://meet.google.com/new" } });
    expect(screen.getByTestId("meet-link-invalid")).toHaveTextContent("https://meet.google.com/abc-defg-hij");
    expect(screen.getByTestId("switch-confirm")).toBeDisabled();
    fireEvent.change(field, { target: { value: "  Meet.Google.com/XYZ-ABCD-EFG?authuser=0 " } });
    expect(screen.getByTestId("meet-link-preview")).toHaveTextContent("https://meet.google.com/xyz-abcd-efg");
    fireEvent.click(screen.getByTestId("switch-also-next"));
    fireEvent.click(screen.getByTestId("switch-confirm"));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("sessions/s1/venue", {
        venue: "google_meet",
        meet_link: "https://meet.google.com/xyz-abcd-efg",
        apply_to_series: true,
      }),
    );
  });

  it("asks for a link when none is saved", async () => {
    get.mockResolvedValue({ data: venueAnswer({ room_meet_link: null }) });
    renderDialog();
    const field = await screen.findByLabelText("الصقي رابط Google Meet");
    expect(screen.getByTestId("switch-confirm")).toBeDisabled();
    fireEvent.change(field, { target: { value: SAVED } });
    expect(screen.getByTestId("switch-confirm")).not.toBeDisabled();
  });

  it("shows the server's refusal", async () => {
    get.mockResolvedValue({ data: venueAnswer() });
    put.mockRejectedValue({ isAxiosError: true, response: { status: 409, data: { error: "meet_delivery_disabled" } } });
    renderDialog();
    await screen.findByText(SAVED);
    fireEvent.click(screen.getByTestId("switch-confirm"));
    expect(await screen.findByRole("alert")).toHaveTextContent("Google Meet متوقف على المنصة.");
  });
});

describe("VenueChangedNotice", () => {
  it("covers the room and sends her on with «انتقلي الآن»", () => {
    const onGo = vi.fn();
    render(<VenueChangedNotice onGo={onGo} />);
    expect(screen.getByRole("alertdialog")).toHaveTextContent("انتقلت الحلقة إلى Google Meet");
    fireEvent.click(screen.getByRole("button", { name: "انتقلي الآن" }));
    expect(onGo).toHaveBeenCalledTimes(1);
  });
});
