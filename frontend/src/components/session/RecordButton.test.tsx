// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-007: the record button and where the dock shows it.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { TooltipProvider } from "@/components/ui/tooltip";
import { RecordButton } from "./RecordButton";
import {
  LiveSessionDesktopActionBar,
  type LiveSessionDesktopActionBarProps,
} from "@/pages/sessions/components/LiveSessionDesktopActionBar";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));

describe("RecordButton", () => {
  it("idle: «تسجيل», not pressed, clickable", () => {
    const onClick = vi.fn();
    render(<RecordButton recording={false} onClick={onClick} />);
    const btn = screen.getByTestId("record-button");
    expect(btn).toHaveAttribute("aria-label", "recording.start");
    expect(btn).toHaveAttribute("aria-pressed", "false");
    expect(btn).toHaveAttribute("data-recording", "false");
    expect(screen.queryByTestId("record-elapsed")).toBeNull();
    fireEvent.click(btn);
    expect(onClick).toHaveBeenCalledTimes(1);
  });

  it("recording: «إيقاف التسجيل» with the elapsed time", () => {
    render(<RecordButton recording elapsedLabel="12:04" onClick={() => {}} />);
    const btn = screen.getByTestId("record-button");
    expect(btn).toHaveAttribute("aria-label", "recording.stop");
    expect(btn).toHaveAttribute("aria-pressed", "true");
    expect(btn).toHaveAttribute("data-recording", "true");
    expect(screen.getByTestId("record-elapsed")).toHaveTextContent("12:04");
  });

  it("busy: disabled while a request is on its way", () => {
    const onClick = vi.fn();
    render(<RecordButton recording={false} busy onClick={onClick} />);
    const btn = screen.getByTestId("record-button");
    expect(btn).toBeDisabled();
    expect(btn).toHaveAttribute("aria-busy", "true");
    expect(btn).toHaveAttribute("aria-label", "recording.starting");
    fireEvent.click(btn);
    expect(onClick).not.toHaveBeenCalled();
  });

  it("busy while recording: says it is stopping", () => {
    render(<RecordButton recording busy onClick={() => {}} />);
    expect(screen.getByTestId("record-button")).toHaveAttribute("aria-label", "recording.stopping");
  });
});

function dock(extra: Partial<LiveSessionDesktopActionBarProps>) {
  const props: LiveSessionDesktopActionBarProps = {
    canPublishAudio: true,
    livekitConnected: true,
    isMicEnabled: false,
    page: 1,
    totalPages: 604,
    canNavigate: true,
    riwaya: "hafs",
    showPager: false,
    onPageChange: () => {},
    onToggleMic: () => {},
    onOpenParticipants: () => {},
    onOpenNavigator: () => {},
    onLeave: () => {},
    ...extra,
  };
  return render(
    <TooltipProvider>
      <LiveSessionDesktopActionBar {...props} />
    </TooltipProvider>,
  );
}

describe("LiveSessionDesktopActionBar record button", () => {
  it("shows it to a teacher who may record, next to screen sharing", () => {
    const onToggleRecord = vi.fn();
    dock({
      isTeacher: true,
      canShareScreen: true,
      onToggleScreenShare: () => {},
      canRecord: true,
      onToggleRecord,
    });
    const share = screen.getByTestId("screen-share-button");
    const rec = screen.getByTestId("record-button");
    // Screen sharing first, then recording.
    expect(share.compareDocumentPosition(rec) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    fireEvent.click(rec);
    expect(onToggleRecord).toHaveBeenCalled();
  });

  it("shows the running state with the elapsed time", () => {
    dock({ isTeacher: true, canRecord: true, isRecording: true, recordElapsedLabel: "0:42", onToggleRecord: () => {} });
    expect(screen.getByTestId("record-button")).toHaveAttribute("data-recording", "true");
    expect(screen.getByTestId("record-elapsed")).toHaveTextContent("0:42");
  });

  it("is disabled until LiveKit is connected", () => {
    dock({ isTeacher: true, canRecord: true, livekitConnected: false, onToggleRecord: () => {} });
    expect(screen.getByTestId("record-button")).toBeDisabled();
  });

  it("is hidden for students and when recording is not available", () => {
    const { unmount } = dock({ isTeacher: false, canRecord: true, onToggleRecord: () => {} });
    expect(screen.queryByTestId("record-button")).toBeNull();
    unmount();
    dock({ isTeacher: true, canRecord: false, onToggleRecord: () => {} });
    expect(screen.queryByTestId("record-button")).toBeNull();
  });
});
