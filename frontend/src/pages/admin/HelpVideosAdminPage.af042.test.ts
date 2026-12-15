// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: the admin form's validation (the same rules as the server).

import { describe, expect, it, vi } from "vitest";

vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (k: string) => k, i18n: { language: "ar" } }) }));
vi.mock("../../lib/api", () => ({ api: {}, userFacingApiError: () => "" }));

import { formToInput } from "./HelpVideosAdminPage";

const ID = "AAAAAAAAAA1";
const base = {
  code: "ST03",
  title_ar: "اختاري حلقتكِ",
  title_en: "",
  summary_ar: "",
  summary_en: "",
  link: "",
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
  it("turns minutes:seconds into seconds, a link into its ID, empty texts into null", () => {
    const r = formToInput({ ...base, link: `https://youtube.com/shorts/${ID}`, status: "published" });
    expect("input" in r && r.input).toMatchObject({
      code: "ST03",
      duration_seconds: 88,
      youtube_id: ID,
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
    expect(err({ link: "https://vimeo.com/1" })).toBe("help.admin.errors.invalid_video_id");
    expect(err({ status: "published" })).toBe("help.admin.errors.published_requires_video_id");
    expect(err({ screens: [{ key: "", start: "0", order: "10" }] })).toBe("help.admin.errors.invalid_screen");
    expect(err({ screens: [{ key: "home", start: "1:28", order: "10" }] })).toBe("help.admin.errors.invalid_start");
    expect(err({ screens: [{ key: "home", start: "-1", order: "10" }] })).toBe("help.admin.errors.invalid_start");
    expect(err({ screens: [{ key: "home", start: "0", order: "" }, { key: "home", start: "0", order: "" }] })).toBe(
      "help.admin.errors.duplicate_screen",
    );
    expect(err({ sort_order: "1.5" })).toBe("help.admin.errors.invalid_order");
  });
});
