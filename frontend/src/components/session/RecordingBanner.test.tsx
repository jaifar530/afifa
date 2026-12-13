// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-007: the red "being recorded" bar.

import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { RecordingBanner } from "./RecordingBanner";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => (key === "recording.banner" ? "● هذه الحصة تُسجَّل" : key),
  }),
}));

describe("RecordingBanner", () => {
  it("shows the notice while the room is recorded", () => {
    render(<RecordingBanner active />);
    const bar = screen.getByTestId("recording-banner");
    expect(bar).toHaveAttribute("role", "status");
    // The pulsing dot is drawn; the text itself is not doubled.
    expect(bar).toHaveTextContent("هذه الحصة تُسجَّل");
    expect(bar.textContent).not.toContain("●");
  });

  it("shows nothing when the room is not recorded", () => {
    const { container } = render(<RecordingBanner active={false} />);
    expect(container).toBeEmptyDOMElement();
    expect(screen.queryByTestId("recording-banner")).toBeNull();
  });
});
