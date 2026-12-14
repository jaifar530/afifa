// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030: the live page's Meet gate sends people through the join link when
// Meet is in effect on the way in, and (review L5) never pulls someone out of
// the room on a later refetch: the page shows the switch notice itself.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";

type Detail = { data?: Record<string, unknown>; isPending: boolean };
let detail: Detail = { isPending: true };
vi.mock("../../data/sessions", () => ({ useSessionDetail: () => detail }));
vi.mock("../../data/google", () => ({ useMeetDeliveryEnabled: () => true }));
vi.mock("./components/LiveSessionEarlyStates", () => ({ LiveSessionLoading: () => <p>loading</p> }));

import { MeetVenueGate } from "./MeetVenueGate";

const afifa = { id: "s1", status: "in_progress", venue: "livekit", has_meet_link: false, join_code: "k7m2-p9xd" };
const meet = { ...afifa, venue: "google_meet", has_meet_link: true };

function renderGate(state?: unknown) {
  return render(
    <MemoryRouter initialEntries={[{ pathname: "/sessions/s1/live", state }]}>
      <Routes>
        <Route
          path="/sessions/:id/live"
          element={
            <MeetVenueGate>
              <p>room</p>
            </MeetVenueGate>
          }
        />
        <Route path="/j/:code" element={<p>join page</p>} />
      </Routes>
    </MemoryRouter>,
  );
}

describe("MeetVenueGate", () => {
  beforeEach(() => {
    detail = { isPending: true };
  });

  it("sends her through the join link when Meet is in effect on the way in", () => {
    detail = { isPending: false, data: meet };
    renderGate();
    expect(screen.getByText("join page")).toBeInTheDocument();
  });

  it("lets her in when she comes from the join link (no loop on a stale cache)", () => {
    detail = { isPending: false, data: meet };
    renderGate({ fromJoinLink: true });
    expect(screen.getByText("room")).toBeInTheDocument();
  });

  it("keeps her in the room when a later refetch says Meet (review L5)", () => {
    detail = { isPending: false, data: afifa };
    const view = renderGate();
    expect(screen.getByText("room")).toBeInTheDocument();
    detail = { isPending: false, data: meet };
    act(() => {
      view.rerender(
        <MemoryRouter initialEntries={["/sessions/s1/live"]}>
          <Routes>
            <Route
              path="/sessions/:id/live"
              element={
                <MeetVenueGate>
                  <p>room</p>
                </MeetVenueGate>
              }
            />
            <Route path="/j/:code" element={<p>join page</p>} />
          </Routes>
        </MemoryRouter>,
      );
    });
    expect(screen.getByText("room")).toBeInTheDocument();
    expect(screen.queryByText("join page")).toBeNull();
  });
});
