// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W5 (T3): «إعطاء الميكروفون» starts «من آية» after the chosen
// student's last stop in the مقرر's سورة (the students memory the live page
// already loads) and shows «من ٣٠» beside the آية boxes. Another student: it
// follows. A stop in another سورة, none, or a free حلقة: آية 1 as before.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { AdHocStartModal } from "./AdHocStartModal";
import type { StudentMemoryRow } from "../../data/rooms";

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
  sessionId: "sess1",
  roomId: "r1",
  riwaya: "hafs" as const,
  onSuccess: () => {},
  onErrorMessage: () => {},
};

const row = (student_id: string, last_stop: StudentMemoryRow["last_stop"]): StudentMemoryRow => ({
  student_id,
  student_name: student_id,
  last_stop,
  recurring_error: null,
  next_target: null,
});

const memory: StudentMemoryRow[] = [
  row("s1", { surah: 67, ayah_end: 14, at: "2026-12-10T10:00:00Z" }),
  row("s2", { surah: 67, ayah_end: 3, at: "2026-12-10T10:00:00Z" }),
  row("other", { surah: 2, ayah_end: 10, at: "2026-12-10T10:00:00Z" }),
  row("done", { surah: 67, ayah_end: 30, at: "2026-12-10T10:00:00Z" }),
  row("new", null),
];

const boxes = () => screen.getAllByRole("spinbutton");
const values = () => boxes().map((b) => (b as HTMLInputElement).valueAsNumber);
function surahTrigger() {
  return screen.getByRole("button", { expanded: false, name: (n) => /^\d+\. /.test(n) });
}
function pickSurah(n: number) {
  fireEvent.click(surahTrigger());
  fireEvent.click(screen.getAllByRole("option").find((o) => new RegExp(`^${n}\\. `).test(o.textContent ?? ""))!);
}

beforeEach(() => startMutate.mockReset());

describe("AdHocStartModal: the turn starts after her last stop (AF-049 T3)", () => {
  it("opens «من آية» on the آية after her stop in the مقرر's سورة, shows «من ٣٠», and sends it", () => {
    render(<AdHocStartModal open studentId="s1" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([15, 15]);
    expect(screen.getAllByTestId("adhoc-ayah-total").map((n) => n.textContent)).toEqual([
      'recitations.fromAyahTotal:{"total":"٣٠"}',
      'recitations.fromAyahTotal:{"total":"٣٠"}',
    ]);
    expect(screen.getByTestId("adhoc-last-stop")).toHaveTextContent('recitations.fromAyahLastStop:{"ayah":"١٤"}');
    fireEvent.click(screen.getByRole("button", { name: "liveSession.actionGiveMic" }));
    expect(startMutate).toHaveBeenCalledWith(expect.objectContaining({ studentId: "s1", surahNum: 67, ayahStart: 15, ayahEnd: 15 }));
  });

  it("another student: it follows (while open, and on the next opening)", () => {
    const { rerender } = render(<AdHocStartModal open studentId="s1" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([15, 15]);
    rerender(<AdHocStartModal open studentId="s2" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([4, 4]);
    rerender(<AdHocStartModal open={false} studentId={null} courseSurah={67} studentMemory={memory} {...base} />);
    rerender(<AdHocStartModal open studentId="new" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([1, 1]);
    expect(screen.queryByTestId("adhoc-last-stop")).toBeNull();
    rerender(<AdHocStartModal open={false} studentId={null} courseSurah={67} studentMemory={memory} {...base} />);
    rerender(<AdHocStartModal open studentId="s1" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([15, 15]);
  });

  it("a stop in another سورة, the سورة recited to its end, or no memory: آية 1", () => {
    const { rerender } = render(<AdHocStartModal open studentId="other" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([1, 1]);
    rerender(<AdHocStartModal open={false} studentId={null} courseSurah={67} studentMemory={memory} {...base} />);
    rerender(<AdHocStartModal open studentId="done" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([1, 1]);
    rerender(<AdHocStartModal open={false} studentId={null} courseSurah={67} {...base} />);
    rerender(<AdHocStartModal open studentId="s1" courseSurah={67} {...base} />);
    expect(values()).toEqual([1, 1]);
  });

  it("a memory arriving after the opening is followed while she has not typed an آية", () => {
    const { rerender } = render(<AdHocStartModal open studentId="s1" courseSurah={67} studentMemory={undefined} {...base} />);
    expect(values()).toEqual([1, 1]);
    rerender(<AdHocStartModal open studentId="s1" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([15, 15]);

    // Typed by hand: kept when the memory changes.
    fireEvent.change(boxes()[0], { target: { value: "20" } });
    fireEvent.change(boxes()[1], { target: { value: "22" } });
    rerender(
      <AdHocStartModal
        open
        studentId="s1"
        courseSurah={67}
        studentMemory={[row("s1", { surah: 67, ayah_end: 16, at: "2026-12-11T10:00:00Z" })]}
        {...base}
      />,
    );
    expect(values()).toEqual([20, 22]);
  });

  it("another سورة picked by hand starts at آية 1; back on the مقرر's سورة, after her stop again", () => {
    render(<AdHocStartModal open studentId="s1" courseSurah={67} studentMemory={memory} {...base} />);
    pickSurah(18);
    expect(values()).toEqual([1, 1]);
    expect(screen.getAllByTestId("adhoc-ayah-total")[0]).toHaveTextContent('recitations.fromAyahTotal:{"total":"١١٠"}');
    expect(screen.queryByTestId("adhoc-last-stop")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "recitations.backToCourseSurah" }));
    expect(values()).toEqual([15, 15]);
  });

  it("a free حلقة: no pre-fill, آية 1 as before, «من ٧» beside the boxes", () => {
    render(<AdHocStartModal open studentId="s1" courseSurah={null} studentMemory={memory} {...base} />);
    expect(values()).toEqual([1, 1]);
    expect(screen.getAllByTestId("adhoc-ayah-total")[0]).toHaveTextContent('recitations.fromAyahTotal:{"total":"٧"}');
    expect(screen.queryByTestId("adhoc-last-stop")).toBeNull();
  });
});
