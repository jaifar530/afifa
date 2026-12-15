// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-035 / AF-036 on /admin/settings: the Google card (switches, test
// accounts, counter colours, guard, rest access, attendance rules) and the
// reminders card (ranges as the server's), super admin only.

import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../i18n";

let stored: Record<string, unknown>;
let google: Record<string, unknown>;
const get = vi.fn(async (url: string) => {
  if (url === "admin/google") return { data: google };
  if (url === "users") {
    return {
      data: {
        items: [
          { id: "u-2", name: "فاطمة", email: "f@example.com", role: "teacher" },
          { id: "u-1", name: "Amal", email: "a@example.com", role: "teacher" },
        ],
        total: 2,
        limit: 6,
        offset: 0,
      },
    };
  }
  return { data: { ...stored } };
});
const put = vi.fn(async (url: string, body: Record<string, unknown>) => {
  if (url === "admin/settings") {
    stored = { ...stored, ...body };
    return { data: { ...stored } };
  }
  return { data: {} };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    put: (url: string, body: Record<string, unknown>) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("../../lib/publicConfig", () => ({
  clearPublicConfigCache: () => undefined,
  usePublicConfig: () => ({ recording_enabled: false }),
}));
vi.mock("../../components/admin/InstitutionsCard", () => ({ InstitutionsCard: () => null }));
vi.mock("../../components/courses/PlacesCard", () => ({ PlacesCard: () => null }));

import { AdminSettingsPage } from "./AdminSettingsPage";
import { grantsTone } from "../../components/admin/AdminGoogleSettingsCard";
import { useAuthStore } from "../../stores/authStore";
import { platformStaff, superAdmin } from "../../test/af031Users";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <AdminSettingsPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

function grants(count: number) {
  return { count, cap: 100, warn_at: 50, guard_at: 80, guard_lifted: false };
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  stored = {
    male_registration_open: false,
    university_email_check: true,
    support_enabled: false,
    support_whatsapp: "",
    support_email: "",
    meet_delivery_enabled: true,
    meet_auto_mode: "off",
    calendar_sync_mode: "testers",
    google_verified: false,
    google_cap_guard_lifted: false,
    meet_rest_access: "TRUSTED",
    meet_attendance_enabled: true,
    meet_attendance_auto_close_hours: 48,
    meet_self_confirm_absent: true,
    reminder_a_enabled: true,
    reminder_a_minutes: 180,
    reminder_b_enabled: true,
    reminder_b_minutes: 15,
    email_month: { sent: 120, budget: 3000 },
  };
  google = {
    sign_in_enabled: true,
    calendar_enabled: false,
    meet_enabled: true,
    missing_settings: [],
    queue_length: 0,
    failed_jobs: 0,
    recent_failed: [],
    connected_teachers: 0,
    credentials_in_error: 0,
    paused_teachers: 0,
    lifetime_grants: 7,
    last_quota_exceeded_at: null,
    grants: grants(7),
    testers: [{ id: "u-1", name: "Amal", email: "a@example.com", role: "teacher" }],
    calendar_meet_cleared: 3,
    meet_spaces: { active: 4, lost: 1, unmanaged: 2 },
  };
  get.mockClear();
  put.mockClear();
  useAuthStore.setState({ user: superAdmin() });
});

describe("Google card (AF-035)", () => {
  it("is for the super admin only; platform staff see neither card", async () => {
    useAuthStore.setState({ user: platformStaff() });
    renderPage();
    await screen.findByTestId("meet-delivery-switch");
    expect(screen.queryByTestId("admin-google-settings")).toBeNull();
    expect(screen.queryByTestId("admin-reminders")).toBeNull();
    expect(get.mock.calls.some(([url]) => url === "admin/google")).toBe(false);
  });

  it("an older server without the fields: no card", async () => {
    delete stored.meet_auto_mode;
    delete stored.reminder_a_minutes;
    renderPage();
    await screen.findByTestId("meet-delivery-switch");
    expect(screen.queryByTestId("admin-google-settings")).toBeNull();
    expect(screen.queryByTestId("admin-reminders")).toBeNull();
  });

  it("the three positions of meet_auto_mode and calendar_sync_mode", async () => {
    renderPage();
    const off = await screen.findByTestId("meet-auto-mode-off");
    expect(off).toHaveAttribute("aria-checked", "true");
    expect(screen.getByTestId("calendar-sync-mode-testers")).toHaveAttribute("aria-checked", "true");
    fireEvent.click(screen.getByTestId("meet-auto-mode-testers"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/settings", { meet_auto_mode: "testers" }));
    fireEvent.click(await screen.findByTestId("calendar-sync-mode-on"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/settings", { calendar_sync_mode: "on" }));
  });

  it("switches: verified, guard lifted, attendance reading, self-confirm; rest access with its lines", async () => {
    renderPage();
    fireEvent.click(await screen.findByTestId("google-verified-switch"));
    await waitFor(() => expect(put).toHaveBeenLastCalledWith("admin/settings", { google_verified: true }));
    fireEvent.click(screen.getByTestId("google-guard-lifted-switch"));
    await waitFor(() => expect(put).toHaveBeenLastCalledWith("admin/settings", { google_cap_guard_lifted: true }));
    fireEvent.click(screen.getByTestId("meet-attendance-switch"));
    await waitFor(() => expect(put).toHaveBeenLastCalledWith("admin/settings", { meet_attendance_enabled: false }));
    fireEvent.click(screen.getByTestId("meet-self-confirm-switch"));
    await waitFor(() => expect(put).toHaveBeenLastCalledWith("admin/settings", { meet_self_confirm_absent: false }));
    const rest = screen.getByTestId("meet-rest-access");
    expect(within(rest).getByTestId("meet-rest-access-TRUSTED")).toHaveAttribute("aria-checked", "true");
    expect(within(rest).getByTestId("meet-rest-access-none")).toHaveTextContent("لا تُغلق الغرفة أبدًا");
    fireEvent.click(within(rest).getByTestId("meet-rest-access-none"));
    await waitFor(() => expect(put).toHaveBeenLastCalledWith("admin/settings", { meet_rest_access: "none" }));
  });

  it("auto-close hours: 0..720 whole numbers, as the server", async () => {
    renderPage();
    const input = await screen.findByLabelText("إغلاق قائمة الحضور تلقائيًا بعد (ساعات)");
    for (const bad of ["721", "-1", "4.5", ""]) {
      fireEvent.change(input, { target: { value: bad } });
      fireEvent.click(screen.getByTestId("meet-auto-close-save"));
      expect(await screen.findByText("أدخلي عددًا صحيحًا من 0 إلى 720.")).toBeInTheDocument();
    }
    expect(put).not.toHaveBeenCalled();
    fireEvent.change(input, { target: { value: "0" } });
    fireEvent.click(screen.getByTestId("meet-auto-close-save"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/settings", { meet_attendance_auto_close_hours: 0 }));
  });

  it("a 400 invalid_setting from the server is shown in words", async () => {
    put.mockImplementationOnce(async () => {
      throw { isAxiosError: true, response: { status: 400, data: { error: "invalid_setting", code: "invalid_setting" } } };
    });
    renderPage();
    fireEvent.click(await screen.findByTestId("meet-auto-mode-on"));
    expect(await screen.findByTestId("admin-google-settings-message")).toHaveTextContent("قيمة خارج الحدود المسموحة.");
  });

  it("the counter: plain under 50, amber from 50, red from 80, plain once verified", async () => {
    expect(grantsTone(grants(49), false)).toBe("normal");
    expect(grantsTone(grants(50), false)).toBe("amber");
    expect(grantsTone(grants(79), false)).toBe("amber");
    expect(grantsTone(grants(80), false)).toBe("red");
    expect(grantsTone(grants(95), true)).toBe("normal");
    google = { ...google, grants: grants(82) };
    renderPage();
    const box = await screen.findByTestId("google-grants");
    expect(box).toHaveAttribute("data-tone", "red");
    expect(box).toHaveTextContent("أميرات منحن إذن Google: 82 من 100");
    expect(box).toHaveClass("bg-red-50");
  });

  it("amber at 50", async () => {
    google = { ...google, grants: grants(50) };
    renderPage();
    const box = await screen.findByTestId("google-grants");
    expect(box).toHaveAttribute("data-tone", "amber");
    expect(box).toHaveClass("bg-amber-50");
  });

  it("counts: rooms by state and calendar events Google added a Meet to", async () => {
    renderPage();
    expect(await screen.findByTestId("google-spaces-active")).toHaveTextContent("4");
    expect(screen.getByTestId("google-spaces-lost")).toHaveTextContent("1");
    expect(screen.getByTestId("google-spaces-unmanaged")).toHaveTextContent("2");
    expect(screen.getByTestId("google-calendar-meet-cleared")).toHaveTextContent("3");
  });

  it("test accounts: remove, search and add (PUT /api/admin/google/testers)", async () => {
    renderPage();
    expect(await screen.findByTestId("google-tester-u-1")).toHaveTextContent("Amal");
    fireEvent.click(screen.getByTestId("google-tester-remove-u-1"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/google/testers", { user_ids: [] }));
    fireEvent.change(screen.getByTestId("google-tester-search"), { target: { value: "فا" } });
    // The one already listed is not offered again.
    const add = await screen.findByTestId("google-tester-add-u-2");
    expect(screen.queryByTestId("google-tester-add-u-1")).toBeNull();
    fireEvent.click(add);
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/google/testers", { user_ids: ["u-1", "u-2"] }));
  });

  it("W3: the testers PUT refusing an unknown account is said in words", async () => {
    put.mockImplementationOnce(async () => {
      throw { isAxiosError: true, response: { status: 400, data: { error: "unknown_user", code: "unknown_user" } } };
    });
    renderPage();
    fireEvent.click(await screen.findByTestId("google-tester-remove-u-1"));
    expect(await screen.findByText("أحد الحسابات لم يعد موجودًا. أعيدي تحميل الصفحة.")).toBeInTheDocument();
  });
});

describe("Reminders card (AF-036)", () => {
  it("shows both stages and the month's e-mail, read only", async () => {
    renderPage();
    const card = await screen.findByTestId("admin-reminders");
    expect(card).toHaveTextContent("التذكير الأول");
    expect(card).toHaveTextContent("التذكير الثاني");
    expect(screen.getByTestId("email-month")).toHaveTextContent("رسائل البريد هذا الشهر: 120 من 3000");
  });

  it("validates as the server: A 60..1440, B 5..60", async () => {
    renderPage();
    await screen.findByTestId("admin-reminders");
    const [a, b] = screen.getAllByLabelText("قبل الحلقة بـ (دقائق)");
    fireEvent.change(a, { target: { value: "59" } });
    fireEvent.change(b, { target: { value: "61" } });
    fireEvent.click(screen.getByTestId("reminders-save"));
    expect(await screen.findByText("أدخلي عددًا صحيحًا من 60 إلى 1440.")).toBeInTheDocument();
    expect(screen.getByText("أدخلي عددًا صحيحًا من 5 إلى 60.")).toBeInTheDocument();
    expect(put).not.toHaveBeenCalled();
    fireEvent.change(a, { target: { value: "1440" } });
    fireEvent.change(b, { target: { value: "5" } });
    fireEvent.click(screen.getByTestId("reminder-b-switch"));
    fireEvent.click(screen.getByTestId("reminders-save"));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("admin/settings", {
        reminder_a_enabled: true,
        reminder_a_minutes: 1440,
        reminder_b_enabled: false,
        reminder_b_minutes: 5,
      }),
    );
  });

  it("the month's line turns amber from 80% of the budget", async () => {
    stored.email_month = { sent: 2400, budget: 3000 };
    renderPage();
    expect(await screen.findByTestId("email-month")).toHaveClass("bg-amber-50");
  });
});
