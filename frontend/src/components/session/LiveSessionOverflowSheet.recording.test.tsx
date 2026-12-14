// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-007: the record row in the phone "More" sheet.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { LiveSessionOverflowSheet, type LiveSessionOverflowSheetProps } from "./LiveSessionMobileChrome";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));

function sheet(extra: Partial<LiveSessionOverflowSheetProps>) {
  const props: LiveSessionOverflowSheetProps = {
    open: true,
    onOpenChange: () => {},
    connectionStatus: "connected",
    participantCount: 3,
    elapsedLabel: "10:00",
    isTeacher: true,
    autoFollow: false,
    onAutoFollowToggle: () => {},
    ...extra,
  };
  return render(<LiveSessionOverflowSheet {...props} />);
}

describe("LiveSessionOverflowSheet record row", () => {
  it("teacher who may record: start, closes the sheet first", () => {
    const onToggle = vi.fn();
    const onOpenChange = vi.fn();
    sheet({
      onOpenChange,
      recordingAvailable: true,
      recordControl: { isRecording: false, busy: false, elapsedLabel: "", onToggle },
    });
    const row = screen.getByTestId("overflow-record");
    expect(row).toHaveAccessibleName("recording.start");
    fireEvent.click(row);
    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(onToggle).toHaveBeenCalled();
  });

  it("while recording: stop, with the elapsed time; disabled while busy", () => {
    const { unmount } = sheet({
      recordingAvailable: true,
      recordControl: { isRecording: true, busy: false, elapsedLabel: "3:07", onToggle: () => {} },
    });
    const row = screen.getByTestId("overflow-record");
    expect(row).toHaveAccessibleName("recording.stop");
    expect(row).toHaveTextContent("3:07");
    unmount();
    sheet({
      recordingAvailable: true,
      recordControl: { isRecording: true, busy: true, elapsedLabel: "3:07", onToggle: () => {} },
    });
    expect(screen.getByTestId("overflow-record")).toBeDisabled();
    expect(screen.getByTestId("overflow-record")).toHaveAccessibleName("recording.stopping");
  });

  it("students see no record row once recording exists; the old placeholder stays when it is off", () => {
    const { unmount } = sheet({ isTeacher: false, recordingAvailable: true, recordControl: null });
    expect(screen.queryByTestId("overflow-record")).toBeNull();
    expect(screen.queryByLabelText("liveSession.record")).toBeNull();
    unmount();
    sheet({ isTeacher: false, recordingAvailable: false, recordControl: null });
    expect(screen.getByLabelText("liveSession.record")).toBeDisabled();
  });
});
