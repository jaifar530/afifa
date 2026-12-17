// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W2 (plan 4.4, M20, M21, D19, D25): «عدد المقررات في العام» as a
// choice of two; the limit per أميرة only under "several"; the refusal to turn
// to one while a year holds two, in words with the years and the names.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { CourseSettings } from "../../data/courses";

let settings: CourseSettings;
const get = vi.fn(async (url: string) => {
  if (url === "admin/course-settings") return { data: settings };
  return Promise.reject(new Error(`unexpected ${url}`));
});
type Write = (url: string, body: Record<string, unknown>) => Promise<{ data: unknown }>;
const put = vi.fn<Write>(async (_url, body) => ({ data: { ...settings, ...body, approved_now: 0 } }));
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    put: (url: string, body: Record<string, unknown>) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { CourseSettingsCard } from "./CourseSettingsCard";

const admin = { id: "a1", role: "admin", permissions: ["courses_manage", "operations_settings", "app_settings"] } as unknown as User;
const staff = { id: "p1", role: "platform_staff", permissions: ["courses_manage", "operations_settings"] } as unknown as User;

function renderCard() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <CourseSettingsCard />
    </QueryClientProvider>,
  );
}

const one = (over: Partial<CourseSettings> = {}): CourseSettings => ({
  parallel_courses: false,
  teacher_course_limit: 1,
  series_approval: false,
  can_change_parallel: true,
  ...over,
});

describe("«عدد المقررات في العام» (AF-049 W2)", () => {
  beforeEach(() => {
    get.mockClear();
    put.mockClear();
    useAuthStore.setState({ user: admin });
  });
  afterEach(() => vi.restoreAllMocks());

  it("is a choice of two, «مقرر واحد» checked by default; the limit per أميرة is hidden under one", async () => {
    settings = one();
    renderCard();
    const card = await screen.findByTestId("course-settings");
    const group = within(card).getByRole("radiogroup", { name: "courses.settings.perYear" });
    const radios = within(group).getAllByRole("radio");
    expect(radios).toHaveLength(2);
    expect(within(group).getByLabelText("courses.settings.perYearOne")).toBeChecked();
    expect(within(group).getByLabelText("courses.settings.perYearSeveral")).not.toBeChecked();
    expect(within(card).queryByTestId("setting-limit")).toBeNull();
    expect(card).not.toHaveTextContent("courses.settings.limit");
    expect(card).not.toHaveTextContent("courses.settings.parallel");
    expect(within(card).getByTestId("setting-approval")).toBeInTheDocument();
  });

  it("choosing «عدة مقررات» shows the limit; saving sends parallel_courses: true (and the limit when changed)", async () => {
    settings = one();
    renderCard();
    const card = await screen.findByTestId("course-settings");
    fireEvent.click(within(card).getByLabelText("courses.settings.perYearSeveral"));
    expect(within(card).getByTestId("setting-limit")).toHaveValue(1);
    fireEvent.change(within(card).getByTestId("setting-limit"), { target: { value: "3" } });
    fireEvent.click(within(card).getByTestId("settings-save"));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("admin/course-settings", { parallel_courses: true, teacher_course_limit: 3 }),
    );
  });

  it("under several the limit shows; turning to one hides it, does not check it and never sends it", async () => {
    settings = one({ parallel_courses: true, teacher_course_limit: 2 });
    renderCard();
    const card = await screen.findByTestId("course-settings");
    expect(within(card).getByLabelText("courses.settings.perYearSeveral")).toBeChecked();
    fireEvent.change(within(card).getByTestId("setting-limit"), { target: { value: "99" } });
    fireEvent.click(within(card).getByLabelText("courses.settings.perYearOne"));
    expect(within(card).queryByTestId("setting-limit")).toBeNull();
    fireEvent.click(within(card).getByTestId("settings-save"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/course-settings", { parallel_courses: false }));
  });

  it("the refusal to turn to one names each year and its مقررات (409 several_courses_in_year)", async () => {
    settings = one({ parallel_courses: true });
    put.mockRejectedValueOnce({
      isAxiosError: true,
      response: {
        status: 409,
        data: {
          error: "several_courses_in_year",
          code: "several_courses_in_year",
          years: [{ id: "y1", name: "١٤٤٨هـ", courses: ["سورة مريم", "سورة الحج"] }],
        },
      },
    });
    renderCard();
    const card = await screen.findByTestId("course-settings");
    fireEvent.click(within(card).getByLabelText("courses.settings.perYearOne"));
    fireEvent.click(within(card).getByTestId("settings-save"));
    const alert = await within(card).findByRole("alert");
    expect(alert).toHaveTextContent(
      "courses.settings.severalRefused courses.settings.severalYear ١٤٤٨هـ | سورة مريم، سورة الحج",
    );
  });

  it("مشرفة المنصة sees the choice read-only (both radios disabled) and still saves the approval", async () => {
    settings = one({ can_change_parallel: false });
    useAuthStore.setState({ user: staff });
    renderCard();
    const card = await screen.findByTestId("course-settings");
    expect(within(card).getByLabelText("courses.settings.perYearOne")).toBeDisabled();
    expect(within(card).getByLabelText("courses.settings.perYearSeveral")).toBeDisabled();
    expect(within(card).getByTestId("parallel-read-only")).toHaveTextContent("courses.settings.parallelReadOnly");
    expect(within(card).queryByTestId("setting-limit")).toBeNull();
    fireEvent.click(within(card).getByTestId("setting-approval"));
    fireEvent.click(within(card).getByTestId("settings-save"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/course-settings", { series_approval: true }));
  });
});
