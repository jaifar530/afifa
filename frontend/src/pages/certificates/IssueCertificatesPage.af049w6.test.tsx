// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (A5): in a course series the الإنجاز box starts on the server's
// `achievement_default` (B3) with «مقترح من المقرر، ويمكنكِ تعديله.»; a typed
// text wins; a free series has no pre-fill. A template printing the مقرر's
// fields says when they stay empty (a free series; «سورة المقرر» in a مقرر
// with no سورة). AF-047's hand-over flow is untouched (its tests unchanged).

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { AxiosError, AxiosHeaders } from "axios";
import { useAuthStore } from "../../stores/authStore";
import type { User } from "../../types";

function axiosError(status: number, data: unknown) {
  return new AxiosError("x", "ERR", undefined, undefined, {
    status,
    statusText: "",
    headers: {},
    config: { headers: new AxiosHeaders() },
    data,
  });
}

let placeholders: string[] = ["student_full_name", "achievement"];
let room: Record<string, unknown> = { id: "r-1", name: "سلسلة الأحد", course_id: "c1", course_surah: 67 };
let achievementDefault: string | null = "حفظ سورة الملك";

const get = vi.fn<(url: string, opts?: { params?: Record<string, unknown> }) => Promise<{ data: unknown }>>(async (url) => {
  if (url === "certificate-templates") {
    return {
      data: [
        { id: "tpl-1", name: "Completion", kind: "memorization", status: "published", teachers_can_issue: true, version: 1, issued_count: 0, updated_at: "", placeholders },
      ],
    };
  }
  if (url === "rooms") return { data: { items: [room], total: 1, limit: 200, offset: 0 } };
  if (url === "certificates/issue-candidates") {
    return {
      data: [
        { id: "s-1", full_name: "Student One", short_name: "S1", name_parts_pending: false, existing: [], achievement_default: achievementDefault },
        { id: "s-2", full_name: "Student Two", short_name: "S2", name_parts_pending: false, existing: [], achievement_default: achievementDefault },
      ],
    };
  }
  return { data: [] };
});
const post = vi.fn<(url: string, body?: unknown) => Promise<{ data: unknown }>>();
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: { params?: Record<string, unknown> }) => get(url, opts),
    post: (url: string, body?: unknown) => post(url, body),
  },
  getApiBaseUrl: () => "/api",
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { IssueCertificatesPage } from "./IssueCertificatesPage";

function renderPage() {
  useAuthStore.setState({
    user: { id: "t-1", name: "T", email: "t@example.com", role: "teacher", permissions: ["certificates_issue"] } as User,
  });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/certificates/issue?room_id=r-1"]}>
        <IssueCertificatesPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

async function toStudents() {
  renderPage();
  fireEvent.click(await screen.findByRole("radio", { name: /Completion/ }));
  fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
  await screen.findByTestId("issue-row-s-2");
}

async function toDetails() {
  await toStudents();
  fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
  return screen.findByTestId("issue-achievement");
}

async function issue() {
  fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
  await screen.findByTestId("issue-summary");
  fireEvent.click(screen.getByRole("button", { name: "certificates.issue.issue" }));
  await screen.findByTestId("issue-done");
  return post.mock.calls.filter(([url]) => url === "certificates").map(([, b]) => b as Record<string, unknown>)[0]!;
}

describe("IssueCertificatesPage, the الإنجاز pre-fill and the مقرر's fields (AF-049 A5)", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockReset();
    post.mockImplementation(async (url) => {
      if (url === "certificates/preview") throw axiosError(404, { error: "not_found" });
      if (url === "certificates") return { data: [{ id: "c-1", serial: "AF-AAAAA-11111", printed_name: "Student One", released_at: null }] };
      return { data: null };
    });
    placeholders = ["student_full_name", "achievement"];
    room = { id: "r-1", name: "سلسلة الأحد", course_id: "c1", course_surah: 67 };
    achievementDefault = "حفظ سورة الملك";
  });

  it("a course series: the box holds «حفظ سورة الملك» with the note, and it is sent as is", async () => {
    const box = await toDetails();
    expect(box).toHaveValue("حفظ سورة الملك");
    expect(screen.getByTestId("issue-achievement-suggested")).toHaveTextContent("certificates.issue.achievementSuggested");
    // Required by the template, and already met.
    expect(screen.queryByText("certificates.issue.fieldRequired")).toBeNull();
    const body = await issue();
    expect(body).toMatchObject({ achievement: "حفظ سورة الملك", room_id: "r-1", release: false });
  });

  it("a typed الإنجاز wins: the note goes and the typed text is sent", async () => {
    const box = await toDetails();
    fireEvent.change(box, { target: { value: "حفظ جزء عمّ" } });
    expect(screen.queryByTestId("issue-achievement-suggested")).toBeNull();
    const body = await issue();
    expect(body.achievement).toBe("حفظ جزء عمّ");
  });

  it("a free series (no default): an empty box, no note, no الإنجاز sent", async () => {
    room = { id: "r-1", name: "حلقة حرة", course_id: null, course_surah: null };
    achievementDefault = null;
    placeholders = ["student_full_name"];
    const box = await toDetails();
    expect(box).toHaveValue("");
    expect(screen.queryByTestId("issue-achievement-suggested")).toBeNull();
    const body = await issue();
    expect(body.achievement).toBeUndefined();
  });

  it("a template printing the مقرر's fields in a free series: «… فتبقى فارغة.»", async () => {
    room = { id: "r-1", name: "حلقة حرة", course_id: null, course_surah: null };
    achievementDefault = null;
    placeholders = ["student_full_name", "course_name", "academic_year"];
    await toStudents();
    expect(screen.getByTestId("issue-course-note")).toHaveTextContent("certificates.issue.courseFieldsEmpty");
  });

  it("«سورة المقرر» in a مقرر with no سورة: its own note; with a سورة, none", async () => {
    room = { id: "r-1", name: "سلسلة الأحد", course_id: "c1", course_surah: null };
    achievementDefault = null;
    placeholders = ["student_full_name", "course_surah"];
    await toStudents();
    expect(screen.getByTestId("issue-course-note")).toHaveTextContent("certificates.issue.courseSurahEmpty");
  });

  it("a course series with a سورة and the three fields: no note", async () => {
    placeholders = ["student_full_name", "course_name", "course_surah", "academic_year"];
    await toStudents();
    expect(screen.queryByTestId("issue-course-note")).toBeNull();
  });
});
