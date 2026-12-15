// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: the admin form's validation (the same rules as the server).

import { describe, expect, it, vi } from "vitest";

vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (k: string) => k, i18n: { language: "ar" } }) }));
vi.mock("../../lib/api", () => ({ api: {}, userFacingApiError: () => "" }));

import { formToInput } from "./HelpVideosAdminPage";

const base = {
  code: "ST03",
  title_ar: "اختاري حلقتكِ",
  title_en: "",
  summary_ar: "",
  summary_en: "",
  fileKey: "",
  audience: "student" as "public" | "student" | "teacher" | "supervisor" | "staff",
  group_key: "series",
  sort_order: "10",
  start_here: false,
  orientation: "portrait" as "landscape" | "portrait",
  duration: "1:28",
  keywords: "اختيار، حلقة",
  status: "hidden" as "published" | "hidden",
  staff_note: "",
  screens: [{ key: "choose-series", start: "0:18", order: "10" }],
};

describe("formToInput", () => {
  it("turns minutes:seconds into seconds, a file name into its key, empty texts into null", () => {
    const r = formToInput({ ...base, fileKey: "ST/AF-033-ST03-choose-series.mp4", status: "published" });
    expect("input" in r && r.input).toMatchObject({
      code: "ST03",
      duration_seconds: 88,
      file_key: "ST/AF-033-ST03-choose-series",
      title_en: null,
      status: "published",
      screens: [{ key: "choose-series", start: 18, order: 10 }],
    });
  });

  it("refuses what the server refuses", () => {
    const err = (over: Partial<typeof base> & Record<string, unknown>) => {
      const r = formToInput({ ...base, ...over } as typeof base);
      return "error" in r ? r.error : null;
    };
    expect(err({ code: "st3" })).toBe("help.admin.errors.invalid_code");
    expect(err({ title_ar: "ا" })).toBe("help.admin.errors.invalid_title");
    expect(err({ duration: "abc" })).toBe("help.admin.errors.invalid_duration");
    expect(err({ fileKey: "../etc/passwd" })).toBe("help.admin.errors.invalid_file_key");
    expect(err({ fileKey: "https://youtu.be/AAAAAAAAAA1" })).toBe("help.admin.errors.invalid_file_key");
    expect(err({ status: "published" })).toBe("help.admin.errors.published_requires_file");
    expect(err({ screens: [{ key: "", start: "0", order: "10" }] })).toBe("help.admin.errors.invalid_screen");
    expect(err({ screens: [{ key: "home", start: "1:28", order: "10" }] })).toBe("help.admin.errors.invalid_start");
    expect(err({ screens: [{ key: "home", start: "-1", order: "10" }] })).toBe("help.admin.errors.invalid_start");
    expect(err({ screens: [{ key: "home", start: "0", order: "" }, { key: "home", start: "0", order: "" }] })).toBe(
      "help.admin.errors.duplicate_screen",
    );
    expect(err({ sort_order: "1.5" })).toBe("help.admin.errors.invalid_order");
  });
});
