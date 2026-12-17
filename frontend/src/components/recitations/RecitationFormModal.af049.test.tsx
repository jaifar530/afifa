// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W3 (T1, D11): «إضافة تلاوة» opens on the مقرر's سورة for a NEW
// recitation, آية 1 to 1, with the pinned group; a free series opens as before
// on سورة 1; an edit keeps the row's own سورة; on the general «سجل التلاوات»
// form the default follows the series she picks unless she changed the سورة by
// hand.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import type { RecitationPublic } from "../../types";
import { RecitationFormModal } from "./RecitationFormModal";

const createMutate = vi.fn();
const updateMutate = vi.fn();
let roomsData: unknown[] = [];

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length > 0 ? `${key}:${JSON.stringify(opts)}` : key,
    i18n: { language: "ar" },
  }),
}));

vi.mock("../../stores/authStore", () => ({
  useAuthStore: (sel: (s: unknown) => unknown) => sel({ user: { id: "t1", role: "teacher", permissions: [] } }),
}));

vi.mock("../../data/rooms", () => ({
  useRoomsList: (_key: string, _f: unknown, opts?: { select?: (items: unknown[]) => unknown[] }) => ({
    data: opts?.select ? opts.select(roomsData) : roomsData,
  }),
  useTeacherScopedStudents: () => ({ data: [{ id: "s1", name: "مريم" }] }),
  useRoomSessionsList: () => ({ data: [] }),
}));

vi.mock("../../data/recitations", () => ({
  useCreateRecitationFromForm: () => ({ mutate: createMutate, isPending: false }),
  useUpdateRecitationFromForm: () => ({ mutate: updateMutate, isPending: false }),
}));

vi.mock("./AyahRangeAudioButton", () => ({ AyahRangeAudioButton: () => null }));

// The Radix select only mounts its options when open; a plain select is enough here.
vi.mock("../ui/select", () => ({
  FormSelect: ({
    id,
    value,
    onValueChange,
    options,
    disabled,
  }: {
    id?: string;
    value: string;
    onValueChange: (v: string) => void;
    options: { value: string; label: string }[];
    disabled?: boolean;
  }) => (
    <select id={id} data-testid={id} value={value} disabled={disabled} onChange={(e) => onValueChange(e.target.value)}>
      {options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  ),
}));

function room(id: string, course_surah: number | null | undefined) {
  return { id, name: `room ${id}`, teacher_id: "t1", riwaya: "hafs", course_surah };
}

/** The picker's trigger (the only button announcing a listbox). */
function surahTrigger() {
  return screen.getByRole("button", { expanded: false, name: (n) => /^\d+\. /.test(n) });
}

function rec(over: Partial<RecitationPublic>): RecitationPublic {
  return {
    id: "rec1",
    student_id: "s1",
    room_id: "rC",
    session_id: null,
    surah: 2,
    ayah_start: 5,
    ayah_end: 7,
    grade: null,
    teacher_notes: null,
    riwaya: "hafs",
    ...over,
  } as RecitationPublic;
}

beforeEach(() => {
  createMutate.mockReset();
  updateMutate.mockReset();
  roomsData = [room("rC", 67), room("rF", null)];
});

describe("RecitationFormModal: the مقرر's سورة (AF-049)", () => {
  it("opens a NEW recitation in a series of سورة الملك on الملك, آية 1 to 1, pinned", () => {
    render(
      <RecitationFormModal
        open
        mode="create"
        recitation={null}
        defaultStudentId="s1"
        defaultRoomId="rC"
        defaultRoomName="room rC"
        onClose={() => {}}
        onSaved={() => {}}
      />,
    );
    expect(surahTrigger()).toHaveTextContent(/^67\. /);
    expect(surahTrigger()).toHaveTextContent("recitations.courseSurahMark");
    expect(screen.getByTestId("rec-ayah-start")).toHaveValue("1");
    expect(screen.getByTestId("rec-ayah-end")).toHaveValue("1");

    fireEvent.click(surahTrigger());
    const [pinnedGroup] = screen.getAllByRole("group");
    expect(pinnedGroup).toHaveAccessibleName("recitations.courseSurah");
    expect(within(pinnedGroup).getByRole("option")).toHaveTextContent(/^67\. /);

    fireEvent.submit(screen.getByTestId("rec-ayah-start").closest("form")!);
    expect(createMutate).toHaveBeenCalledWith(
      expect.objectContaining({ surah: 67, ayah_start: 1, ayah_end: 1, room_id: "rC", student_id: "s1" }),
    );
  });

  it("uses the سورة passed by the page before the rooms list loads", () => {
    roomsData = [];
    render(
      <RecitationFormModal
        open
        mode="create"
        recitation={null}
        defaultStudentId="s1"
        defaultRoomId="rC"
        courseSurah={67}
        onClose={() => {}}
        onSaved={() => {}}
      />,
    );
    expect(surahTrigger()).toHaveTextContent(/^67\. /);
  });

  it("opens a free series on سورة 1 with no pinned group, as before", () => {
    render(
      <RecitationFormModal
        open
        mode="create"
        recitation={null}
        defaultStudentId="s1"
        defaultRoomId="rF"
        onClose={() => {}}
        onSaved={() => {}}
      />,
    );
    expect(surahTrigger()).toHaveTextContent(/^1\. /);
    fireEvent.click(surahTrigger());
    expect(screen.queryByRole("group")).toBeNull();
  });

  it("picks up the سورة when it arrives after the form was mounted closed", () => {
    roomsData = [];
    const props = {
      mode: "create" as const,
      recitation: null,
      defaultStudentId: "s1",
      defaultRoomId: "rC",
      onClose: () => {},
      onSaved: () => {},
    };
    const { rerender } = render(<RecitationFormModal open={false} {...props} />);
    roomsData = [room("rC", 67)];
    rerender(<RecitationFormModal open={false} {...props} />);
    rerender(<RecitationFormModal open {...props} />);
    expect(surahTrigger()).toHaveTextContent(/^67\. /);
  });

  it("an edit keeps the row's own سورة and آيات", () => {
    render(
      <RecitationFormModal
        open
        mode="edit"
        recitation={rec({ surah: 2, ayah_start: 5, ayah_end: 7, room_id: "rC" })}
        onClose={() => {}}
        onSaved={() => {}}
      />,
    );
    expect(surahTrigger()).toHaveTextContent(/^2\. /);
    expect(screen.getByTestId("rec-ayah-start")).toHaveValue("5");
    expect(screen.getByTestId("rec-ayah-end")).toHaveValue("7");
    // Not blocked: only a quiet line with the way back.
    expect(screen.getByRole("button", { name: "recitations.backToCourseSurah" })).toBeInTheDocument();
  });

  it("general form: the default follows the series she picks", () => {
    render(
      <RecitationFormModal open mode="create" recitation={null} defaultStudentId="s1" onClose={() => {}} onSaved={() => {}} />,
    );
    expect(surahTrigger()).toHaveTextContent(/^1\. /);
    const roomSelect = screen.getAllByRole("combobox").find((el) =>
      Array.from((el as HTMLSelectElement).options).some((o) => o.value === "rC"),
    )!;
    fireEvent.change(roomSelect, { target: { value: "rC" } });
    expect(surahTrigger()).toHaveTextContent(/^67\. /);
    fireEvent.change(roomSelect, { target: { value: "rF" } });
    expect(surahTrigger()).toHaveTextContent(/^1\. /);
  });

  it("general form: آيات she set on the default سورة are not overwritten by the series", () => {
    render(
      <RecitationFormModal open mode="create" recitation={null} defaultStudentId="s1" onClose={() => {}} onSaved={() => {}} />,
    );
    // الفاتحة 1-7, set before the series (the سورة itself left on its default).
    fireEvent.change(screen.getByTestId("rec-ayah-end"), { target: { value: "7" } });
    const roomSelect = screen.getAllByRole("combobox").find((el) =>
      Array.from((el as HTMLSelectElement).options).some((o) => o.value === "rC"),
    )!;
    fireEvent.change(roomSelect, { target: { value: "rC" } });
    expect(surahTrigger()).toHaveTextContent(/^1\. /);
    expect(screen.getByTestId("rec-ayah-end")).toHaveValue("7");
    // She is told it is outside the مقرر's سورة, not stopped.
    expect(screen.getByRole("button", { name: "recitations.backToCourseSurah" })).toBeInTheDocument();
  });

  it("general form: a سورة she changed by hand is not overwritten by the series", () => {
    render(
      <RecitationFormModal open mode="create" recitation={null} defaultStudentId="s1" onClose={() => {}} onSaved={() => {}} />,
    );
    fireEvent.click(surahTrigger());
    fireEvent.click(screen.getAllByRole("option").find((o) => /^18\. /.test(o.textContent ?? ""))!);
    const roomSelect = screen.getAllByRole("combobox").find((el) =>
      Array.from((el as HTMLSelectElement).options).some((o) => o.value === "rC"),
    )!;
    fireEvent.change(roomSelect, { target: { value: "rC" } });
    expect(surahTrigger()).toHaveTextContent(/^18\. /);
    // The pinned group is offered all the same.
    fireEvent.click(surahTrigger());
    expect(screen.getAllByRole("group")[0]).toHaveAccessibleName("recitations.courseSurah");
  });
});
