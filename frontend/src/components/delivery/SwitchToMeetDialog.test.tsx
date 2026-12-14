// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-030 (plan 4.3): the switch dialog of the live room and the notice everyone sees.

import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../i18n";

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

import { SwitchToMeetDialog, VenueChangedNotice } from "./SwitchToMeetDialog";
import { useAuthStore } from "../../stores/authStore";
import { testUser } from "../../test/af031Users";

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

describe("AF-035: no link during a حلقة (plan 5.5)", () => {
  function routes(status: Record<string, unknown>) {
    get.mockImplementation((url: string) =>
      url === "google/status"
        ? Promise.resolve({ data: status })
        : Promise.resolve({ data: venueAnswer({ room_meet_link: null }) }),
    );
  }
  function renderOwner(onSwitched = vi.fn()) {
    useAuthStore.setState({ user: testUser("teacher", ["meet_connect"], "t-1") });
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <SwitchToMeetDialog open onOpenChange={() => undefined} sessionId="s1" roomId="r1" teacherId="t-1" onSwitched={onSwitched} />
      </QueryClientProvider>,
    );
    return onSwitched;
  }
  const connected = { connected: true, meet: true, meet_offered: true, google_verified: true, meet_paused: false };

  beforeEach(() => {
    post.mockReset();
  });

  it("connected: «أنشئي رابطًا الآن» beside the paste field; one call makes the room, then the switch", async () => {
    routes(connected);
    post.mockResolvedValue({ data: { meet_link_source: "google", has_meet_link: true, meet_link: SAVED, space: {}, notice: null } });
    const onSwitched = renderOwner();
    const button = await screen.findByTestId("switch-create-now");
    expect(button).toHaveTextContent("أنشئي رابطًا الآن");
    expect(screen.getByTestId("meet-link-field")).toBeInTheDocument();
    fireEvent.click(button);
    await waitFor(() => expect(post).toHaveBeenCalledWith("sessions/s1/meet-space", {}));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("sessions/s1/venue", { venue: "google_meet", apply_to_series: false }),
    );
    expect(post).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(onSwitched).toHaveBeenCalled());
  });

  it("«للحلقات القادمة أيضًا» makes the series' room", async () => {
    routes(connected);
    post.mockResolvedValue({ data: { meet_link_source: "google", has_meet_link: true, meet_link: SAVED, space: {}, notice: null } });
    renderOwner();
    fireEvent.click(await screen.findByTestId("switch-also-next"));
    fireEvent.click(screen.getByTestId("switch-create-now"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("rooms/r1/meet-space", {}));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("sessions/s1/venue", { venue: "google_meet", apply_to_series: true }),
    );
  });

  it("the room made but the switch refused: the saved link is offered next, no second room", async () => {
    let made = false;
    get.mockImplementation((url: string) =>
      url === "google/status"
        ? Promise.resolve({ data: connected })
        : Promise.resolve({ data: venueAnswer({ room_meet_link: null, meet_link: made ? SAVED : null }) }),
    );
    post.mockImplementation(async () => {
      made = true;
      return { data: { meet_link_source: "google", has_meet_link: true, meet_link: SAVED, space: {}, notice: null } };
    });
    put.mockRejectedValueOnce({ isAxiosError: true, response: { status: 409, data: { error: "x", code: "x" } } });
    renderOwner();
    fireEvent.click(await screen.findByTestId("switch-create-now"));
    await waitFor(() => expect(put).toHaveBeenCalled());
    expect(await screen.findByTestId("switch-use-saved")).toBeInTheDocument();
    expect(screen.queryByTestId("switch-create-now")).toBeNull();
    expect(post).toHaveBeenCalledTimes(1);
  });

  it("not connected: the paste field only, with the line; never Google's window", async () => {
    routes({ ...connected, connected: false, meet: false });
    renderOwner();
    expect(await screen.findByTestId("switch-not-connected")).toHaveTextContent(
      "يمكنكِ ربط Google بعد الحلقة لتنشئ عفيفة الرابط في المرات القادمة",
    );
    expect(screen.queryByTestId("switch-create-now")).toBeNull();
    expect(screen.getByTestId("meet-link-field")).toBeInTheDocument();
  });

  it("a saved link: one press as in AF-030, no create button", async () => {
    get.mockImplementation((url: string) =>
      url === "google/status" ? Promise.resolve({ data: connected }) : Promise.resolve({ data: venueAnswer() }),
    );
    renderOwner();
    await screen.findByTestId("switch-use-saved");
    expect(screen.queryByTestId("switch-create-now")).toBeNull();
  });
});

describe("W2: staff in the live dialog and meet_create_offered (B2)", () => {
  function renderStaff(flag: boolean | undefined) {
    get.mockImplementation((url: string) =>
      url === "google/status"
        ? Promise.resolve({ data: { connected: false, meet: false, meet_offered: false, google_verified: true, meet_paused: false } })
        : Promise.resolve({
            data: venueAnswer({ room_meet_link: null, ...(flag === undefined ? {} : { meet_create_offered: flag }) }),
          }),
    );
    useAuthStore.setState({ user: testUser("supervisor", ["room_edit"], "sup-1") });
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <SwitchToMeetDialog open onOpenChange={() => undefined} sessionId="s1" roomId="r1" teacherId="t-1" onSwitched={vi.fn()} />
      </QueryClientProvider>,
    );
  }

  it("flag true: «أنشئي رابطًا الآن» is offered to the مشرفة", async () => {
    renderStaff(true);
    expect(await screen.findByTestId("switch-create-now")).toBeInTheDocument();
  });

  it("flag false: the paste field only", async () => {
    renderStaff(false);
    expect(await screen.findByTestId("meet-link-field")).toBeInTheDocument();
    expect(screen.queryByTestId("switch-create-now")).toBeNull();
  });

  it("field absent (older server): W1's rule, offered with a known أميرة", async () => {
    renderStaff(undefined);
    expect(await screen.findByTestId("switch-create-now")).toBeInTheDocument();
  });
});
