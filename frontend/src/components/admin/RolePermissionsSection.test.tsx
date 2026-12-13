// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «صلاحيات الأدوار», the admin's switches for teachers.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const KEYS = [
  "teacher_create_rooms",
  "teacher_public_rooms",
  "teacher_invite_students",
  "teacher_manage_enrollments",
  "teacher_manage_sessions",
  "teacher_archive_rooms",
  "supervisor_manage",
] as const;

let stored: Record<string, boolean> = {};
function body() {
  return {
    switches: KEYS.map((key) => ({
      key,
      enabled: stored[key] ?? true,
      default: true,
      applies_to: key === "supervisor_manage" ? "supervisor" : "teacher",
      updated_at: null,
    })),
  };
}
const get = vi.fn<(url: string, opts?: unknown) => Promise<{ data: ReturnType<typeof body> }>>(async () => ({
  data: body(),
}));
const put = vi.fn(async (url: string, input: { key: string; enabled: boolean }) => {
  expect(url).toBe("admin/role-settings");
  stored = { ...stored, [input.key]: input.enabled };
  return { data: body() };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    put: (url: string, input: { key: string; enabled: boolean }) => put(url, input),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, string>) =>
      opts ? `${key} ${Object.values(opts).join(" | ")}` : key,
    i18n: { language: "ar" },
  }),
}));

import { RolePermissionsSection } from "./RolePermissionsSection";

function renderSection() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <RolePermissionsSection />
    </QueryClientProvider>,
  );
}

describe("RolePermissionsSection", () => {
  beforeEach(() => {
    stored = {};
    get.mockClear();
    put.mockClear();
  });

  // Phase 4 hid `supervisor_manage` (it gated nothing); phase 5 shows it in
  // its own group «المشرفات», with a one-line description.
  it("shows the six teacher switches and the supervisor one in its own group, all on by default", async () => {
    renderSection();
    const first = await screen.findByTestId("role-switch-teacher_create_rooms");
    expect(get).toHaveBeenCalledWith("admin/role-settings", expect.anything());
    expect(first).toHaveAttribute("aria-checked", "true");
    expect(screen.getAllByRole("switch")).toHaveLength(7);
    const teachers = screen.getByTestId("role-group-teachers");
    expect(teachers).toHaveTextContent("rolePermissions.groups.teachers");
    for (const key of KEYS.slice(0, 6)) {
      expect(within(teachers).getByTestId(`role-switch-${key}`)).toHaveAttribute("aria-checked", "true");
    }
    const supervisors = screen.getByTestId("role-group-supervisors");
    expect(supervisors).toHaveTextContent("rolePermissions.groups.supervisors");
    expect(supervisors).toHaveTextContent("rolePermissions.switches.supervisor_manage.label");
    expect(supervisors).toHaveTextContent("rolePermissions.switches.supervisor_manage.description");
    expect(within(supervisors).getByTestId("role-switch-supervisor_manage")).toHaveAttribute("aria-checked", "true");
    expect(within(supervisors).queryByTestId("role-switch-teacher_create_rooms")).toBeNull();
  });

  it("turns the supervisor switch off after saying what stops", async () => {
    renderSection();
    const sw = await screen.findByTestId("role-switch-supervisor_manage");
    fireEvent.click(sw);
    const confirm = screen.getByTestId("role-switch-confirm-supervisor_manage");
    expect(confirm).toHaveTextContent("rolePermissions.switches.supervisor_manage.off");
    fireEvent.click(within(confirm).getByRole("button", { name: "rolePermissions.turnOff" }));
    await waitFor(() => expect(sw).toHaveAttribute("aria-checked", "false"));
    expect(put).toHaveBeenCalledWith("admin/role-settings", { key: "supervisor_manage", enabled: false });
  });

  it("says what turning a switch off does, asks first, then saves and shows it off", async () => {
    renderSection();
    const sw = await screen.findByTestId("role-switch-teacher_invite_students");
    fireEvent.click(sw);

    const confirm = screen.getByTestId("role-switch-confirm-teacher_invite_students");
    expect(confirm).toHaveTextContent("rolePermissions.confirmOff");
    expect(confirm).toHaveTextContent("rolePermissions.switches.teacher_invite_students.off");
    expect(put).not.toHaveBeenCalled();

    fireEvent.click(within(confirm).getByRole("button", { name: "rolePermissions.turnOff" }));
    await waitFor(() => expect(sw).toHaveAttribute("aria-checked", "false"));
    expect(put).toHaveBeenCalledWith("admin/role-settings", { key: "teacher_invite_students", enabled: false });
    expect(screen.getByRole("status")).toHaveTextContent("rolePermissions.saved");
    expect(screen.queryByTestId("role-switch-confirm-teacher_invite_students")).toBeNull();

    // And on again.
    fireEvent.click(sw);
    const again = screen.getByTestId("role-switch-confirm-teacher_invite_students");
    expect(again).toHaveTextContent("rolePermissions.confirmOn");
    fireEvent.click(within(again).getByRole("button", { name: "rolePermissions.turnOn" }));
    await waitFor(() => expect(sw).toHaveAttribute("aria-checked", "true"));
    expect(put).toHaveBeenLastCalledWith("admin/role-settings", { key: "teacher_invite_students", enabled: true });
  });

  it("changes nothing when the admin cancels", async () => {
    renderSection();
    const sw = await screen.findByTestId("role-switch-teacher_archive_rooms");
    fireEvent.click(sw);
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(screen.queryByTestId("role-switch-confirm-teacher_archive_rooms")).toBeNull();
    expect(put).not.toHaveBeenCalled();
    expect(sw).toHaveAttribute("aria-checked", "true");
  });

  // AF-024: the two series switches, in their own group «المقررات»; the time
  // switch is off by default, the place switch on.
  it("shows the course switches in their own group with their defaults", async () => {
    get.mockImplementationOnce(async () => {
      const b = body();
      b.switches.push(
        { key: "teacher_change_place" as (typeof KEYS)[number], enabled: true, default: true, applies_to: "teacher", updated_at: null },
        { key: "teacher_change_series_time" as (typeof KEYS)[number], enabled: false, default: false, applies_to: "teacher", updated_at: null },
      );
      return { data: b };
    });
    renderSection();
    const group = await screen.findByTestId("role-group-courses");
    expect(group).toHaveTextContent("rolePermissions.groups.courses");
    expect(group).toHaveTextContent("rolePermissions.switches.teacher_change_place.description");
    expect(within(group).getByTestId("role-switch-teacher_change_place")).toHaveAttribute("aria-checked", "true");
    expect(within(group).getByTestId("role-switch-teacher_change_series_time")).toHaveAttribute("aria-checked", "false");
    expect(within(screen.getByTestId("role-group-teachers")).queryByTestId("role-switch-teacher_change_place")).toBeNull();
    expect(screen.getAllByRole("switch")).toHaveLength(9);
  });

  // AF-024 phase D: the مشرفة's attendance switch, on by default, in «المشرفات».
  it("shows the supervisor attendance switch in the supervisors group, on by default", async () => {
    get.mockImplementationOnce(async () => {
      const b = body();
      b.switches.push({
        key: "supervisor_edit_attendance" as (typeof KEYS)[number],
        enabled: true,
        default: true,
        applies_to: "supervisor",
        updated_at: null,
      });
      return { data: b };
    });
    renderSection();
    const group = await screen.findByTestId("role-group-supervisors");
    const sw = within(group).getByTestId("role-switch-supervisor_edit_attendance");
    expect(sw).toHaveAttribute("aria-checked", "true");
    expect(group).toHaveTextContent("rolePermissions.switches.supervisor_edit_attendance.description");
  });

  it("shows an error when the switches cannot be loaded", async () => {
    get.mockImplementationOnce(async () => {
      throw new Error("down");
    });
    renderSection();
    expect(await screen.findByRole("alert")).toHaveTextContent("rolePermissions.loadError");
  });
});
