// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-052 fix 5: «من آية» follows her place in the مقرر's سورة even when her
// newest recitation in the series is of another سورة. The server's
// `surah_last_stop` gives that place; with the key absent (an older server)
// the turn starts as before (AF-049 T3).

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

const at = "2026-12-10T10:00:00Z";
const row = (
  student_id: string,
  last_stop: StudentMemoryRow["last_stop"],
  extra: Partial<StudentMemoryRow> = {},
): StudentMemoryRow => ({
  student_id,
  student_name: student_id,
  last_stop,
  recurring_error: null,
  next_target: null,
  ...extra,
});

const memory: StudentMemoryRow[] = [
  // Newest stop in البقرة, her place in الملك at 12.
  row("outside", { surah: 2, ayah_end: 20, at }, { surah_last_stop: { surah: 67, ayah_end: 12, at } }),
  // The same row from an older server (no key).
  row("old", { surah: 2, ayah_end: 20, at }),
  // The server says null: nothing in the سورة yet.
  row("none", { surah: 2, ayah_end: 20, at }, { surah_last_stop: null }),
  // Newest stop in the سورة: `last_stop` is used.
  row("inside", { surah: 67, ayah_end: 7, at }, { surah_last_stop: { surah: 67, ayah_end: 7, at } }),
  // Her place in the سورة is its last آية: آية 1.
  row("done", { surah: 2, ayah_end: 5, at }, { surah_last_stop: { surah: 67, ayah_end: 30, at } }),
];

const values = () => screen.getAllByRole("spinbutton").map((b) => (b as HTMLInputElement).valueAsNumber);

beforeEach(() => startMutate.mockReset());

describe("AdHocStartModal: her place in the سورة when the newest stop is outside it (AF-052)", () => {
  it("starts after the in-سورة stop, names it in the hint, and sends it", () => {
    render(<AdHocStartModal open studentId="outside" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([13, 13]);
    expect(screen.getByTestId("adhoc-last-stop")).toHaveTextContent('recitations.fromAyahLastStop:{"ayah":"١٢"}');
    fireEvent.click(screen.getByRole("button", { name: "liveSession.actionGiveMic" }));
    expect(startMutate).toHaveBeenCalledWith(
      expect.objectContaining({ studentId: "outside", surahNum: 67, ayahStart: 13, ayahEnd: 13 }),
    );
  });

  it("with the key absent (an older server) or null: آية 1 and no hint, as before", () => {
    const { rerender } = render(<AdHocStartModal open studentId="old" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([1, 1]);
    expect(screen.queryByTestId("adhoc-last-stop")).toBeNull();
    rerender(<AdHocStartModal open={false} studentId={null} courseSurah={67} studentMemory={memory} {...base} />);
    rerender(<AdHocStartModal open studentId="none" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([1, 1]);
    expect(screen.queryByTestId("adhoc-last-stop")).toBeNull();
  });

  it("a newest stop inside the سورة still wins; a place at the سورة's end gives آية 1", () => {
    const { rerender } = render(<AdHocStartModal open studentId="inside" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([8, 8]);
    expect(screen.getByTestId("adhoc-last-stop")).toHaveTextContent('recitations.fromAyahLastStop:{"ayah":"٧"}');
    rerender(<AdHocStartModal open={false} studentId={null} courseSurah={67} studentMemory={memory} {...base} />);
    rerender(<AdHocStartModal open studentId="done" courseSurah={67} studentMemory={memory} {...base} />);
    expect(values()).toEqual([1, 1]);
    expect(screen.queryByTestId("adhoc-last-stop")).toBeNull();
  });

  it("a free حلقة ignores both stops", () => {
    render(<AdHocStartModal open studentId="outside" courseSurah={null} studentMemory={memory} {...base} />);
    expect(values()).toEqual([1, 1]);
    expect(screen.queryByTestId("adhoc-last-stop")).toBeNull();
  });
});
