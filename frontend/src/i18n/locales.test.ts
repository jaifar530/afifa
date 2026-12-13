// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import ar from "./locales/ar.json";
import en from "./locales/en.json";
import fr from "./locales/fr.json";

function lookup(dict: unknown, key: string): unknown {
  return key.split(".").reduce<unknown>(
    (node, part) => (node && typeof node === "object" ? (node as Record<string, unknown>)[part] : undefined),
    dict,
  );
}

describe("locale keys used by the home agenda", () => {
  it("has the month navigation labels under sessions in Arabic, English and French", () => {
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of ["sessions.calendarPrevMonth", "sessions.calendarNextMonth"]) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });
});

describe("AF-017 four-part name strings", () => {
  it("has every nameParts key in Arabic, English and French", () => {
    const keys = Object.keys((ar as { nameParts: Record<string, string> }).nameParts);
    expect(keys.length).toBeGreaterThan(10);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, `nameParts.${key}`);
        expect(typeof value === "string" && value.length > 0, `${lang}: nameParts.${key}`).toBe(true);
      }
    }
  });
});

describe("AF-020 Oman profile strings", () => {
  it("has every new profile, error and admin settings key in Arabic, English and French", () => {
    const arDict = ar as unknown as {
      profile: { oman: Record<string, string>; universities: Record<string, string> };
      adminSettings: Record<string, string>;
    };
    const keys = [
      ...Object.keys(arDict.profile.oman).map((k) => `profile.oman.${k}`),
      ...Object.keys(arDict.profile.universities).map((k) => `profile.universities.${k}`),
      ...Object.keys(arDict.adminSettings).map((k) => `adminSettings.${k}`),
      "profile.lang.sw",
      "profile.lang.bal",
      // Older stored codes keep their labels.
      "profile.lang.fr",
      "profile.lang.id",
      "profile.lang.ru",
      "errors.male_registration_closed",
      "errors.invalid_language",
      "errors.invalid_university",
      "errors.invalid_phone",
      "errors.invalid_country",
    ];
    expect(keys.length).toBeGreaterThan(20);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
    expect(lookup(ar, "profile.oman.femaleOnlyNote")).toBe("النظام متاح للطالبات فقط");
    expect(lookup(ar, "adminSettings.nav")).toBe("الإعدادات");
  });

  it("has a label for every university code and offered language", async () => {
    const { UNIVERSITY_CODES, OFFERED_LANGUAGE_CODES } = await import("../data/profilePolicy");
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const code of UNIVERSITY_CODES) {
        expect(typeof lookup(dict, `profile.universities.${code}`), `${lang}: ${code}`).toBe("string");
      }
      for (const code of OFFERED_LANGUAGE_CODES) {
        expect(typeof lookup(dict, `profile.lang.${code}`), `${lang}: ${code}`).toBe("string");
      }
    }
  });
});

describe("AF-019 phase 3 role names", () => {
  function arabicValues(node: unknown, path: string[] = []): [string, string][] {
    if (typeof node === "string") return [[path.join("."), node]];
    if (node && typeof node === "object") {
      return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => arabicValues(v, [...path, k]));
    }
    return [];
  }
  // Without tashkeel, so «معلّم» and «معلم» both match.
  const plain = (s: string) => s.replace(/[\u064B-\u0652\u0670]/g, "");

  it("labels the roles الإدارة, الأميرة and الطالبة in Arabic; English keeps Admin, Teacher, Student", () => {
    expect(lookup(ar, "auth.admin")).toBe("الإدارة");
    expect(lookup(ar, "auth.teacher")).toBe("الأميرة");
    expect(lookup(ar, "auth.student")).toBe("الطالبة");
    expect(lookup(ar, "users.tabsAdmins")).toBe("الإدارة");
    expect(lookup(ar, "users.tabsTeachers")).toBe("الأميرات");
    expect(lookup(ar, "users.tabsStudents")).toBe("الطالبات");
    expect(lookup(en, "auth.admin")).toBe("Admin");
    expect(lookup(en, "auth.teacher")).toBe("Teacher");
    expect(lookup(en, "auth.student")).toBe("Student");
  });

  it("has no «معلّم» anywhere in Arabic and no «مشرف» for the admin", () => {
    const values = arabicValues(ar);
    expect(values.length).toBeGreaterThan(1000);
    expect(values.filter(([, v]) => plain(v).includes("معلم")).map(([k]) => k)).toEqual([]);
    // Phase 4: «مشرف» names the supervisor only, always in the feminine
    // (مشرفة، المشرفات، مشرفتها); never the admin.
    const masculine = values.filter(([, v]) => /مشرف(?![ةاتي])/.test(plain(v))).map(([k]) => k);
    expect(masculine).toEqual([]);
    for (const key of ["auth.admin", "nav.groupAdmin", "home.admins", "users.tabsAdmins"]) {
      expect(lookup(ar, key)).not.toContain("مشرف");
    }
    expect(lookup(ar, "auth.supervisor")).toBe("المشرفة");
    expect(lookup(ar, "rolePermissions.switches.supervisor_manage.label")).toBe("إدارة المشرفات لحلقات أميراتهن");
  });
});

describe("AF-019 phase 5 strings", () => {
  const keys = [
    "liveSession.listen",
    "liveSession.supervisorBadge",
    "liveSession.observerBadge",
    "rolePermissions.groups.teachers",
    "rolePermissions.groups.supervisors",
    "rolePermissions.switches.supervisor_manage.label",
    "rolePermissions.switches.supervisor_manage.description",
    "rolePermissions.switches.supervisor_manage.off",
    ...Object.keys((ar as unknown as { enrollment: { move: Record<string, string> } }).enrollment.move).map(
      (k) => `enrollment.move.${k}`,
    ),
    "errors.same_room",
    "errors.room_full",
    "errors.already_enrolled",
    "errors.room_inactive",
    "errors.enrollment_not_approved",
    "errors.join_session_first",
    "errors.permission_disabled",
    "auditLog.actions.enrollment_moved",
    "supervision.banner.recitations",
    "supervision.banner.progress",
    "supervision.teacher.createRoom",
  ];

  it("has every key in Arabic, English and French", () => {
    expect(keys.length).toBeGreaterThan(25);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("says «استماع» and «مشرفة» in Arabic, and keeps the admin's badge", () => {
    expect(lookup(ar, "liveSession.listen")).toBe("استماع");
    expect(lookup(ar, "liveSession.supervisorBadge")).toBe("مشرفة");
    expect(lookup(en, "liveSession.supervisorBadge")).toBe("Supervisor");
    expect(lookup(fr, "liveSession.supervisorBadge")).toBe("Superviseure");
    expect(lookup(ar, "liveSession.observerBadge")).toBe("الإدارة · استماع");
    expect(lookup(ar, "rolePermissions.groups.supervisors")).toBe("المشرفات");
    expect(lookup(ar, "enrollment.move.action")).toBe("نقل إلى حلقة أخرى");
  });
});

describe("AF-019 phase 5 fix-ups (browser pass)", () => {
  const keys = [
    "liveSession.observeLost.title",
    "liveSession.observeLost.body",
    "liveSession.observeLost.action",
    "sessions.primaryLiveHelperObserver",
    "sessions.primaryLiveHelperObserverCanEnd",
    "sessions.recitationsEmptyObserver",
    "wizard.shareTitleForTeacher",
    "share.inviteMessageForTeacher",
  ];

  it("has every key in Arabic, English and French", () => {
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("speaks to the observer in the feminine", () => {
    expect(lookup(ar, "liveSession.observeLost.title")).toBe("انتهى استماعكِ لهذه الحصة");
    expect(lookup(ar, "liveSession.observeLost.body")).toContain("صلاحياتكِ");
    expect(lookup(ar, "sessions.primaryLiveHelperObserver")).toContain("يمكنكِ الاستماع");
    expect(lookup(ar, "sessions.primaryLiveHelperObserverCanEnd")).toContain("إنهاؤها");
    expect(lookup(ar, "sessions.recitationsEmptyObserver")).toBe("ستظهر هنا تلاوات الطالبات فور تقييمها من الأميرة.");
  });

  it("the setup wizard names the teacher's halaqah, not «حلقتي»", () => {
    expect(lookup(ar, "wizard.shareTitleForTeacher")).toBe("حلقة الأميرة {{teacher}} جاهزة — شاركيها الآن لتجدها طالباتها");
    expect(lookup(ar, "share.inviteMessageForTeacher")).toContain("الأميرة {{teacher}}");
    for (const dict of [ar, en, fr]) {
      expect(lookup(dict, "wizard.shareTitleForTeacher")).toContain("{{teacher}}");
      expect(lookup(dict, "share.inviteMessageForTeacher")).toContain("{{teacher}}");
      expect(lookup(dict, "share.inviteMessageForTeacher")).toContain("{{name}}");
    }
    expect(lookup(ar, "share.inviteMessageForTeacher")).not.toContain("حلقتي");
  });
});
