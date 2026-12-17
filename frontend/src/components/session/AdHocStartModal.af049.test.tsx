// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W3 (T1, D11): «إعطاء الميكروفون» opens on the حلقة's مقرر سورة with
// the pinned group; a free حلقة opens on سورة 1 as before; a late سورة is
// followed until she picks one; her own pick is kept.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { AdHocStartModal } from "./AdHocStartModal";

const startMutate = vi.fn();

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length > 0 ? `${key}:${JSON.stringify(opts)}` : key,
    i18n: { language: "ar" },
  }),
}));

vi.mock("../../data/recitations", () => ({
  useCreateAndStartRecitation: () => ({ mutate: startMutate, isPending: false }),
}));

vi.mock("../ui/select", () => ({
  FormSelect: ({ value, onValueChange, options }: { value: string; onValueChange: (v: string) => void; options: { value: string; label: string }[] }) => (
    <select value={value} onChange={(e) => onValueChange(e.target.value)}>
      {options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  ),
}));

const base = {
  onClose: () => {},
  studentId: "s1",
  sessionId: "sess1",
  roomId: "r1",
  riwaya: "hafs" as const,
  onSuccess: () => {},
  onErrorMessage: () => {},
};

function surahTrigger() {
  return screen.getByRole("button", { expanded: false, name: (n) => /^\d+\. /.test(n) });
}

beforeEach(() => startMutate.mockReset());

describe("AdHocStartModal: the مقرر's سورة (AF-049)", () => {
  it("opens on سورة الملك with the pinned group and sends it", () => {
    render(<AdHocStartModal open courseSurah={67} {...base} />);
    expect(surahTrigger()).toHaveTextContent(/^67\. /);
    fireEvent.click(surahTrigger());
    expect(screen.getAllByRole("group")[0]).toHaveAccessibleName("recitations.courseSurah");
    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Escape" });

    fireEvent.click(screen.getByRole("button", { name: "liveSession.actionGiveMic" }));
    expect(startMutate).toHaveBeenCalledWith(
      expect.objectContaining({ studentId: "s1", surahNum: 67, ayahStart: 1, ayahEnd: 1 }),
    );
  });

  it("opens a free حلقة on سورة 1 with no pinned group, as before", () => {
    render(<AdHocStartModal open courseSurah={null} {...base} />);
    expect(surahTrigger()).toHaveTextContent(/^1\. /);
    fireEvent.click(surahTrigger());
    expect(screen.queryByRole("group")).toBeNull();
  });

  it("follows a سورة that arrives after the dialog was mounted closed", () => {
    const { rerender } = render(<AdHocStartModal open={false} courseSurah={null} {...base} />);
    rerender(<AdHocStartModal open={false} courseSurah={67} {...base} />);
    rerender(<AdHocStartModal open courseSurah={67} {...base} />);
    expect(surahTrigger()).toHaveTextContent(/^67\. /);
  });

  it("allows another سورة in a turn, and the next turn opens on the مقرر's سورة again, آية 1 to 1", () => {
    const { rerender } = render(<AdHocStartModal open courseSurah={67} {...base} />);
    fireEvent.click(surahTrigger());
    fireEvent.click(screen.getAllByRole("option").find((o) => /^18\. /.test(o.textContent ?? ""))!);
    expect(surahTrigger()).toHaveTextContent(/^18\. /);
    fireEvent.change(screen.getAllByRole("spinbutton")[0], { target: { value: "5" } });
    fireEvent.change(screen.getAllByRole("spinbutton")[1], { target: { value: "9" } });
    // Another سورة is allowed; a quiet line offers the way back.
    expect(screen.getByRole("button", { name: "recitations.backToCourseSurah" })).toBeInTheDocument();

    // The next student's turn (the dialog stays mounted).
    rerender(<AdHocStartModal open={false} courseSurah={67} {...base} />);
    rerender(<AdHocStartModal open courseSurah={67} {...base} studentId="s2" />);
    expect(surahTrigger()).toHaveTextContent(/^67\. /);
    expect(screen.getAllByRole("spinbutton")[0]).toHaveValue(1);
    expect(screen.getAllByRole("spinbutton")[1]).toHaveValue(1);
  });

  it("an untouched second turn also starts on آية 1 to 1", () => {
    const { rerender } = render(<AdHocStartModal open courseSurah={67} {...base} />);
    fireEvent.change(screen.getAllByRole("spinbutton")[1], { target: { value: "4" } });
    rerender(<AdHocStartModal open={false} courseSurah={67} {...base} />);
    rerender(<AdHocStartModal open courseSurah={67} {...base} studentId="s2" />);
    expect(surahTrigger()).toHaveTextContent(/^67\. /);
    expect(screen.getAllByRole("spinbutton")[1]).toHaveValue(1);
  });

  it("in a free حلقة her pick stays for the next turn, as before", () => {
    const { rerender } = render(<AdHocStartModal open courseSurah={null} {...base} />);
    fireEvent.click(surahTrigger());
    fireEvent.click(screen.getAllByRole("option").find((o) => /^18\. /.test(o.textContent ?? ""))!);
    rerender(<AdHocStartModal open={false} courseSurah={null} {...base} />);
    rerender(<AdHocStartModal open courseSurah={null} {...base} studentId="s2" />);
    expect(surahTrigger()).toHaveTextContent(/^18\. /);
  });
});
