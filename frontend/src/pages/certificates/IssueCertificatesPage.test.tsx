// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the issue flow. A student whose four-part name is incomplete is
// disabled and left out; the others are ticked. The confirm step counts the
// e-mails, «إصدار دون إرسال بريد» sends none, and a `409
// certificate_duplicate` asks again and resends with `force`. AF-047: the
// hand-over choice (held by default), the أميرة's note, the 40-mail rule.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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

const get = vi.fn<(url: string, opts?: { params?: Record<string, unknown> }) => Promise<{ data: unknown }>>(
  async (url) => {
    if (url === "certificate-templates") {
      return {
        data: [
          { id: "tpl-1", name: "Completion", kind: "completion", status: "published", teachers_can_issue: true, version: 1, issued_count: 0, updated_at: "" },
          { id: "tpl-2", name: "Draft one", kind: "completion", status: "draft", teachers_can_issue: true, version: 1, issued_count: 0, updated_at: "" },
        ],
      };
    }
    if (url === "rooms") return { data: { items: [{ id: "r-1", name: "Halaqah One" }], total: 1, limit: 200, offset: 0 } };
    if (url === "certificates/issue-candidates") {
      return {
        data: [
          { id: "s-1", full_name: "Student Complete", short_name: "S1", name_parts_pending: false, existing: [] },
          { id: "s-2", full_name: "Student Pending", short_name: "S2", name_parts_pending: true, existing: [] },
          {
            id: "s-3",
            full_name: "Student Again",
            short_name: "S3",
            name_parts_pending: false,
            existing: [{ id: "c-0", serial: "AF-OLD00-00001", issued_on: "2026-11-01", status: "issued" }],
          },
        ],
      };
    }
    return { data: [] };
  },
);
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

/** AF-047: a teacher issues only (her certificates are held); a supervisor also hands over. */
function renderPage(permissions: string[] = ["certificates_issue"]) {
  useAuthStore.setState({
    user: { id: "t-1", name: "T", email: "t@example.com", role: "teacher", permissions } as User,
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
  fireEvent.click(await screen.findByRole("radio", { name: /Completion/ }));
  // Draft templates are not offered.
  expect(screen.queryByText("Draft one")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
  return screen.findByTestId("issue-row-s-2");
}

describe("IssueCertificatesPage", () => {
  // AF-024 phase D (D36): an attendance template in a course series shows each
  // student's share of the confirmed حلقات; one below the مقرر's share starts
  // unticked, and open sheets are announced.
  it("shows the attendance share and leaves a student below it unticked", async () => {
    get.mockImplementation(async (url) => {
      if (url === "certificate-templates") {
        return {
          data: [{ id: "tpl-1", name: "Completion", kind: "attendance", status: "published", teachers_can_issue: true, version: 1, issued_count: 0, updated_at: "" }],
        };
      }
      if (url === "rooms") return { data: { items: [{ id: "r-1", name: "Halaqah One" }], total: 1, limit: 200, offset: 0 } };
      if (url === "certificates/issue-candidates") {
        const share = (attended: number, eligible: boolean) => ({
          attended, counted: 4, percent: attended * 25, required: 75, eligible, open_sessions: 1,
          // AF-024 phase E: the open sheet itself, linked from the notice.
          open_list: [{ id: "sess-9", sequence_no: 5, title: null, scheduled_at: "2027-02-07T16:00:00Z" }],
        });
        return {
          data: [
            { id: "s-1", full_name: "Student Good", short_name: "S1", name_parts_pending: false, existing: [], attendance: share(3, true) },
            { id: "s-2", full_name: "Student Low", short_name: "S2", name_parts_pending: false, existing: [], attendance: share(2, false) },
          ],
        };
      }
      return { data: [] };
    });
    renderPage();
    await toStudents();
    expect(screen.getByTestId("issue-attendance-s-1")).toHaveTextContent("certificates.issue.attendanceShare 3 | 4 | 75");
    expect(screen.getByTestId("issue-attendance-s-2")).toHaveTextContent("certificates.issue.attendanceBelow 75");
    expect(within(screen.getByTestId("issue-row-s-1")).getByRole("checkbox")).toBeChecked();
    expect(within(screen.getByTestId("issue-row-s-2")).getByRole("checkbox")).not.toBeChecked();
    expect(screen.getByTestId("issue-attendance-open")).toHaveTextContent("certificates.issue.attendanceOpen 1");
    const open = within(screen.getByTestId("issue-open-list")).getByRole("link");
    expect(open).toHaveAttribute("href", "/sessions/sess-9/attendance");
    expect(open).toHaveTextContent("courses.sessionN 5");
    // Back to the default answers of `vi.fn` for the next tests.
    get.mockReset();
  });

  beforeEach(() => {
    get.mockClear();
    post.mockReset();
  });

  it("disables a student whose four-part name is incomplete and ticks the others", async () => {
    renderPage();
    const pendingRow = await toStudents();
    const pendingBox = within(pendingRow).getByRole("checkbox");
    expect(pendingBox).toBeDisabled();
    expect(pendingBox).not.toBeChecked();
    expect(within(pendingRow).getByText("certificates.issue.namePending")).toBeInTheDocument();
    expect(within(screen.getByTestId("issue-row-s-1")).getByRole("checkbox")).toBeChecked();
    expect(within(screen.getByTestId("issue-row-s-3")).getByRole("checkbox")).toBeChecked();
    expect(screen.getByText("certificates.issue.alreadyHas \u2066AF-OLD00-00001\u2069")).toBeInTheDocument();
    expect(screen.getByText("certificates.issue.selectedCount 2")).toBeInTheDocument();
    // The candidates were asked for the chosen template and the room from the room page.
    const call = get.mock.calls.find(([url]) => url === "certificates/issue-candidates");
    expect(call?.[1]?.params).toEqual({ template_id: "tpl-1", room_id: "r-1" });
    // «تحديد الكل» never ticks the pending row.
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.selectNone" }));
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.selectAll" }));
    expect(pendingBox).not.toBeChecked();
  });

  it("issues without e-mail, asks again on a duplicate and resends with force (handed over now)", async () => {
    post.mockImplementation(async (url, body) => {
      if (url === "certificates/preview") throw axiosError(404, { error: "not_found" });
      if (url === "certificates") {
        const b = body as { force?: boolean };
        if (!b.force) throw axiosError(409, { error: "certificate_duplicate", students: ["s-1"] });
        return {
          data: [
            { id: "c-1", serial: "AF-AAAAA-11111", printed_name: "Student Complete", released_at: "2026-12-16T00:00:00Z" },
            { id: "c-3", serial: "AF-BBBBB-22222", printed_name: "Student Again", released_at: "2026-12-16T00:00:00Z" },
          ],
        };
      }
      return { data: null };
    });
    renderPage(["certificates_issue", "certificates_release"]);
    await toStudents();
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
    // Details: today's date and its Hijri date are filled in.
    expect(screen.getByLabelText("certificates.issue.hijriYear")).not.toHaveValue("");
    fireEvent.change(screen.getByPlaceholderText("certificates.issue.achievementPlaceholder"), {
      target: { value: "Juz Amma" },
    });
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));

    expect(await screen.findByTestId("issue-summary")).toHaveTextContent("certificates.issue.summary 2");
    // AF-047: «لاحقًا» is the default; the e-mail choice appears with «الآن».
    expect(screen.getByTestId("issue-release-later")).toBeChecked();
    expect(screen.queryByTestId("issue-email-count")).toBeNull();
    fireEvent.click(screen.getByTestId("issue-release-now"));
    expect(screen.getByTestId("issue-email-count")).toHaveTextContent("certificates.issue.emailCount 2");
    // No issue preview for a teacher on this server: the step says so and issuing still works.
    expect(await screen.findByText("certificates.issue.previewUnavailable")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("checkbox", { name: "certificates.issue.noEmail" }));
    expect(screen.getByTestId("issue-email-count")).toHaveTextContent("certificates.issue.emailCount 0");

    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.issue" }));
    expect(await screen.findByTestId("issue-duplicate")).toHaveTextContent("certificates.issue.duplicateBody");
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.duplicateConfirm" }));
    expect(await screen.findByTestId("issue-done")).toHaveTextContent("certificates.issue.doneBody 2");

    const issues = post.mock.calls.filter(([url]) => url === "certificates");
    expect(issues).toHaveLength(2);
    const [first, second] = issues.map(([, body]) => body as Record<string, unknown>);
    expect(first).toMatchObject({
      template_id: "tpl-1",
      room_id: "r-1",
      achievement: "Juz Amma",
      send_email: false,
      release: true,
      students: [{ id: "s-1" }, { id: "s-3" }],
    });
    expect(first!.force).toBeUndefined();
    expect(second).toMatchObject({ force: true, send_email: false, release: true });
    expect((first!.hijri as { y: number }).y).toBeGreaterThanOrEqual(1400);
    await waitFor(() => expect(screen.getByRole("link", { name: "AF-AAAAA-11111" })).toHaveAttribute("href", "/c/AF-AAAAA-11111"));
  });

  // AF-047 (plan 3.2): held by default; no e-mail is asked for a held certificate.
  it("issues held by default and says so, with a link to the held list", async () => {
    post.mockImplementation(async (url) => {
      if (url === "certificates/preview") throw axiosError(404, { error: "not_found" });
      if (url === "certificates") {
        return { data: [{ id: "c-1", serial: "AF-AAAAA-11111", printed_name: "Student Complete", released_at: null }] };
      }
      return { data: null };
    });
    renderPage(["certificates_issue", "certificates_release"]);
    await toStudents();
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
    fireEvent.change(screen.getByPlaceholderText("certificates.issue.achievementPlaceholder"), {
      target: { value: "Juz Amma" },
    });
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
    expect(await screen.findByTestId("issue-release")).toBeInTheDocument();
    expect(screen.getByTestId("issue-held-note")).toHaveTextContent("certificates.issue.heldNoEmail");
    expect(screen.queryByRole("checkbox", { name: "certificates.issue.noEmail" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.issue" }));
    expect(await screen.findByTestId("issue-done-body")).toHaveTextContent("certificates.issue.doneHeld 1");
    expect(screen.getByTestId("issue-view-held")).toHaveAttribute("href", "/certificates?tab=issued&released=false");
    const [body] = post.mock.calls.filter(([url]) => url === "certificates").map(([, b]) => b as Record<string, unknown>);
    expect(body).toMatchObject({ release: false, send_email: false });
  });

  // AF-047: an أميرة never hands over: no choice, a note, and `release: false`.
  it("gives an أميرة no hand-over choice", async () => {
    post.mockImplementation(async (url) => {
      if (url === "certificates/preview") throw axiosError(404, { error: "not_found" });
      if (url === "certificates") return { data: [{ id: "c-1", serial: "AF-AAAAA-11111", printed_name: "S", released_at: null }] };
      return { data: null };
    });
    renderPage(["certificates_issue"]);
    await toStudents();
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
    fireEvent.change(screen.getByPlaceholderText("certificates.issue.achievementPlaceholder"), {
      target: { value: "Juz Amma" },
    });
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
    expect(await screen.findByTestId("issue-teacher-note")).toHaveTextContent("certificates.issue.teacherNote");
    expect(screen.queryByTestId("issue-release")).toBeNull();
    expect(screen.queryByTestId("issue-release-now")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.issue" }));
    expect(await screen.findByTestId("issue-done-body")).toHaveTextContent("certificates.issue.doneHeld 1");
    // She cannot hand over, so the success page links to the plain list.
    expect(screen.queryByTestId("issue-view-held")).toBeNull();
    const [body] = post.mock.calls.filter(([url]) => url === "certificates").map(([, b]) => b as Record<string, unknown>);
    expect(body).toMatchObject({ release: false, send_email: false });
  });

  // AF-047 (plan 3.4): with «الآن», more than 40 waiting e-mails lock the box.
  it("locks the e-mail when the 40-mail limit would be passed", async () => {
    get.mockImplementation(async (url) => {
      if (url === "certificates") {
        return { data: { items: [], total: 0, page: 1, per_page: 1, certificate_emails_waiting: 39, certificate_email_limit: 40 } };
      }
      if (url === "certificate-templates") {
        return {
          data: [{ id: "tpl-1", name: "Completion", kind: "completion", status: "published", teachers_can_issue: true, version: 1, issued_count: 0, updated_at: "" }],
        };
      }
      if (url === "rooms") return { data: { items: [{ id: "r-1", name: "Halaqah One" }], total: 1, limit: 200, offset: 0 } };
      if (url === "certificates/issue-candidates") {
        return {
          data: [
            { id: "s-1", full_name: "Student Complete", short_name: "S1", name_parts_pending: false, existing: [] },
            { id: "s-3", full_name: "Student Again", short_name: "S3", name_parts_pending: false, existing: [] },
          ],
        };
      }
      return { data: [] };
    });
    post.mockImplementation(async (url) => {
      if (url === "certificates/preview") throw axiosError(404, { error: "not_found" });
      if (url === "certificates") return { data: [{ id: "c-1", serial: "AF-AAAAA-11111", printed_name: "S", released_at: "2026-12-16T00:00:00Z" }] };
      return { data: null };
    });
    renderPage(["certificates_issue", "certificates_release"]);
    fireEvent.click(await screen.findByRole("radio", { name: /Completion/ }));
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
    await screen.findByTestId("issue-row-s-1");
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
    fireEvent.change(screen.getByPlaceholderText("certificates.issue.achievementPlaceholder"), {
      target: { value: "Juz Amma" },
    });
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.next" }));
    fireEvent.click(await screen.findByTestId("issue-release-now"));
    // 2 students + 39 waiting > 40.
    expect(await screen.findByTestId("issue-email-limit")).toHaveTextContent("certificates.release.emailLimit");
    expect(screen.getByTestId("issue-email-count")).toHaveTextContent("certificates.issue.emailCount 0");
    fireEvent.click(screen.getByRole("button", { name: "certificates.issue.issue" }));
    await screen.findByTestId("issue-done");
    const [body] = post.mock.calls.filter(([url]) => url === "certificates").map(([, b]) => b as Record<string, unknown>);
    expect(body).toMatchObject({ release: true, send_email: false });
    get.mockReset();
  });
});
