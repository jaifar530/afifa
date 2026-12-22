// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-062: the delete dialog for a أميرة who still has حلقات. It reads
// `GET users/{id}/delete-preview`, speaks to the admin about her, lists her
// حلقات, offers «move» (default) and «delete» (super admin, no record, typed
// «حذف»), and sends `DELETE users/{id}` with `move_rooms_to` or
// `delete_rooms`.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

type Reply = { data: unknown };
let previewReply: () => Promise<Reply> = async () => ({ data: {} });
const get = vi.fn((url: string) => {
  if (url.endsWith("/delete-preview")) return previewReply();
  return Promise.reject({ isAxiosError: true, response: { status: 404, data: { error: "not_found" } } });
});
const request = vi.fn<(config: { method: string; url: string; params?: Record<string, string> }) => Promise<Reply>>(
  async () => ({ data: {} }),
);
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    request: (config: { method: string; url: string; params?: Record<string, string> }) => request(config),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length > 0 ? `${key} ${Object.values(opts).join(" | ")}` : key,
    i18n: { language: "ar", dir: () => "rtl" },
  }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));
vi.mock("../ui/select", () => ({
  FormSelect: ({
    value,
    onValueChange,
    options,
    id,
  }: {
    value: string;
    onValueChange: (v: string) => void;
    options: { value: string; label: string }[];
    id?: string;
  }) => (
    <select id={id} data-testid="move-to" value={value} onChange={(e) => onValueChange(e.target.value)}>
      <option value="">—</option>
      {options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  ),
}));

import ar from "../../i18n/locales/ar.json";
import en from "../../i18n/locales/en.json";
import { DeleteConfirmModal } from "./DeleteConfirmModal";

function room(over: Partial<Record<string, unknown>> = {}) {
  return {
    id: "r-1",
    name: "حلقات الفجر",
    is_active: true,
    students: 3,
    pending: 1,
    sessions_upcoming: 5,
    sessions_held: 0,
    recitations: 0,
    attendance: 0,
    certificates: 0,
    recordings: 0,
    google_events: 0,
    live: false,
    ...over,
  };
}

function preview(over: Partial<Record<string, unknown>> = {}) {
  const rooms = (over.rooms as ReturnType<typeof room>[] | undefined) ?? [room(), room({ id: "r-2", name: "مؤرشفة", is_active: false, students: 0, pending: 0, sessions_upcoming: 0 })];
  return {
    id: "t-1",
    name: "Teacher One",
    role: "teacher",
    rooms,
    totals: { ...room(), id: "", name: "", students: 3, pending: 1, sessions_upcoming: 5 },
    may_delete_rooms: true,
    delete_rooms_blockers: [],
    needs_super_admin: false,
    google_connected: false,
    candidates: [
      { id: "t-2", name: "Teacher Two", email: "two@example.org", role: "teacher", rooms: 1 },
      { id: "s-3", name: "Supervisor", email: "sup@example.org", role: "supervisor", rooms: 0 },
    ],
    ...over,
  };
}

function renderModal(onDeleted = () => {}) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <DeleteConfirmModal open userId="t-1" userName="Teacher One" onClose={() => {}} onDeleted={onDeleted} />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  get.mockClear();
  request.mockReset();
  request.mockImplementation(async () => ({ data: {} }));
});

describe("a أميرة with حلقات", () => {
  it("speaks to the admin about her and lists her حلقات", async () => {
    previewReply = async () => ({ data: preview() });
    renderModal();
    expect(await screen.findByText("users.deleteTeacher.intro 2")).toBeInTheDocument();
    expect(screen.getByText("users.deleteTeacher.title Teacher One")).toBeInTheDocument();
    expect(screen.getAllByTestId("delete-teacher-room")).toHaveLength(2);
    expect(screen.getByText("حلقات الفجر")).toBeInTheDocument();
    expect(screen.getByText("users.deleteTeacher.archived")).toBeInTheDocument();
    expect(screen.getByText("users.deleteTeacher.roomStats 3 | 1 | 5 | 0")).toBeInTheDocument();
    // Never the old wording addressed to the user herself.
    expect(screen.queryByText("errors.teacher_has_rooms")).toBeNull();
  });

  it("moves her حلقات by default, once a أميرة is chosen", async () => {
    previewReply = async () => ({ data: preview() });
    const onDeleted = vi.fn();
    renderModal(onDeleted);
    await screen.findByTestId("delete-teacher-choice");
    const move = screen.getByRole("radio", { name: /^users\.deleteTeacher\.move/ }) as HTMLInputElement;
    expect(move.checked).toBe(true);
    const submit = screen.getByRole("button", { name: "users.deleteTeacher.submitMove" });
    expect(submit).toBeDisabled();
    fireEvent.change(screen.getByTestId("move-to"), { target: { value: "t-2" } });
    expect(submit).toBeEnabled();
    fireEvent.click(submit);
    await waitFor(() => expect(request).toHaveBeenCalledTimes(1));
    expect(request.mock.calls[0][0]).toMatchObject({
      method: "delete",
      url: "users/t-1",
      params: { move_rooms_to: "t-2" },
    });
    await waitFor(() => expect(onDeleted).toHaveBeenCalled());
  });

  it("deletes her حلقات only after the word is typed, and shows what is lost", async () => {
    previewReply = async () => ({ data: preview() });
    renderModal();
    await screen.findByTestId("delete-teacher-choice");
    fireEvent.click(screen.getByRole("radio", { name: /^users\.deleteTeacher\.delete/ }));
    const loss = screen.getByTestId("delete-rooms-loss");
    expect(loss).toHaveTextContent("users.deleteTeacher.loseRooms 2");
    expect(loss).toHaveTextContent("users.deleteTeacher.loseUpcoming 5");
    expect(loss).toHaveTextContent("users.deleteTeacher.loseEnrolments 4");
    const submit = screen.getByRole("button", { name: "users.deleteTeacher.submitDelete" });
    expect(submit).toBeDisabled();
    const word = screen.getByLabelText(/users.deleteTeacher.typeToConfirm/);
    fireEvent.change(word, { target: { value: "something" } });
    expect(submit).toBeDisabled();
    fireEvent.change(word, { target: { value: "users.deleteTeacher.confirmWord" } });
    expect(submit).toBeEnabled();
    fireEvent.click(submit);
    await waitFor(() => expect(request).toHaveBeenCalledTimes(1));
    expect(request.mock.calls[0][0]).toMatchObject({ url: "users/t-1", params: { delete_rooms: "true" } });
  });

  it("blocks delete when her حلقات hold a record, and says why", async () => {
    previewReply = async () => ({ data: preview({ delete_rooms_blockers: ["certificates", "attendance"] }) });
    renderModal();
    await screen.findByTestId("delete-teacher-choice");
    const del = screen.getByRole("radio", { name: /^users\.deleteTeacher\.delete/ }) as HTMLInputElement;
    expect(del.disabled).toBe(true);
    expect(screen.getByTestId("delete-rooms-blocked")).toHaveTextContent(
      "users.deleteTeacher.blockers.certificates، users.deleteTeacher.blockers.attendance",
    );
  });

  it("offers delete to the super admin only", async () => {
    previewReply = async () => ({ data: preview({ may_delete_rooms: false }) });
    renderModal();
    await screen.findByTestId("delete-teacher-choice");
    expect((screen.getByRole("radio", { name: /^users\.deleteTeacher\.delete/ }) as HTMLInputElement).disabled).toBe(true);
    expect(screen.getByText("users.deleteTeacher.errors.delete_rooms_forbidden")).toBeInTheDocument();
  });

  it("tells platform staff when only the super admin may delete her", async () => {
    previewReply = async () => ({ data: preview({ needs_super_admin: true }) });
    renderModal();
    expect(await screen.findByText("users.deleteTeacher.needsSuperAdmin")).toBeInTheDocument();
    expect(screen.queryByTestId("delete-teacher-choice")).toBeNull();
    expect(screen.getByRole("button", { name: "users.deleteTeacher.submitMove" })).toBeDisabled();
  });

  it("waits while a حلقة of hers runs", async () => {
    previewReply = async () => ({ data: preview({ rooms: [room({ live: true })] }) });
    renderModal();
    expect(await screen.findByText("users.deleteTeacher.live")).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("users.deleteTeacher.errors.teacher_session_live");
    expect(screen.getByRole("button", { name: "users.deleteTeacher.submitMove" })).toBeDisabled();
  });

  it("notes the Google events left in her calendar", async () => {
    previewReply = async () => ({ data: preview({ google_connected: true }) });
    renderModal();
    expect(await screen.findByText("users.deleteTeacher.google")).toBeInTheDocument();
  });

  it("shows the server's refusal in the admin's words", async () => {
    previewReply = async () => ({ data: preview() });
    request.mockImplementation(async () => {
      throw {
        isAxiosError: true,
        response: {
          status: 409,
          data: { error: "teacher_time_clash", series_name: "حلقات العصر", moving_series_name: "حلقات الفجر" },
        },
      };
    });
    renderModal();
    await screen.findByTestId("delete-teacher-choice");
    fireEvent.change(screen.getByTestId("move-to"), { target: { value: "t-2" } });
    fireEvent.click(screen.getByRole("button", { name: "users.deleteTeacher.submitMove" }));
    expect(
      await screen.findByText("users.deleteTeacher.errors.teacher_time_clash حلقات الفجر | حلقات العصر"),
    ).toBeInTheDocument();
  });
});

describe("an account with no حلقات", () => {
  it("is deleted as before, with no parameters", async () => {
    previewReply = async () => ({ data: preview({ role: "student", rooms: [], candidates: [] }) });
    renderModal();
    const button = await screen.findByRole("button", { name: "common.delete" });
    await waitFor(() => expect(button).toBeEnabled());
    expect(screen.getByText("users.deleteConfirm Teacher One")).toBeInTheDocument();
    fireEvent.click(button);
    await waitFor(() => expect(request).toHaveBeenCalledTimes(1));
    expect(request.mock.calls[0][0]).toMatchObject({ method: "delete", url: "users/t-1", params: {} });
  });

  it("falls back to the plain dialog when the preview fails", async () => {
    previewReply = async () => {
      throw { isAxiosError: true, response: { status: 500, data: { error: "server_error" } } };
    };
    renderModal();
    const button = await screen.findByRole("button", { name: "common.delete" });
    await waitFor(() => expect(button).toBeEnabled());
  });
});

describe("AF-062 review fixes", () => {
  it("offers a retry when the preview fails", async () => {
    let calls = 0;
    previewReply = async () => {
      calls += 1;
      if (calls === 1) throw { isAxiosError: true, response: { status: 500, data: { error: "server_error" } } };
      return { data: preview() };
    };
    renderModal();
    expect(await screen.findByTestId("delete-preview-failed")).toHaveTextContent("users.deleteTeacher.loadFailed");
    fireEvent.click(screen.getByRole("button", { name: "users.deleteTeacher.retry" }));
    expect(await screen.findByTestId("delete-teacher-choice")).toBeInTheDocument();
  });

  it("names a teaching مشرفة الأميرات by her role", async () => {
    previewReply = async () => ({ data: preview({ role: "supervisor" }) });
    renderModal();
    expect(await screen.findByText("users.deleteTeacher.introSupervisor 2")).toBeInTheDocument();
    expect(screen.getByText("users.deleteTeacher.titleSupervisor Teacher One")).toBeInTheDocument();
  });

  it("names a teaching مشرفة المنصة by her role (AF-065)", async () => {
    previewReply = async () => ({ data: preview({ role: "platform_staff" }) });
    renderModal();
    expect(await screen.findByText("users.deleteTeacher.introPlatformStaff 2")).toBeInTheDocument();
    expect(screen.getByText("users.deleteTeacher.titlePlatformStaff Teacher One")).toBeInTheDocument();
    for (const [lang, name] of [
      [ar, "مشرفة المنصة"],
      [en, "platform staff member"],
    ] as const) {
      expect(lang.users.deleteTeacher.titlePlatformStaff).toContain(name);
      expect(lang.users.deleteTeacher.introPlatformStaff).toContain("{{count}}");
    }
  });
});
