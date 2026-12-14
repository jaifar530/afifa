// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-035 / AF-036 W4: Arabic number agreement in the strings this build added.
// A real i18next instance with the real locale files (the other suites mock
// `t`, which cannot show agreement): 1 «دقيقة واحدة», 2 «دقيقتين», 3-10
// «دقائق», 11+ «دقيقة»; the same for «طالبة». Sentences with two counts are
// worded so that no noun follows a number.

import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18next from "i18next";
import ar from "./locales/ar.json";
import en from "./locales/en.json";
import fr from "./locales/fr.json";

const real = vi.hoisted(() => ({ t: null as null | ((key: string, opts?: Record<string, unknown>) => string) }));

function instance(lng: string) {
  const i = i18next.createInstance();
  void i.init({
    lng,
    fallbackLng: false,
    initImmediate: false,
    resources: { ar: { translation: ar }, en: { translation: en }, fr: { translation: fr } },
    interpolation: { escapeValue: false },
  });
  return i;
}

const AR = instance("ar");
const EN = instance("en");
const FR = instance("fr");
real.t = (key, opts) => String(AR.t(key, opts as never));

let items: unknown[] = [];
vi.mock("../lib/api", () => ({
  api: {
    get: async (url: string) => {
      if (url === "me/notifications") return { data: { items, unread: items.length } };
      return { data: { unread: items.length } };
    },
    post: async () => ({ data: { unread: 0 } }),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string, opts?: Record<string, unknown>) => real.t!(key, opts), i18n: { language: "ar" } }),
}));

import { NotificationsPage } from "../pages/inbox/NotificationsPage";
import { studentHint } from "../components/attendance/MeetLeftovers";

const COUNTS = [1, 2, 3, 10, 11, 15] as const;

describe("the stage B reminder line counts minutes as Arabic does", () => {
  const expected: Record<number, string> = {
    1: "تبدأ حلقتكِ بعد دقيقة واحدة",
    2: "تبدأ حلقتكِ بعد دقيقتين",
    3: "تبدأ حلقتكِ بعد 3 دقائق",
    10: "تبدأ حلقتكِ بعد 10 دقائق",
    11: "تبدأ حلقتكِ بعد 11 دقيقة",
    15: "تبدأ حلقتكِ بعد 15 دقيقة",
  };
  it.each(COUNTS)("Arabic, %i", (n) => {
    expect(AR.t("inbox.kinds.session_reminder_b_minutes", { count: n })).toBe(expected[n]);
  });
  it("9 is «دقائق», never «٩ دقيقة» (seen on the stack), and 100 reads «دقيقة»", () => {
    expect(AR.t("inbox.kinds.session_reminder_b_minutes", { count: 9 })).toBe("تبدأ حلقتكِ بعد 9 دقائق");
    expect(AR.t("inbox.kinds.session_reminder_b_minutes", { count: 100 })).toBe("تبدأ حلقتكِ بعد 100 دقيقة");
  });
  it("English and French singular and plural", () => {
    expect(EN.t("inbox.kinds.session_reminder_b_minutes", { count: 1 })).toBe("Your session starts in 1 minute");
    expect(EN.t("inbox.kinds.session_reminder_b_minutes", { count: 15 })).toBe("Your session starts in 15 minutes");
    expect(FR.t("inbox.kinds.session_reminder_b_minutes", { count: 1 })).toBe("Votre séance commence dans 1 minute");
    expect(FR.t("inbox.kinds.session_reminder_b_minutes", { count: 15 })).toBe("Votre séance commence dans 15 minutes");
  });
});

describe("the leftovers reminder counts students as Arabic does", () => {
  const expected: Record<number, string> = {
    1: "بقيت طالبة واحدة تحتاج قراركِ في حضور حلقة اليوم.",
    2: "بقيت طالبتان تحتاجان قراركِ في حضور حلقة اليوم.",
    3: "بقيت 3 طالبات يحتجن قراركِ في حضور حلقة اليوم.",
    10: "بقيت 10 طالبات يحتجن قراركِ في حضور حلقة اليوم.",
    11: "بقيت 11 طالبة تحتاج قراركِ في حضور حلقة اليوم.",
    15: "بقيت 15 طالبة تحتاج قراركِ في حضور حلقة اليوم.",
  };
  it.each(COUNTS)("Arabic, %i", (n) => {
    expect(AR.t("att.meet.reminderLeft", { count: n })).toBe(expected[n]);
  });
  it("English singular and plural", () => {
    expect(EN.t("att.meet.reminderLeft", { count: 1 })).toBe("1 student in today's attendance still needs your decision.");
    expect(EN.t("att.meet.reminderLeft", { count: 4 })).toBe("4 students in today's attendance still need your decision.");
  });
});

describe("a short stay counts minutes as Arabic does", () => {
  const meet = { held_seconds: 55 * 60 } as never;
  const student = (m: number) => ({ reason: "short_stay", present_seconds: m * 60 }) as never;
  const t = (key: string, opts?: Record<string, unknown>) => String(AR.t(key, opts as never));
  it.each([
    [1, "حضرت دقيقة واحدة من 55"],
    [2, "حضرت دقيقتين من 55"],
    [3, "حضرت 3 دقائق من 55"],
    [10, "حضرت 10 دقائق من 55"],
    [11, "حضرت 11 دقيقة من 55"],
    [15, "حضرت 15 دقيقة من 55"],
  ] as const)("%i", (m, line) => {
    expect(studentHint(t, student(m), meet, "Asia/Muscat", "ar")).toBe(line);
  });
});

describe("sentences with two counts are worded without a counted noun", () => {
  it("the automatic confirmation, the forecast and the month's e-mail", () => {
    expect(AR.t("att.meet.autoConfirmedNote", { present: 12, absent: 3 })).toBe(
      "اعتُمد حضور حلقة اليوم تلقائيًا. الحاضرات: 12، الغائبات: 3.",
    );
    expect(AR.t("inbox.kinds.reminder_forecast_detail", { needed: 140, budget: 100 })).toBe(
      "رسائل تذكير الغد: 140، والمتاح 100. يُرسل التذكير الأول، ويبقى الثاني في الإشعارات فقط.",
    );
    expect(AR.t("inbox.kinds.email_month_80_detail", { sent: 2400, budget: 3000 })).toBe("رسائل البريد هذا الشهر: 2400 من 3000.");
    expect(AR.t("att.meet.summary", { n: 12, total: 15 })).toBe("الحاضرات: 12 من 15 · من Google Meet");
    expect(EN.t("att.meet.autoConfirmedNote", { present: 1, absent: 3 })).toBe(
      "Today's attendance was confirmed automatically. Present: 1, absent: 3.",
    );
    // The plan's English (5.9.9) is kept for the two lines reworded in Arabic only.
    expect(EN.t("att.meet.summary", { n: 12, total: 15 })).toBe("12 of 15 present · from Google Meet");
    expect(EN.t("att.meet.shortStay", { count: 12, of: 55 })).toBe("Stayed 12 of 55 minutes");
    expect(EN.t("att.meet.shortStay", { count: 1, of: 55 })).toBe("Stayed 1 of 55 minutes");
    // The owner's words stay as they are.
    expect(AR.t("att.meet.left", { n: 3, total: 15 })).toBe("يحتاج قراركِ: بقيت 3 من 15");
  });
});

describe("the in-app list passes the count", () => {
  const entry = (kind: string, payload: Record<string, unknown>) => ({
    id: kind,
    kind,
    payload,
    created_at: "2026-12-14T10:00:00Z",
    read_at: null,
  });
  function renderList() {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    return render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <NotificationsPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  }

  it("stage B with 9 minutes, one student left, and the automatic confirmation", async () => {
    items = [
      entry("session_reminder_b", {
        session_id: "s1",
        room_id: "r1",
        room_name: "Series A",
        scheduled_at: "2026-12-15T12:00:00Z",
        timezone: "Asia/Muscat",
        link: "/j/k7m2p9xd",
        stage: "b",
        minutes: 9,
      }),
      entry("meet_attendance_left", { session_id: "s2", room_id: "r1", left: 1 }),
      entry("meet_attendance_auto_confirmed", { session_id: "s3", room_id: "r1", present: 12, absent: 3 }),
    ];
    renderList();
    expect(await screen.findByTestId("inbox-entry-session_reminder_b")).toHaveTextContent("تبدأ حلقتكِ بعد 9 دقائق");
    expect(screen.getByTestId("inbox-entry-meet_attendance_left")).toHaveTextContent("بقيت طالبة واحدة تحتاج قراركِ");
    expect(screen.getByTestId("inbox-entry-meet_attendance_auto_confirmed")).toHaveTextContent("الحاضرات: 12، الغائبات: 3");
  });
});
