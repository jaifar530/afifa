// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W3 (T1, D11): the student's turn page of a حلقة opens on the مقرر's
// سورة when no row exists; a row keeps its own سورة; a free حلقة opens on
// سورة 1 as before.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import type { RecitationPublic } from "../../types";
import { RecitationTurnTab } from "./RecitationTurnTab";

const saveMutate = vi.fn();

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length > 0 ? `${key}:${JSON.stringify(opts)}` : key,
    i18n: { language: "ar" },
  }),
}));

vi.mock("../../data/recitations", () => ({
  useSaveRecitationTurn: () => ({ mutate: saveMutate, isPending: false }),
}));

vi.mock("../recitations/AyahRangeAudioButton", () => ({ AyahRangeAudioButton: () => null }));

const base = {
  turnType: "dars" as const,
  sessionId: "sess1",
  studentId: "s1",
  roomId: "r1",
  riwaya: "hafs" as const,
  onSaved: () => {},
};

function surahTrigger() {
  return screen.getByRole("button", { expanded: false, name: (n) => /^\d+\. /.test(n) });
}

function row(over: Partial<RecitationPublic>): RecitationPublic {
  return {
    id: "rec1",
    student_id: "s1",
    room_id: "r1",
    session_id: "sess1",
    surah: 2,
    ayah_start: 5,
    ayah_end: 7,
    grade: null,
    teacher_notes: null,
    riwaya: "hafs",
    turn_type: "dars",
    ...over,
  } as RecitationPublic;
}

beforeEach(() => saveMutate.mockReset());

describe("RecitationTurnTab: the مقرر's سورة (AF-049)", () => {
  it("a turn with no row opens on سورة الملك, آية 1 to 1, pinned, and saves it", () => {
    render(<RecitationTurnTab {...base} existing={null} courseSurah={67} />);
    expect(surahTrigger()).toHaveTextContent(/^67\. /);
    fireEvent.click(surahTrigger());
    expect(screen.getAllByRole("group")[0]).toHaveAccessibleName("recitations.courseSurah");
    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Escape" });

    fireEvent.click(screen.getByRole("button", { name: "sessions.saveRecitation" }));
    expect(saveMutate).toHaveBeenCalledWith(
      expect.objectContaining({
        kind: "create",
        body: expect.objectContaining({ surah: 67, ayah_start: 1, ayah_end: 1 }),
      }),
    );
  });

  it("a free حلقة opens on سورة 1 with no pinned group, as before", () => {
    render(<RecitationTurnTab {...base} existing={null} />);
    expect(surahTrigger()).toHaveTextContent(/^1\. /);
    fireEvent.click(surahTrigger());
    expect(screen.queryByRole("group")).toBeNull();
  });

  it("an existing row keeps its own سورة and آيات", () => {
    render(<RecitationTurnTab {...base} existing={row({ surah: 2, ayah_start: 5, ayah_end: 7 })} courseSurah={67} />);
    expect(surahTrigger()).toHaveTextContent(/^2\. /);
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    expect(saveMutate).toHaveBeenCalledWith(
      expect.objectContaining({ kind: "update", body: expect.objectContaining({ surah: 2, ayah_start: 5, ayah_end: 7 }) }),
    );
  });

  it("moves to the row's سورة when the row loads after the page", () => {
    const { rerender } = render(<RecitationTurnTab {...base} existing={null} courseSurah={67} />);
    expect(surahTrigger()).toHaveTextContent(/^67\. /);
    rerender(<RecitationTurnTab {...base} existing={row({ surah: 36, ayah_start: 1, ayah_end: 12 })} courseSurah={67} />);
    expect(surahTrigger()).toHaveTextContent(/^36\. /);
  });
});
