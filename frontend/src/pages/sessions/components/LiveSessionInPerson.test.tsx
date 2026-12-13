// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase C: the live page of a حضوري حلقة shows its place and a clear
// message instead of the generic error, with the way back to the حلقة.

import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { fireEvent } from "@testing-library/react";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { LiveSessionInPerson } from "./LiveSessionEarlyStates";

function renderIt(place: string | null) {
  render(
    <MemoryRouter initialEntries={["/sessions/s1/live"]}>
      <Routes>
        <Route
          path="/sessions/:id/live"
          element={<LiveSessionInPerson sessionId="s1" placeName={place} title="الحلقة 3 · سورة مريم" />}
        />
        <Route path="/sessions/:id" element={<p>session page</p>} />
      </Routes>
    </MemoryRouter>,
  );
}

describe("LiveSessionInPerson", () => {
  it("names the place and the حلقة and goes back to it", () => {
    renderIt("القاعة ٣");
    const box = screen.getByTestId("live-in-person");
    expect(box).toHaveTextContent("courses.inPerson.liveTitle");
    expect(box).toHaveTextContent("courses.inPerson.at القاعة ٣");
    expect(box).toHaveTextContent("الحلقة 3 · سورة مريم");
    expect(box).toHaveTextContent("courses.inPerson.liveBody");
    fireEvent.click(screen.getByRole("button", { name: "courses.inPerson.toSession" }));
    expect(screen.getByText("session page")).toBeInTheDocument();
  });

  it("says when the place is not set", () => {
    renderIt(null);
    expect(screen.getByTestId("live-in-person")).toHaveTextContent("courses.inPerson.noPlace");
  });
});
