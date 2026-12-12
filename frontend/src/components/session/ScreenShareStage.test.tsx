// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import type { RemoteVideoTrack } from "livekit-client";
import { ScreenShareStage } from "./ScreenShareStage";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

function fakeTrack() {
  return {
    attach: vi.fn((el: HTMLMediaElement) => el),
    detach: vi.fn((el: HTMLMediaElement) => [el]),
  };
}

describe("ScreenShareStage", () => {
  it("attaches the track to its video and detaches on unmount", () => {
    const track = fakeTrack();
    const { container, unmount } = render(
      <ScreenShareStage track={track as unknown as RemoteVideoTrack} onShowMushaf={() => {}} />,
    );
    const video = container.querySelector("video");
    expect(video).not.toBeNull();
    expect(track.attach).toHaveBeenCalledWith(video);
    expect(screen.getByText("liveSession.screenShare.loading")).toBeInTheDocument();
    unmount();
    expect(track.detach).toHaveBeenCalledWith(video);
  });

  it("moves to a new track and hides the spinner once frames arrive", () => {
    const first = fakeTrack();
    const second = fakeTrack();
    const { container, rerender } = render(
      <ScreenShareStage track={first as unknown as RemoteVideoTrack} onShowMushaf={() => {}} />,
    );
    const video = container.querySelector("video")!;
    rerender(
      <ScreenShareStage track={second as unknown as RemoteVideoTrack} onShowMushaf={() => {}} />,
    );
    expect(first.detach).toHaveBeenCalledWith(video);
    expect(second.attach).toHaveBeenCalledWith(video);
    fireEvent(video, new Event("loadeddata"));
    expect(screen.queryByText("liveSession.screenShare.loading")).toBeNull();
  });

  it("offers the Mushaf button", () => {
    const onShowMushaf = vi.fn();
    render(
      <ScreenShareStage
        track={fakeTrack() as unknown as RemoteVideoTrack}
        onShowMushaf={onShowMushaf}
      />,
    );
    fireEvent.click(screen.getByText("liveSession.screenShare.showMushaf"));
    expect(onShowMushaf).toHaveBeenCalled();
  });
});
