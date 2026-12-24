// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-031: menus and pages per permission list. Platform staff (مشرفة المنصة)
// run the daily operations; the super admin (مدير النظام) keeps the platform
// switches, the role switches, the Google card, recording usage, deleting a
// حلقة for good and everything about staff and super admin accounts.

import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { useAuthStore } from "../stores/authStore";
import { platformStaff, superAdmin, testUser } from "../test/af031Users";
import type { User } from "../types";

type Reply = { data: unknown };
const routes: Record<string, () => Promise<Reply>> = {};
function reply(url: string): Promise<Reply> {
  const handler = routes[url];
  if (handler) return handler();
  return Promise.reject({ isAxiosError: true, response: { status: 404, data: { error: "not_found" } } });
}
const get = vi.fn((url: string) => reply(String(url)));
const post = vi.fn<(url: string, body?: unknown) => Promise<Reply>>(async () => ({ data: {} }));
const put = vi.fn<(url: string, body?: unknown) => Promise<Reply>>(async () => ({ data: {} }));
const request = vi.fn<(config: { method: string; url: string }) => Promise<Reply>>(async () => ({ data: {} }));
vi.mock("../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: (url: string, body?: unknown) => post(url, body),
    put: (url: string, body?: unknown) => put(url, body),
    request: (config: { method: string; url: string }) => request(config),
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
  Trans: ({ i18nKey }: { i18nKey: string }) => i18nKey,
}));
vi.mock("../lib/publicConfig", () => ({
  clearPublicConfigCache: () => {},
  usePublicConfig: () => ({ recording_enabled: true, password_login: "staff_only" }),
  passwordLoginAllowed: () => false,
}));
vi.mock("../components/admin/InstitutionsCard", () => ({ InstitutionsCard: () => null }));
vi.mock("../components/courses/PlacesCard", () => ({ PlacesCard: () => null }));
vi.mock("../components/admin/RecordingUsageCard", () => ({
  RecordingUsageCard: () => <div data-testid="recording-usage-card" />,
}));
vi.mock("../components/google/AdminGoogleCard", () => ({
  AdminGoogleCard: () => <div data-testid="google-card" />,
}));
vi.mock("../components/home/WhatsNewStrip", () => ({ WhatsNewStrip: () => null }));
vi.mock("../components/home/LiveNowDashboardCard", () => ({ LiveNowDashboardCard: () => null }));
vi.mock("../contexts/LiveSessionsContext", () => ({ useLiveSessions: () => ({ sessions: [] }) }));

import { AdminSettingsPage } from "./admin/AdminSettingsPage";
import { RolePermissionsPage } from "./admin/RolePermissionsPage";
import { AdminDashboardPage } from "./admin/AdminDashboardPage";
import { ArchivedRoomsPage } from "./rooms/ArchivedRoomsPage";
import { UserDetailPage } from "./users/UserDetailPage";
import { UsersPage } from "./users/UsersPage";
import { HomePage } from "./HomePage";
import { StaffInviteModal } from "../components/users/StaffInviteModal";
import { RoleChangeModal } from "../components/users/RoleChangeModal";
import { DeleteConfirmModal } from "../components/users/DeleteConfirmModal";
import { AppSidebar } from "../components/layout/AppSidebar";
import { TooltipProvider } from "../components/ui/tooltip";
import { SidebarProvider } from "../components/ui/sidebar";

function signIn(user: User) {
  useAuthStore.setState({ user, isLoading: false });
}

function wrap(ui: React.ReactNode, path = "/") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>{ui}</MemoryRouter>
    </QueryClientProvider>,
  );
}

const settings = {
  male_registration_open: false,
  university_email_check: true,
  support_enabled: true,
  support_whatsapp: "96890000000",
  support_email: "help@example.org",
};
const roleSwitches = {
  switches: ["teacher_create_rooms", "supervisor_manage"].map((key) => ({
    key,
    enabled: true,
    default: true,
    applies_to: key.startsWith("teacher") ? "teacher" : "supervisor",
    updated_at: null,
  })),
};
const archivedRoom = {
  id: "r-9",
  name: "Old halaqah",
  riwaya: "hafs",
  teacher_id: "t-1",
  teacher_name: "Teacher One",
  is_active: false,
  created_at: "2026-10-01T10:00:00Z",
};

function account(role: User["role"], id: string, extra: Record<string, unknown> = {}) {
  return {
    id,
    name: `${role} name`,
    email: `${id}@example.com`,
    role,
    created_at: "2026-11-01T10:00:00Z",
    profile_completion_pending: false,
    gender: "female",
    first_name: null,
    second_name: null,
    third_name: null,
    tribe_name: null,
    full_name: `${role} name`,
    spoken_languages: [],
    qiraat_taught: [],
    has_password: false,
    ...extra,
  };
}

beforeAll(() => {
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: (query: string) => ({
      matches: false,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      onchange: null,
      dispatchEvent: () => false,
    }),
  });
});

beforeEach(() => {
  for (const key of Object.keys(routes)) delete routes[key];
  routes["admin/settings"] = async () => ({ data: { ...settings } });
  routes["admin/role-settings"] = async () => ({ data: roleSwitches });
  routes["rooms"] = async () => ({ data: { items: [archivedRoom], total: 1 } });
  routes["users/stats"] = async () => ({
    data: { total: 6, students: 1, teachers: 1, supervisors: 1, platform_staff: 2, admins: 1 },
  });
  routes["admin/supervision"] = async () => ({ data: { supervisors: [], unassigned: [] } });
  get.mockClear();
  post.mockClear();
  put.mockClear();
  request.mockClear();
});
afterEach(() => useAuthStore.setState({ user: null, isLoading: false }));

describe("menus", () => {
  function renderSidebar(u: User) {
    render(
      <MemoryRouter>
        <TooltipProvider>
          <SidebarProvider>
            <AppSidebar side="right" dir="rtl" user={u} showPendingDot={false} onLogout={() => {}} certificatesUnseen={0} />
          </SidebarProvider>
        </TooltipProvider>
      </MemoryRouter>,
    );
  }

  it("platform staff reach the settings (operations_settings) and the roles page (users_manage)", () => {
    renderSidebar(platformStaff());
    expect(screen.getByRole("link", { name: "adminSettings.nav" })).toHaveAttribute("href", "/admin/settings");
    expect(screen.getByRole("link", { name: "rolePermissions.nav" })).toHaveAttribute("href", "/admin/roles");
    expect(screen.getByRole("link", { name: "auditLog.nav" })).toHaveAttribute("href", "/admin/audit");
    // Places are a card on the settings page for her, not a menu entry of their own.
    expect(screen.queryByRole("link", { name: "courses.nav.places" })).toBeNull();
  });

  it("the super admin sees the same entries", () => {
    renderSidebar(superAdmin());
    expect(screen.getByRole("link", { name: "adminSettings.nav" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "rolePermissions.nav" })).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "courses.nav.places" })).toBeNull();
  });

  it("a teachers' supervisor gets neither", () => {
    renderSidebar(testUser("supervisor", ["supervision_view", "places_manage"]));
    expect(screen.queryByRole("link", { name: "adminSettings.nav" })).toBeNull();
    expect(screen.queryByRole("link", { name: "rolePermissions.nav" })).toBeNull();
    expect(screen.getByRole("link", { name: "courses.nav.places" })).toBeInTheDocument();
  });
});

describe("home", () => {
  it("platform staff get the admin dashboard home, with their own total", async () => {
    signIn(platformStaff());
    wrap(<HomePage />);
    expect(await screen.findByText("home.adminStatsTitle")).toBeInTheDocument();
    expect(await screen.findByText("home.platformStaff")).toBeInTheDocument();
  });
});

describe("settings page", () => {
  it("platform staff: the two platform switches are disabled with the reason; no recordings card", async () => {
    signIn(platformStaff());
    wrap(<AdminSettingsPage />);
    await waitFor(() => expect(screen.getByTestId("support-switch")).toBeEnabled());
    expect(screen.getByTestId("male-registration-switch")).toBeDisabled();
    expect(screen.getByTestId("university-email-switch")).toBeDisabled();
    expect(screen.getAllByText("adminSettings.superAdminOnly").length).toBeGreaterThan(0);
    expect(screen.queryByTestId("recording-usage-card")).toBeNull();
    fireEvent.click(screen.getByTestId("male-registration-switch"));
    expect(put).not.toHaveBeenCalled();
    // The support contact is hers (operations_settings): saved without the platform switches.
    fireEvent.click(screen.getByTestId("support-save"));
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    const body = put.mock.calls[0][1] as Record<string, unknown>;
    expect(body).not.toHaveProperty("male_registration_open");
    expect(body).not.toHaveProperty("university_email_check");
  });

  it("the super admin: switches on, no reason line, recordings card shown", async () => {
    signIn(superAdmin());
    wrap(<AdminSettingsPage />);
    await waitFor(() => expect(screen.getByTestId("male-registration-switch")).toBeEnabled());
    expect(screen.getByTestId("university-email-switch")).toBeEnabled();
    expect(screen.queryByText("adminSettings.superAdminOnly")).toBeNull();
    expect(screen.getByTestId("recording-usage-card")).toBeInTheDocument();
  });
});

describe("roles page", () => {
  it("platform staff read the switches without changing them", async () => {
    signIn(platformStaff());
    wrap(<RolePermissionsPage />);
    const sw = await screen.findByTestId("role-switch-teacher_create_rooms");
    expect(sw).toBeDisabled();
    expect(screen.getByText("rolePermissions.readOnly")).toBeInTheDocument();
    fireEvent.click(sw);
    expect(screen.queryByTestId("role-switch-confirm-teacher_create_rooms")).toBeNull();
  });

  it("the super admin changes them", async () => {
    signIn(superAdmin());
    wrap(<RolePermissionsPage />);
    const sw = await screen.findByTestId("role-switch-teacher_create_rooms");
    expect(sw).toBeEnabled();
    expect(screen.queryByText("rolePermissions.readOnly")).toBeNull();
    fireEvent.click(sw);
    expect(screen.getByTestId("role-switch-confirm-teacher_create_rooms")).toBeInTheDocument();
  });
});

describe("dashboard", () => {
  it("platform staff: no Google card", async () => {
    signIn(platformStaff());
    wrap(<AdminDashboardPage />);
    await waitFor(() => expect(get).toHaveBeenCalled());
    expect(screen.queryByTestId("google-card")).toBeNull();
  });

  it("the super admin: the Google card", async () => {
    signIn(superAdmin());
    wrap(<AdminDashboardPage />);
    expect(await screen.findByTestId("google-card")).toBeInTheDocument();
  });
});

describe("archived حلقات", () => {
  it("platform staff restore but do not delete for good", async () => {
    signIn(platformStaff());
    wrap(<ArchivedRoomsPage />);
    expect(await screen.findByText("Old halaqah")).toBeInTheDocument();
    expect(screen.getByText("common.restore")).toBeInTheDocument();
    expect(screen.queryByText("rooms.deletePermanent")).toBeNull();
  });

  it("the super admin has «حذف نهائي» (room_purge)", async () => {
    signIn(superAdmin());
    wrap(<ArchivedRoomsPage />);
    expect(await screen.findByText("Old halaqah")).toBeInTheDocument();
    expect(screen.getByText("rooms.deletePermanent")).toBeInTheDocument();
  });
});

describe("staff invitation", () => {
  function renderInvite() {
    return wrap(<StaffInviteModal open onClose={() => {}} onChangeRole={() => {}} />);
  }

  it("platform staff are not offered «مشرفة المنصة»", () => {
    signIn(platformStaff());
    renderInvite();
    expect(screen.getByRole("radio", { name: "users.staffInvite.roleTeacher" })).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "users.staffInvite.roleSupervisor" })).toBeInTheDocument();
    expect(screen.queryByRole("radio", { name: "users.staffInvite.rolePlatformStaff" })).toBeNull();
  });

  it("the super admin invites a مشرفة المنصة only after confirming the address", async () => {
    signIn(superAdmin());
    post.mockImplementation(async () => ({
      data: {
        user: account("platform_staff", "p-9"),
        email_sent: true,
        sign_in_url: "https://example.org/login",
      },
    }));
    renderInvite();
    fireEvent.click(screen.getByRole("radio", { name: "users.staffInvite.rolePlatformStaff" }));
    fireEvent.change(screen.getByLabelText("auth.name"), { target: { value: "Staff One" } });
    fireEvent.change(screen.getByLabelText("auth.email"), { target: { value: " Staff.One@Example.com " } });
    fireEvent.click(screen.getByRole("button", { name: "users.staffInvite.submit" }));

    const confirm = await screen.findByTestId("staff-invite-confirm");
    expect(within(confirm).getByText("staff.one@example.com")).toBeInTheDocument();
    expect(post).not.toHaveBeenCalled();

    fireEvent.click(within(confirm).getByRole("button", { name: "users.staffInvite.confirmSend" }));
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    expect(post.mock.calls[0][0]).toBe("admin/staff");
    expect(post.mock.calls[0][1]).toMatchObject({ role: "platform_staff", email: "Staff.One@Example.com" });
    expect(post.mock.calls[0][1]).not.toHaveProperty("supervisor_id");
    expect(await screen.findByTestId("staff-invite-done")).toBeInTheDocument();
  });

  it("the address can be corrected from the confirmation step", async () => {
    signIn(superAdmin());
    renderInvite();
    fireEvent.click(screen.getByRole("radio", { name: "users.staffInvite.rolePlatformStaff" }));
    fireEvent.change(screen.getByLabelText("auth.name"), { target: { value: "Staff One" } });
    fireEvent.change(screen.getByLabelText("auth.email"), { target: { value: "staff@example.com" } });
    fireEvent.click(screen.getByRole("button", { name: "users.staffInvite.submit" }));
    const confirm = await screen.findByTestId("staff-invite-confirm");
    fireEvent.click(within(confirm).getByRole("button", { name: "users.staffInvite.confirmEdit" }));
    expect(screen.queryByTestId("staff-invite-confirm")).toBeNull();
    expect(screen.getByLabelText("auth.email")).toHaveValue("staff@example.com");
    expect(post).not.toHaveBeenCalled();
  });

  it("maps staff_manage_required", async () => {
    signIn(superAdmin());
    post.mockImplementation(async () => {
      throw { isAxiosError: true, response: { status: 403, data: { error: "staff_manage_required" } } };
    });
    renderInvite();
    fireEvent.click(screen.getByRole("radio", { name: "users.staffInvite.rolePlatformStaff" }));
    fireEvent.change(screen.getByLabelText("auth.name"), { target: { value: "Staff One" } });
    fireEvent.change(screen.getByLabelText("auth.email"), { target: { value: "staff@example.com" } });
    fireEvent.click(screen.getByRole("button", { name: "users.staffInvite.submit" }));
    fireEvent.click(await screen.findByRole("button", { name: "users.staffInvite.confirmSend" }));
    expect(await screen.findByText("users.roleChange.staffManageRequired")).toBeInTheDocument();
  });
});

describe("role change dialog", () => {
  function renderRole(role: User["role"]) {
    return wrap(<RoleChangeModal open target={{ id: "x-1", label: "Someone", role }} onClose={() => {}} />);
  }

  it("a super admin account is locked for everyone", () => {
    signIn(superAdmin());
    renderRole("admin");
    expect(screen.getByText("users.roleChange.adminLocked")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "users.roleDialog.submit" })).toBeNull();
  });

  it("platform staff cannot change a مشرفة المنصة's role", () => {
    signIn(platformStaff());
    renderRole("platform_staff");
    expect(screen.getByText("users.locked.platformStaff")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "users.roleDialog.submit" })).toBeNull();
  });

  it("the super admin can", () => {
    signIn(superAdmin());
    renderRole("platform_staff");
    expect(screen.queryByText("users.locked.platformStaff")).toBeNull();
    expect(screen.getByRole("button", { name: "users.roleDialog.submit" })).toBeInTheDocument();
  });
});

describe("deleting an account", () => {
  function renderDelete() {
    return wrap(<DeleteConfirmModal open userId="s-9" userName="Student" onClose={() => {}} onDeleted={() => {}} />);
  }

  it("explains user_has_history", async () => {
    signIn(platformStaff());
    request.mockImplementation(async () => {
      throw { isAxiosError: true, response: { status: 409, data: { error: "user_has_history" } } };
    });
    renderDelete();
    // AF-062: the dialog first asks what the account holds.
    const button = screen.getByRole("button", { name: "common.delete" });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);
    expect(await screen.findByText("users.accountErrors.userHasHistory")).toBeInTheDocument();
  });

  it("explains account_locked", async () => {
    signIn(platformStaff());
    request.mockImplementation(async () => {
      throw { isAxiosError: true, response: { status: 403, data: { error: "account_locked" } } };
    });
    renderDelete();
    // AF-062: the dialog first asks what the account holds.
    const button = screen.getByRole("button", { name: "common.delete" });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);
    expect(await screen.findByText("users.accountErrors.accountLocked")).toBeInTheDocument();
  });
});

describe("user page", () => {
  function renderDetail(target: ReturnType<typeof account>) {
    routes[`users/${target.id}`] = async () => ({ data: target });
    routes[`users/${target.id}/notifications`] = async () => ({ data: { items: [] } });
    return wrap(
      <Routes>
        <Route path="/users/:id" element={<UserDetailPage />} />
      </Routes>,
      `/users/${target.id}`,
    );
  }

  it("a super admin account is locked: no edit, role change, e-mails or delete", async () => {
    signIn(superAdmin());
    renderDetail(account("admin", "a-2", { has_password: true }));
    expect(await screen.findByText("users.locked.admin")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "common.edit" })).toBeNull();
    expect(screen.queryByRole("button", { name: "users.roleDialog.title" })).toBeNull();
    expect(screen.queryByRole("button", { name: "common.delete" })).toBeNull();
    expect(screen.queryByText("users.notifications.resend")).toBeNull();
  });

  it("platform staff: a مشرفة المنصة account is locked", async () => {
    signIn(platformStaff());
    renderDetail(account("platform_staff", "p-2"));
    expect(await screen.findByText("users.locked.platformStaff")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "common.edit" })).toBeNull();
    expect(screen.queryByRole("button", { name: "common.delete" })).toBeNull();
  });

  it("the super admin manages a مشرفة المنصة account", async () => {
    signIn(superAdmin());
    renderDetail(account("platform_staff", "p-2"));
    expect(await screen.findByRole("button", { name: "common.edit" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "users.roleDialog.title" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "common.delete" })).toBeInTheDocument();
    expect(screen.queryByText("users.locked.platformStaff")).toBeNull();
  });

  it("platform staff manage a student account", async () => {
    signIn(platformStaff());
    renderDetail(account("student", "s-2"));
    expect(await screen.findByRole("button", { name: "common.edit" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "common.delete" })).toBeInTheDocument();
    expect(screen.getByText("users.communication.title")).toBeInTheDocument();
  });
});

describe("users list", () => {
  beforeEach(() => {
    routes["users"] = async () => ({
      data: {
        items: [account("admin", "a-2"), account("platform_staff", "p-2"), account("teacher", "t-2")],
        total: 3,
      },
    });
  });

  it("has the «مشرفات المنصة» tab and full role names", async () => {
    signIn(platformStaff());
    wrap(<UsersPage />);
    expect(await screen.findByRole("button", { name: "users.tabsPlatformStaff" })).toBeInTheDocument();
    expect(await screen.findAllByText("auth.platformStaff")).not.toHaveLength(0);
    expect(screen.getAllByText("auth.admin")).not.toHaveLength(0);
  });

  it("platform staff edit and delete only the lower roles' rows", async () => {
    signIn(platformStaff());
    wrap(<UsersPage />);
    await screen.findByText("teacher name");
    expect(screen.getAllByRole("button", { name: "common.edit" })).toHaveLength(1);
    expect(screen.getAllByRole("button", { name: "common.delete" })).toHaveLength(1);
  });

  it("the super admin also edits the مشرفة المنصة row, never the super admin's", async () => {
    signIn(superAdmin());
    wrap(<UsersPage />);
    await screen.findByText("teacher name");
    expect(screen.getAllByRole("button", { name: "common.edit" })).toHaveLength(2);
    expect(screen.getAllByRole("button", { name: "common.delete" })).toHaveLength(2);
  });

  it("AF-050: «دعوة إلى الفريق» from «ابدئي من هنا» (`?invite=1`) opens the invitation dialog", async () => {
    signIn(platformStaff());
    wrap(<UsersPage />, "/users?invite=1");
    expect(await screen.findByRole("radio", { name: "users.staffInvite.roleTeacher" })).toBeInTheDocument();
  });
});
