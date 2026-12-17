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

/** Plural forms only Arabic has (English and French have `_one` and `_other`). */
const ARABIC_ONLY_PLURAL = /_(zero|two|few|many)$/;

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
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
    expect(lookup(ar, "profile.oman.femaleOnlyNote")).toBe("النظام متاح للطالبات فقط");
    expect(lookup(ar, "adminSettings.nav")).toBe("الإعدادات");
  });

  it("has a label for the fallback university and every offered language", async () => {
    const { DEFAULT_UNIVERSITY, OFFERED_LANGUAGE_CODES } = await import("../data/profilePolicy");
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      // AF-023: institutions come from the API; this label is the fallback when the list fails.
      expect(typeof lookup(dict, `profile.universities.${DEFAULT_UNIVERSITY}`), `${lang}`).toBe("string");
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

  // AF-031 (plan 3.6) replaces D11 for one label: the `admin` role is «مدير النظام»
  // (Super admin); «الإدارة» stays the collective word in sentences.
  it("labels the roles مدير النظام, الأميرة and الطالبة in Arabic; English Super admin, Teacher, Student", () => {
    expect(lookup(ar, "auth.admin")).toBe("مدير النظام");
    expect(lookup(ar, "auth.teacher")).toBe("الأميرة");
    expect(lookup(ar, "auth.student")).toBe("الطالبة");
    expect(lookup(ar, "users.tabsAdmins")).toBe("مديرو النظام");
    expect(lookup(ar, "users.tabsTeachers")).toBe("الأميرات");
    expect(lookup(ar, "users.tabsStudents")).toBe("الطالبات");
    expect(lookup(en, "auth.admin")).toBe("Super admin");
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
    // AF-031: named in full (roleNames.test.ts checks every string).
    expect(lookup(ar, "auth.supervisor")).toBe("مشرفة الأميرات");
    expect(lookup(ar, "rolePermissions.switches.supervisor_manage.label")).toBe(
      "إدارة مشرفات الأميرات لسلاسل حلقات أميراتهن",
    );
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
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("says «استماع» and «مشرفة الأميرات» in Arabic, and keeps the admin's badge", () => {
    expect(lookup(ar, "liveSession.listen")).toBe("استماع");
    // AF-031: the supervisor's badge names her role in full; «الإدارة · استماع»
    // stays, for the super admin and platform staff alike.
    expect(lookup(ar, "liveSession.supervisorBadge")).toBe("مشرفة الأميرات");
    expect(lookup(en, "liveSession.supervisorBadge")).toBe("Teachers' supervisor");
    expect(lookup(fr, "liveSession.supervisorBadge")).toBe("Superviseure des enseignantes");
    expect(lookup(ar, "liveSession.observerBadge")).toBe("الإدارة · استماع");
    expect(lookup(ar, "rolePermissions.groups.supervisors")).toBe("مشرفات الأميرات");
    expect(lookup(ar, "enrollment.move.action")).toBe("نقل إلى سلسلة حلقات أخرى");
  });
});

describe("AF-023 institutions strings", () => {
  function leafKeys(node: unknown, prefix: string): string[] {
    if (node && typeof node === "object") {
      return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leafKeys(v, `${prefix}.${k}`));
    }
    return [prefix];
  }

  it("has the same institutions keys in Arabic, English and French", () => {
    const keys = leafKeys((ar as unknown as { institutions: unknown }).institutions, "institutions");
    expect(keys.length).toBeGreaterThan(30);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      expect(leafKeys((dict as unknown as { institutions: unknown }).institutions, "institutions").sort(), lang).toEqual(
        [...keys].sort(),
      );
      for (const key of [...keys, "errors.university_required"]) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
    expect(lookup(ar, "institutions.title")).toBe("الجامعات والكليات والمدارس");
    expect(lookup(ar, "institutions.form.placeholder")).toBe("اختاري جهة الدراسة");
    expect(lookup(ar, "institutions.form.label")).toBe("جهة الدراسة");
  });
});

describe("AF-024 course strings", () => {
  function leaves(node: unknown, prefix: string): string[] {
    if (node && typeof node === "object") {
      return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leaves(v, prefix ? `${prefix}.${k}` : k));
    }
    return [prefix];
  }

  it("has every courses.* key, the zone hint and the two switches in Arabic, English and French", () => {
    const keys = [
      ...leaves((ar as Record<string, unknown>).courses, "courses"),
      "sessionForm.timesInZone",
      "rolePermissions.groups.courses",
      ...["teacher_change_place", "teacher_change_series_time"].flatMap((s) =>
        ["label", "off", "description"].map((f) => `rolePermissions.switches.${s}.${f}`),
      ),
    ];
    expect(keys.length).toBeGreaterThan(150);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
    // English and French have no extra course keys either.
    for (const dict of [en, fr]) {
      expect(leaves((dict as Record<string, unknown>).courses, "courses").sort()).toEqual(
        leaves((ar as Record<string, unknown>).courses, "courses").sort(),
      );
    }
  });

  it("has a message for every refusal code the course screens know", async () => {
    const { courseErrorKey } = await import("../data/courses");
    const codes = Object.keys((ar as { courses: { errors: Record<string, string> } }).courses.errors);
    for (const code of codes) {
      const err = { isAxiosError: true, response: { data: { code } } };
      expect(courseErrorKey(err), code).toBe(`courses.errors.${code}`);
    }
    expect(lookup(ar, "courses.mySeries.closed")).toBe("إضافة سلسلة جديدة بعد بدء التسجيل تتم عن طريق مشرفتكِ");
    expect(lookup(ar, "courses.sessionN")).toBe("الحلقة {{n}}");
  });
});

// AF-024 label change (Arabic only): the session is «حلقة/الحلقات» and the
// room is «سلسلة حلقات/سلاسل الحلقات». No «حصة» is left anywhere in Arabic.
describe("AF-024 Arabic vocabulary", () => {
  function strings(node: unknown, path: string, out: [string, string][]): [string, string][] {
    if (typeof node === "string") out.push([path, node]);
    else if (node && typeof node === "object") {
      for (const [k, v] of Object.entries(node as Record<string, unknown>)) strings(v, path ? `${path}.${k}` : k, out);
    }
    return out;
  }

  it("has no «حصة» (or «حصص», «حصتك», …) left in the Arabic strings", () => {
    const left = strings(ar, "", []).filter(([, v]) => /(^|[^ء-ي])[وف]?[بك]?(ال|لل|ل)?حصّ?(ة|ص|ت)/u.test(v));
    expect(left).toEqual([]);
  });

  it("uses the new words for the session and the room", () => {
    expect(lookup(ar, "nav.sessions")).toBe("الحلقات");
    expect(lookup(ar, "nav.rooms")).toBe("سلاسل الحلقات");
    expect(lookup(ar, "rooms.addRoom")).toBe("إضافة سلسلة حلقات");
    expect(lookup(ar, "sessions.start")).toBe("بدء الحلقة");
    expect(lookup(ar, "rooms.forbiddenRoom")).toBe("لا يمكنك عرض هذه السلسلة.");
    // The live session keeps «الحلقة المباشرة» (it is a حلقة now).
    expect(lookup(ar, "rooms.liveSessionLinkAria")).toBe("الانضمام إلى الحلقة المباشرة — {{name}}");
    // English and French do not change.
    expect(lookup(en, "nav.rooms")).toBe("Halaqat");
  });
});

describe("AF-024 university e-mail strings", () => {
  function leafKeys(node: unknown, prefix: string): string[] {
    if (node && typeof node === "object") {
      return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leafKeys(v, `${prefix}.${k}`));
    }
    return [prefix];
  }

  it("has every key in Arabic, English and French", () => {
    const arDict = ar as unknown as { universityEmail: unknown; users: { universityEmail: unknown } };
    const keys = [
      ...leafKeys(arDict.universityEmail, "universityEmail"),
      ...leafKeys(arDict.users.universityEmail, "users.universityEmail"),
      "adminSettings.universitySwitch",
      "adminSettings.universitySwitchHelp",
      "institutions.fields.domains",
      "institutions.fields.domainsHelp",
      "institutions.domainsNone",
      "institutions.domainsList",
      "institutions.errors.invalid_domain",
      "institutions.errors.too_many_domains",
      "auditLog.actions.university_email_verified",
      "auditLog.details.universityEmailManual",
      "auditLog.details.universityEmailNone",
      "users.notifications.statuses.dropped",
      "users.notifications.templates.university_email_code",
      "errors.university_email_required",
    ];
    expect(keys.length).toBeGreaterThan(40);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
    expect(lookup(ar, "universityEmail.title")).toBe("التحقق من البريد الجامعي");
    expect(lookup(ar, "users.universityEmail.manualVerify")).toBe("تأكيد يدوي");
  });

  it("has a message for every refusal code of the server", async () => {
    const { UNIVERSITY_EMAIL_ERROR_CODES } = await import("../data/universityEmail");
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const code of UNIVERSITY_EMAIL_ERROR_CODES) {
        expect(typeof lookup(dict, `universityEmail.errors.${code}`), `${lang}: ${code}`).toBe("string");
      }
    }
  });
});

describe("AF-024 phase C registration strings", () => {
  it("has a message for every seat refusal on the page and in the shared errors, in Arabic, English and French", async () => {
    const { SEAT_ERROR_CODES } = await import("../data/seriesChoice");
    const shared = [
      "already_in_series",
      "series_full",
      "registration_not_open",
      "registration_closed",
      "series_not_confirmed",
      "series_inactive",
      "not_in_series",
      "not_a_series",
    ];
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const code of SEAT_ERROR_CODES) {
        expect(typeof lookup(dict, `courses.choose.errors.${code}`), `${lang}: choose ${code}`).toBe("string");
      }
      for (const code of shared) {
        expect(typeof lookup(dict, `errors.${code}`), `${lang}: errors.${code}`).toBe("string");
      }
      expect(typeof lookup(dict, "enrollment.openHerSeries"), lang).toBe("string");
    }
  });

  it("uses the owner's words in Arabic", () => {
    expect(lookup(ar, "courses.choose.title")).toBe("اختاري حلقتك");
    expect(lookup(ar, "courses.nav.choose")).toBe("اختاري حلقتك");
    expect(lookup(ar, "courses.choose.subscribe")).toBe("تأكيد الاشتراك");
    expect(lookup(ar, "courses.choose.switch")).toBe("الانتقال إلى هذه السلسلة");
    expect(lookup(ar, "courses.choose.full")).toBe("مكتملة");
  });
});

// AF-024 phase D: attendance, the banners, «حضور لم يؤخذ» and the in-app list.
describe("AF-024 phase D strings", () => {
  function leafKeys(node: unknown, prefix: string): string[] {
    if (node && typeof node === "object") {
      return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leafKeys(v, `${prefix}.${k}`));
    }
    return [prefix];
  }
  const arDict = ar as unknown as { attendance: unknown; inbox: unknown };

  it("has every attendance and inbox key, the switch and the audit words in Arabic, English and French", () => {
    const keys = [
      ...leafKeys(arDict.attendance, "attendance"),
      ...leafKeys(arDict.inbox, "inbox"),
      ...["label", "off", "description"].map((f) => `rolePermissions.switches.supervisor_edit_attendance.${f}`),
      "auditLog.actions.attendance_changed",
      "auditLog.actions.attendance_not_held_changed",
      "auditLog.details.attendanceChanged",
      "auditLog.details.notHeldSet",
      "auditLog.details.notHeldChanged",
      "auditLog.details.notHeldWithdrawn",
      "certificates.errors.attendance_open",
      "certificates.errors.attendance_below_required",
    ];
    expect(keys.length).toBeGreaterThan(100);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
    for (const dict of [en, fr]) {
      const d = dict as unknown as { attendance: unknown; inbox: unknown };
      expect(leafKeys(d.attendance, "attendance").sort()).toEqual(leafKeys(arDict.attendance, "attendance").sort());
      expect(leafKeys(d.inbox, "inbox").sort()).toEqual(
        leafKeys(arDict.inbox, "inbox")
          .filter((k) => !ARABIC_ONLY_PLURAL.test(k))
          .sort(),
      );
    }
  });

  it("has a message for every refusal code of the attendance endpoints", async () => {
    const { ATTENDANCE_ERROR_CODES, attendanceErrorKey } = await import("../data/attendance");
    for (const code of ATTENDANCE_ERROR_CODES) {
      const err = { isAxiosError: true, response: { data: { error: code, code } } };
      expect(attendanceErrorKey(err), code).toBe(`attendance.errors.${code}`);
      for (const [lang, dict] of Object.entries({ ar, en, fr })) {
        expect(typeof lookup(dict, `attendance.errors.${code}`), `${lang}: ${code}`).toBe("string");
      }
    }
  });

  it("says «أخذ الحضور» and «اعتماد الحضور», never «تسجيل الحضور»", () => {
    const all: string[] = [];
    const walk = (n: unknown) => {
      if (typeof n === "string") all.push(n);
      else if (n && typeof n === "object") Object.values(n as Record<string, unknown>).forEach(walk);
    };
    walk(ar);
    // AF-035 W4: no exemption, the plan's two sentences of 5.5 follow the rule too.
    expect(all.filter((v) => v.includes("تسجيل الحضور"))).toEqual([]);
    expect(lookup(ar, "meetLink.explainBody")).toContain("لأخذ الحضور تلقائيًا");
    expect(lookup(ar, "meetLink.broken")).toContain("ولا أخذ الحضور منها");
    expect(lookup(ar, "attendance.pageTitle")).toBe("أخذ الحضور");
    expect(lookup(ar, "attendance.confirm")).toBe("اعتماد الحضور");
    expect(lookup(ar, "attendance.allPresent")).toBe("الكل حاضرات");
    expect(lookup(ar, "attendance.notHeld.button")).toBe("لم تُعقد");
    expect(lookup(ar, "rolePermissions.switches.supervisor_edit_attendance.label")).toBe(
      "أخذ مشرفات الأميرات للحضور بدل أميراتهن",
    );
  });
});

// AF-024 phase E: change requests, the new year (copy, archive, figures).
describe("AF-024 phase E strings", () => {
  function leafKeys(node: unknown, prefix: string): string[] {
    if (node && typeof node === "object") {
      return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leafKeys(v, `${prefix}.${k}`));
    }
    return [prefix];
  }
  const arDict = ar as unknown as { changeRequests: unknown; courses: { clone: unknown } };

  it("has every change-request, copy, figure, inbox and audit key in Arabic, English and French", () => {
    const keys = [
      ...leafKeys(arDict.changeRequests, "changeRequests"),
      ...leafKeys(arDict.courses.clone, "courses.clone"),
      "courses.series.editSlot",
      "courses.series.slotEditHint",
      "courses.mySeries.closedRequests",
      "courses.totals.sessionsConfirmed",
      "courses.totals.attendanceRate",
      "courses.totals.attendanceOpen",
      "courses.totals.requests",
      "courses.totals.requestsValue",
      "courses.admin.archivedNote",
      "courses.admin.finishedNote",
      "courses.errors.course_not_finished",
      ...["time", "cancel", "series", "approved", "rejected"].map((k) => `inbox.kinds.change_request_${k}`),
      ...["change_request_approved", "change_request_rejected", "course_cloned", "course_archived", "course_unarchived"].map(
        (a) => `auditLog.actions.${a}`,
      ),
      ...["requestTime", "requestCancel", "requestSeries", "requestMoved", "note", "courseCloned"].map(
        (k) => `auditLog.details.${k}`,
      ),
      ...["label", "off", "description"].map((f) => `rolePermissions.switches.teacher_change_series_time.${f}`),
    ];
    expect(keys.length).toBeGreaterThan(90);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
    for (const dict of [en, fr]) {
      const d = dict as unknown as { changeRequests: unknown };
      expect(leafKeys(d.changeRequests, "changeRequests").sort()).toEqual(
        leafKeys(arDict.changeRequests, "changeRequests").sort(),
      );
    }
  });

  it("has a message for every refusal code of the change-request endpoints", async () => {
    const { CHANGE_REQUEST_ERROR_CODES, changeRequestErrorKey } = await import("../data/changeRequests");
    for (const code of CHANGE_REQUEST_ERROR_CODES) {
      const err = { isAxiosError: true, response: { data: { error: code, code } } };
      expect(changeRequestErrorKey(err), code).toBe(`changeRequests.errors.${code}`);
      for (const [lang, dict] of Object.entries({ ar, en, fr })) {
        expect(typeof lookup(dict, `changeRequests.errors.${code}`), `${lang}: ${code}`).toBe("string");
      }
    }
  });

  it("uses the owner's words in Arabic", () => {
    expect(lookup(ar, "changeRequests.askTitle")).toBe("طلب تغيير");
    expect(lookup(ar, "changeRequests.nav.mine")).toBe("طلباتي");
    expect(lookup(ar, "changeRequests.withdraw")).toBe("سحب الطلب");
    expect(lookup(ar, "courses.clone.action")).toBe("نسخ إلى سنة جديدة");
  });
});

// AF-024 fix pass 1: the new refusals, in-app kinds, audit words and the
// admin's institution control.
describe("AF-024 fix pass 1 strings", () => {
  it("has every new key in Arabic, English and French", async () => {
    const { AUDIT_ACTIONS } = await import("../data/auditLog");
    const keys = [
      "errors.institution_change_needs_admin",
      "errors.too_many_seat_changes",
      "errors.invalid_text",
      "errors.use_supervisor",
      "errors.use_series_capacity",
      "errors.not_a_series",
      "errors.course_read_only",
      "errors.series_has_history",
      "courses.choose.errors.too_many_seat_changes",
      "courses.errors.invalid_text",
      "courses.errors.place_in_use",
      "inbox.kinds.series_seat_subscribed",
      "inbox.kinds.series_seat_switched",
      "inbox.kinds.place_changed_all",
      "inbox.kinds.place_changed_one",
      ...["title", "current", "none", "change", "save", "hint", "saved"].map(
        (k) => `users.universityEmail.institution.${k}`,
      ),
      ...AUDIT_ACTIONS.map((a) => `auditLog.actions.${a}`),
    ];
    expect(AUDIT_ACTIONS).toContain("enrollment_removed");
    expect(AUDIT_ACTIONS).toContain("institution_changed");
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("knows the new seat and text refusals", async () => {
    const { seatErrorKey } = await import("../data/seriesChoice");
    const { courseErrorKey } = await import("../data/courses");
    const err = (code: string) => ({ isAxiosError: true, response: { data: { code } } });
    expect(seatErrorKey(err("too_many_seat_changes"))).toBe("courses.choose.errors.too_many_seat_changes");
    expect(courseErrorKey(err("invalid_text"))).toBe("courses.errors.invalid_text");
    expect(lookup(ar, "courses.errors.place_in_use")).toContain("تغيير اسمه");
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
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("speaks to the observer in the feminine", () => {
    expect(lookup(ar, "liveSession.observeLost.title")).toBe("انتهى استماعكِ لهذه الحلقة");
    expect(lookup(ar, "liveSession.observeLost.body")).toContain("صلاحياتكِ");
    expect(lookup(ar, "sessions.primaryLiveHelperObserver")).toContain("يمكنكِ الاستماع");
    expect(lookup(ar, "sessions.primaryLiveHelperObserverCanEnd")).toContain("إنهاؤها");
    expect(lookup(ar, "sessions.recitationsEmptyObserver")).toBe("ستظهر هنا تلاوات الطالبات فور تقييمها من الأميرة.");
  });

  it("the setup wizard names the teacher's halaqah, not «حلقتي»", () => {
    expect(lookup(ar, "wizard.shareTitleForTeacher")).toBe("سلسلة حلقات الأميرة {{teacher}} جاهزة — شاركيها الآن لتجدها طالباتها");
    expect(lookup(ar, "share.inviteMessageForTeacher")).toContain("الأميرة {{teacher}}");
    for (const dict of [ar, en, fr]) {
      expect(lookup(dict, "wizard.shareTitleForTeacher")).toContain("{{teacher}}");
      expect(lookup(dict, "share.inviteMessageForTeacher")).toContain("{{teacher}}");
      expect(lookup(dict, "share.inviteMessageForTeacher")).toContain("{{name}}");
    }
    expect(lookup(ar, "share.inviteMessageForTeacher")).not.toContain("حلقتي");
  });
});

describe("AF-030 join link, delivery and switch strings", () => {
  function leaves(node: unknown, prefix: string): string[] {
    if (node && typeof node === "object") {
      return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leaves(v, prefix ? `${prefix}.${k}` : k));
    }
    return [prefix];
  }

  it("has every key in Arabic, English and French", () => {
    const a = ar as unknown as Record<string, unknown>;
    const keys = [
      ...leaves(a.joinLink, "joinLink"),
      ...leaves(a.join, "join"),
      ...leaves(a.delivery, "delivery"),
      ...leaves(a.switch, "switch"),
      "adminSettings.meetSwitch",
      "adminSettings.meetSwitchHelp",
      "adminGoogle.meetHint",
      "attendance.meetProposal",
      "attendance.switched",
      "attendance.kind.meet",
      "attendance.evidence.inRoom",
      "attendance.evidence.opened",
      "attendance.evidence.notOpened",
      ...leaves((a.attendance as Record<string, unknown>).hits, "attendance.hits"),
    ];
    expect(keys.length).toBeGreaterThan(80);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("uses the wording of plan section 10", () => {
    expect(lookup(ar, "joinLink.title")).toBe("رابط الانضمام");
    expect(lookup(ar, "join.recorded")).toBe("تم تسجيل دخولكِ");
    expect(lookup(ar, "join.goMeet")).toBe("ادخلي إلى Google Meet");
    expect(lookup(ar, "join.teacherStartMeet")).toBe("ابدئي الحلقة وانتقلي إلى Google Meet");
    expect(lookup(ar, "join.notEnrolled")).toBe("هذا الرابط لطالبات سلسلة أخرى.");
    expect(lookup(ar, "join.unknown")).toBe("الرابط غير صحيح.");
    expect(lookup(ar, "delivery.title")).toBe("طريقة الحلقة");
    expect(lookup(ar, "switch.toMeet")).toBe("التحويل إلى Google Meet");
    expect(lookup(ar, "switch.notice")).toBe("انتقلت الحلقة إلى Google Meet");
    expect(lookup(ar, "switch.goNow")).toBe("انتقلي الآن");
    expect(lookup(ar, "switch.toAfifa")).toBe("العودة إلى غرفة عفيفة");
    expect(lookup(ar, "switch.alsoNext")).toBe("للحلقات القادمة أيضًا");
    expect(lookup(ar, "adminSettings.meetSwitch")).toBe("السماح بعقد الحلقات على Google Meet");
    expect(lookup(en, "join.recorded")).toBe("Your arrival is recorded");
    expect(lookup(ar, "joinLink.always")).toBe(
      "ادخلي إلى الحلقة من رابط عفيفة دائمًا: به يُسجَّل حضوركِ، ومنه تصلين إلى الغرفة أو إلى Google Meet أينما عُقدت الحلقة.",
    );
  });

  it("drops the masculine join strings of the old Meet button", () => {
    for (const dict of [ar, en, fr]) {
      expect(lookup(dict, "venue.join")).toBeUndefined();
      expect(lookup(dict, "venue.preparing")).toBeUndefined();
      expect(lookup(dict, "venue.connectFirst")).toBeUndefined();
    }
  });
});

describe("AF-035 / AF-036 / AF-039 strings", () => {
  function leaves(node: unknown, prefix: string, out: string[]): string[] {
    if (typeof node === "string") out.push(prefix);
    else if (node && typeof node === "object") {
      for (const [k, v] of Object.entries(node as Record<string, unknown>)) leaves(v, prefix ? `${prefix}.${k}` : k, out);
    }
    return out;
  }

  it("has every new key in Arabic, English and French", () => {
    const roots = ["meetLink", "googleConnection", "adminGoogleSettings", "adminReminders"];
    const keys = roots.flatMap((r) => leaves(lookup(ar, r), r, []));
    keys.push(
      "session.previousEnded",
      "session.previousEndedUntitled",
      "admin.google.grants",
      "delivery.inPersonHint",
      "delivery.afifaHint",
      "delivery.meetHint",
      ...[
        "session_auto_completed",
        "meet_space_created",
        "meet_space_replaced",
        "meet_space_retired",
        "google_connected",
        "google_disconnected",
      ].map((a) => `auditLog.actions.${a}`),
      ...["autoCompletedNext", "stillConnected", "googleScopeCalendar", "googleScopeMeet", "meetSpaceForSession", "meetSpaceForSeries"].map(
        (d) => `auditLog.details.${d}`,
      ),
      ...[
        "session_reminder_a",
        "session_reminder_a_time",
        "session_reminder_b",
        "session_reminder_b_minutes_other",
        "reminder_forecast",
        "reminder_forecast_detail",
        "email_month_80",
        "email_month_80_detail",
        "google_grants",
        "google_grants_guard",
      ].map((k) => `inbox.kinds.${k}`),
    );
    expect(keys.length).toBeGreaterThan(120);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("takes the plan's Arabic word for word (5.5, 5.9.9)", () => {
    expect(lookup(ar, "meetLink.auto")).toBe("تنشئه عفيفة في حسابكِ على Google");
    expect(lookup(ar, "meetLink.paste")).toBe("ألصق رابطي");
    expect(lookup(ar, "meetLink.connectAndCreate")).toBe("اربطي Google وأنشئي الرابط");
    expect(lookup(ar, "meetLink.newNow")).toBe("رابط جديد الآن");
    expect(lookup(ar, "meetLink.backToMeet")).toBe("العودة إلى Google Meet");
    expect(lookup(ar, "session.previousEnded")).toBe("أُنهيت حلقتكِ السابقة «{{title}}» تلقائيًا لأن وقتها انتهى.");
    expect(lookup(en, "session.previousEnded")).toBe("Your previous session “{{title}}” was ended automatically because its time was over.");
    expect(lookup(ar, "admin.google.grants")).toBe("أميرات منحن إذن Google: {{n}} من 100 (حد Google إلى أن تنتهي المراجعة)");
  });
});

describe("AF-035 W2 strings (attendance from Meet, join page, course field)", () => {
  it("has every att.meet, course and new join/attendance key in Arabic, English and French", () => {
    const keys: string[] = [];
    const walk = (node: unknown, prefix: string) => {
      if (typeof node === "string") keys.push(prefix);
      else if (node && typeof node === "object") {
        for (const [k, v] of Object.entries(node)) walk(v, prefix ? `${prefix}.${k}` : k);
      }
    };
    walk(lookup(ar, "att"), "att");
    walk(lookup(ar, "course"), "course");
    keys.push("join.sameAccount", "join.waitingTeacherPhone", "attendance.errors.records_expired");
    expect(keys.length).toBeGreaterThan(55);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        if (lang !== "ar" && ARABIC_ONLY_PLURAL.test(key)) continue;
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("takes the plan's 5.9.9 table word for word, Arabic and English", () => {
    const table: [string, string, string][] = [
      ["join.sameAccount", "ادخلي Google Meet بحساب Google نفسه الذي تدخلين به عفيفة ({{email}}) حتى يُسجَّل حضوركِ تلقائيًا.", "Enter Google Meet with the same Google account you use for Afifa ({{email}}) so that your attendance is recorded automatically."],
      ["join.waitingTeacherPhone", "لم تبدأ الأميرة الحلقة بعد. سيظهر زر الدخول هنا عند بدئها.", "The session has not started yet. The button to enter will appear here when it does."],
      ["att.meet.left", "يحتاج قراركِ: بقيت {{n}} من {{total}}", "Needs your decision: {{n}} of {{total}} left"],
      ["att.meet.unknownHeading", "في الاجتماع ولم نتعرّف عليهن ({{n}})", "In the meeting and not recognised ({{n}})"],
      ["att.meet.guest", "ضيفة بلا حساب Google", "Guest without a Google account"],
      ["att.meet.unregistered", "حساب Google غير مسجّل في عفيفة", "A Google account not registered in Afifa"],
      ["att.meet.otherUser", "مسجّلة في عفيفة وليست من طالبات هذه السلسلة", "Registered in Afifa, not a student of this series"],
      ["att.meet.maybe", "ربما: {{name}}", "Perhaps: {{name}}"],
      ["att.meet.yesHer", "نعم، هي", "Yes, that is her"],
      ["att.meet.choose", "اختاري طالبة", "Choose a student"],
      ["att.meet.notMine", "ليست من طالباتي", "Not one of my students"],
      ["att.meet.thisIsMe", "هذه أنا", "This is me"],
      ["att.meet.remember", "تذكّري هذا الحساب لها في هذه السلسلة", "Remember this account for her in this series"],
      ["att.meet.missingHeading", "طالبات لم يظهرن في الاجتماع ({{n}})", "Students not seen in the meeting ({{n}})"],
      ["att.meet.openedNotSeen", "فتحت رابط عفيفة {{time}} ولم تظهر في Meet", "Opened the Afifa link at {{time}} and was not seen in Meet"],
      ["att.meet.neverOpened", "لم تفتح الرابط", "Did not open the link"],
      ["att.meet.inMeet", "في Google Meet من {{from}} إلى {{to}} ({{m}} د)", "In Google Meet from {{from}} to {{to}} ({{m}} min)"],
      ["att.meet.viaRemembered", "بحساب آخر أكّدتِه", "Through another account you confirmed"],
      ["att.meet.notHer", "ليست هي", "That is not her"],
      ["att.meet.autoConfirmed", "اعتُمد تلقائيًا من Google Meet", "Confirmed automatically from Google Meet"],
      ["att.meet.autoClosed", "أُغلق تلقائيًا دون مراجعة", "Closed automatically without review"],
      ["att.meet.notRegisteredNote", "دخلت حلقتكِ مشاركة غير مسجّلة. إن لم تعرفيها فأنشئي رابطًا جديدًا.", "Someone who is not registered was in your session. If you do not know her, make a new link."],
      ["att.meet.waiting", "ننتظر قائمة الحضور من Google…", "Waiting for the attendance list from Google…"],
      ["att.meet.none", "لم تصل قائمة من Google؛ هذا ما سجّله رابط عفيفة.", "No list came from Google; this is what the Afifa link recorded."],
      ["att.meet.refetch", "أعيدي الجلب من Google", "Fetch again from Google"],
      ["att.meet.editedByTeacher", "عدّلتها الأميرة", "Changed by the circle leader"],
      ["course.minPresence", "أقل مدة حضور في Google Meet لتُحسب الطالبة حاضرة (% من مدة الحلقة)", "Minimum stay in Google Meet to count as attended (% of the session's length)"],
    ];
    // W4: four rows of the plan's table were reworded for Arabic number
    // agreement (summary, shortStay, autoConfirmedNote, reminderLeft); they are
    // pinned in `plurals.af035w4.test.tsx`.
    expect(table.length).toBe(27);
    for (const [key, arabic, english] of table) {
      expect(lookup(ar, key), key).toBe(arabic);
      expect(lookup(en, key), key).toBe(english);
    }
    // 5.9.5's own words for «اعتماد» with nothing left.
    expect(lookup(ar, "att.meet.confirmNothingLeft")).toBe("اعتماد (لا شيء متبقٍّ)");
  });
});

describe("AF-035 W3 strings (follow-ups after B2 and B3)", () => {
  // Grown commit by commit; each key must be a non-empty string in ar, en and fr.
  const W3_KEYS = [
    "meetLink.openUnmanaged",
    "meetLink.errors.room_archived",
    "meetLink.errors.not_found",
    "meetLink.errors.invalid_code",
    "meetLink.errors.refresh_token_missing",
    "googleCalendar.errors.scope_missing",
    "googleCalendar.errors.google_error",
    "googleCalendar.errors.google_cap_reached",
    "googleCalendar.errors.not_offered",
    "adminGoogleSettings.testersErrors.too_many_testers",
    "adminGoogleSettings.testersErrors.unknown_user",
    "att.meet.remembered.teacherAccount",
    "auditLog.actions.session_auto_started",
    "auditLog.details.autoStartedOwner",
    "auditLog.details.autoStartedIdentity",
    "auditLog.details.autoStartedInMeet",
    "auditLog.details.meetSpaceLost",
    "auditLog.details.meetSpaceTeacherChanged",
    "auditLog.system",
    "adminGoogle.grantsLabel",
    "adminGoogle.grantsHint",
    "adminGoogle.settingsLink",
    ...[
      "meet_space_lost",
      "meet_space_no_permission",
      "meet_space_teacher_made",
      "meet_space_teacher_not_made",
      "meet_space_for_session",
      "review",
      "newLinkAction",
      "openSeries",
    ].map((k) => `inbox.kinds.${k}`),
  ];

  it("has every W3 key in Arabic, English and French", () => {
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of W3_KEYS) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("the notices never hold a Meet address, and «مراجعة» is the plan's word", () => {
    for (const dict of [ar, en, fr]) {
      const kinds = lookup(dict, "inbox.kinds") as Record<string, string>;
      for (const v of Object.values(kinds)) expect(v).not.toContain("meet.google.com");
    }
    expect(lookup(ar, "inbox.kinds.review")).toBe("مراجعة");
    expect(lookup(ar, "inbox.kinds.openSeries")).toBe(lookup(ar, "delivery.title"));
  });

  it("takes the brief's audit words", () => {
    expect(lookup(ar, "auditLog.actions.session_auto_started")).toBe("بدأت الحلقة تلقائيًا");
    expect(lookup(ar, "auditLog.details.meetSpaceLost")).toBe("استُبدلت غرفة Meet لأن Google لم يعد يجدها");
  });

  it("takes the plan's 5.4 line for a start on a room Afifa no longer manages, word for word", () => {
    expect(lookup(ar, "meetLink.openUnmanaged")).toBe(
      "انقطع الربط مع Google. من عناصر تحكم المضيف في Meet اجعلي الدخول \"مفتوح\"، أو اقبلي الطالبات يدويًا، ثم أعيدي الربط من ملفكِ.",
    );
  });
});

describe("AF-042 help videos strings", () => {
  function leaves(node: unknown, prefix: string): string[] {
    if (node && typeof node === "object") {
      return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leaves(v, prefix ? `${prefix}.${k}` : k));
    }
    return [prefix];
  }

  it("has every help.* key, and the audit line, in Arabic, English and French", () => {
    const keys = [
      ...leaves((ar as unknown as { help: unknown }).help, "help"),
      "auditLog.actions.help_video_changed",
      "auditLog.details.helpVideo_created",
      "auditLog.details.helpVideo_updated",
      "auditLog.details.helpVideo_deleted",
      "auditLog.details.helpVideosImported",
    ];
    expect(keys.length).toBeGreaterThan(100);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("uses the owner's words: the label and the screen-reader name", () => {
    expect(lookup(ar, "help.guide.label")).toBe("شرح بالفيديو");
    expect(lookup(ar, "help.guide.aria")).toBe("فيديو عن هذه الصفحة: {{title}}");
    expect(lookup(en, "help.guide.label")).toBe("Video guide");
    expect(lookup(ar, "help.nav")).toBe("فيديوهات الشرح");
    expect(lookup(ar, "help.startHere")).toBe("ابدئي من هنا");
  });
});

describe("AF-050 guidance strings", () => {
  function leaves(node: unknown, prefix: string): string[] {
    if (node && typeof node === "object") {
      return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leaves(v, prefix ? `${prefix}.${k}` : k));
    }
    return [prefix];
  }

  it("has every guidance.* key in Arabic, English and French, and no extra", () => {
    const keys = leaves((ar as Record<string, unknown>).guidance, "guidance");
    expect(keys.length).toBeGreaterThan(100);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
      expect(leaves((dict as Record<string, unknown>).guidance, "guidance").sort()).toEqual([...keys].sort());
    }
  });

  it("speaks to a woman in Arabic: the card title and the menu reasons", () => {
    expect(lookup(ar, "guidance.card.title")).toBe("ابدئي من هنا");
    expect(lookup(ar, "guidance.menu.noCertificates")).toBe("لا شهادات بعد");
    expect(lookup(ar, "guidance.menu.afterSeries")).toBe("بعد إضافة حلقاتكِ");
    expect(lookup(ar, "guidance.steps.staff.year.title")).toBe("جهّزي مقرر العام");
    expect(lookup(ar, "home.studentEmptyCta")).toBe("اختاري حلقتكِ");
    expect(lookup(ar, "recitations.emptyTeacherDescription")).toBe("سجّلي تلاوة طالباتكِ أثناء الحلقة أو بعدها لمتابعة تقدّمهن.");
  });
});

describe("AF-049 W3 strings (the سورة when teaching)", () => {
  const keys = [
    "recitations.courseSurah",
    "recitations.courseSurahMark",
    "recitations.outsideCourse",
    "recitations.backToCourseSurah",
    "liveSession.courseSurah",
    "mushaf.navigator.courseSurah",
  ];

  it("has every new key in Arabic, English and French", () => {
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("keeps the {{surah}} placeholder in every language", () => {
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of ["recitations.outsideCourse", "liveSession.courseSurah", "mushaf.navigator.courseSurah"]) {
        expect(String(lookup(dict, key)), `${lang}: ${key}`).toContain("{{surah}}");
      }
    }
  });

  it("takes the plan's Arabic (5.4) word for word", () => {
    expect(lookup(ar, "recitations.courseSurah")).toBe("سورة المقرر");
    expect(lookup(ar, "recitations.courseSurahMark")).toBe("المقرر");
    expect(lookup(ar, "recitations.backToCourseSurah")).toBe("العودة إلى سورة المقرر");
    expect(lookup(ar, "recitations.outsideCourse")).toBe(
      "هذه التلاوة خارج سورة المقرر (سورة {{surah}}). تُحفظ في السجل ولا تُحسب في تقدّم المقرر.",
    );
    expect(lookup(ar, "liveSession.courseSurah")).toBe("المقرر: سورة {{surah}}");
    expect(lookup(ar, "mushaf.navigator.courseSurah")).toBe("سورة المقرر: {{surah}}");
  });
});

describe("AF-049 W1 strings (the set-up wizard and the سورة of a مقرر)", () => {
  const setupKeys = (prefix: string, node: unknown): string[] =>
    node && typeof node === "object"
      ? Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => setupKeys(`${prefix}.${k}`, v))
      : [prefix];
  const keys = [
    "courses.courseTitle",
    "courses.courseTitleWithYear",
    ...setupKeys("courses.setup", (ar as { courses: { setup: unknown } }).courses.setup),
    ...["surah", "customName", "customNameHelp", "willShow", "surahLine", "attendanceValues", "lateAfter", "reminderAfter", "noticeHour", "editDays", "certificatePercent", "valuesValue"].map(
      (k) => `courses.fields.${k}`,
    ),
    ...["noSurah", "chooseSurah", "surahChangeConfirm", "emptyOne", "emptyOneHint", "startSetup"].map((k) => `courses.admin.${k}`),
    ...["year_has_course", "surah_required", "invalid_surah"].map((k) => `courses.errors.${k}`),
    "auditLog.actions.course_surah_changed",
    ...["courseSurahChanged", "courseSurahSet", "courseSurahCleared", "seriesRenamed"].map((k) => `auditLog.details.${k}`),
  ];

  it("has every new key in Arabic, English and French", () => {
    expect(keys.length).toBeGreaterThan(70);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });

  it("keeps the placeholders of every key in every language", () => {
    const holes = (s: string) => [...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]).sort();
    for (const key of keys) {
      const want = holes(String(lookup(ar, key)));
      for (const [lang, dict] of Object.entries({ en, fr })) expect(holes(String(lookup(dict, key))), `${lang}: ${key}`).toEqual(want);
    }
  });

  it("the new refusals carry no placeholder (some screens show them through t(key) alone)", () => {
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const code of ["year_has_course", "surah_required", "invalid_surah"]) {
        expect(String(lookup(dict, `courses.errors.${code}`)), `${lang}: ${code}`).not.toContain("{{");
      }
    }
  });

  it("takes the plan's Arabic (5.4) for the title and the wizard's key lines", () => {
    expect(lookup(ar, "courses.courseTitle")).toBe("مقرر {{course}}");
    expect(lookup(ar, "courses.courseTitleWithYear")).toBe("مقرر {{course}} · {{year}}");
    expect(lookup(en, "courses.courseTitle")).toBe("{{course}} course");
    expect(lookup(ar, "courses.setup.title")).toBe("إعداد مقرر العام");
    expect(lookup(ar, "courses.setup.titleSeveral")).toBe("إعداد مقرر");
    expect(lookup(ar, "courses.setup.step")).toBe("الخطوة {{n}} من {{total}} · {{name}}");
    expect(lookup(ar, "courses.setup.calendar.afterLast")).toBe("يجب أن يبدأ التسجيل بعد انتهاء مقرر العام {{year}} في {{date}}.");
    expect(lookup(ar, "courses.setup.calendar.lastStillRuns")).toBe("مقرر العام {{year}} قائم حتى {{date}}. بعد النشر ترى الأميرات العامين معًا.");
    expect(lookup(ar, "courses.setup.year.hasCourse")).toBe("لهذا العام مقرره: {{course}}. لكل عام مقرر واحد.");
    expect(lookup(ar, "courses.setup.done.publishFailed")).toBe("أُنشئ المقرر مسودة وتعذّر نشره. حاولي النشر مرة أخرى.");
    expect(lookup(ar, "courses.setup.review.publish")).toBe("إنشاء ونشر المقرر");
    expect(lookup(ar, "courses.setup.review.draft")).toBe("حفظ مسودة دون نشر");
    expect(lookup(ar, "courses.fields.surahLine")).toBe("سورة {{surah}} · عدد آياتها {{n}}");
    expect(lookup(ar, "courses.admin.emptyOne")).toBe("لم يُعدّ مقرر بعد.");
    expect(lookup(ar, "courses.admin.startSetup")).toBe("ابدئي إعداد مقرر العام");
  });
});

describe("AF-049 W2 strings (one مقرر everywhere)", () => {
  const added = [
    ...["perYear", "perYearOne", "perYearSeveral", "severalRefused", "severalYear"].map((k) => `courses.settings.${k}`),
    ...["totalsOne", "setupNext", "archiveOne", "archiveOneConfirm", "archiveOneDone", "renameDoneOne"].map((k) => `courses.years.${k}`),
    "courses.overview.seriesCount",
    "courses.oneCourse.ayahs",
    "courses.errors.several_courses_in_year",
  ];
  const reworded = [
    "courses.choose.description",
    "courses.choose.oneSeries",
    "courses.choose.noCourse",
    "courses.choose.noCourseHint",
    "courses.overview.noYear",
    "courses.errors.course_overlap",
    "courses.errors.app_settings_required",
  ];
  const holes = (s: string) => [...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]).sort();

  it("has every new and reworded key in Arabic, English and French, with the same placeholders", () => {
    for (const key of [...added, ...reworded]) {
      const want = holes(String(lookup(ar, key)));
      for (const [lang, dict] of Object.entries({ ar, en, fr })) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
        expect(holes(String(value)), `${lang}: ${key}`).toEqual(want);
      }
    }
  });

  it("keeps the refusals free of placeholders (some screens show them through t(key) alone)", () => {
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const code of ["several_courses_in_year", "course_overlap", "app_settings_required"]) {
        expect(String(lookup(dict, `courses.errors.${code}`)), `${lang}: ${code}`).not.toContain("{{");
      }
    }
  });

  it("takes the plan's Arabic (4.4, 5.4) word for word", () => {
    expect(lookup(ar, "courses.settings.perYear")).toBe("عدد المقررات في العام");
    expect(lookup(ar, "courses.settings.perYearOne")).toBe("مقرر واحد: سورة واحدة لكل الطالبات في العام الدراسي");
    expect(lookup(ar, "courses.settings.perYearSeveral")).toBe("عدة مقررات: لكل مقرر سورته، وتختار الطالبة أحدها");
    expect(lookup(ar, "courses.years.setupNext")).toBe("إعداد العام القادم");
    expect(lookup(ar, "courses.years.archiveOne")).toBe("أرشفة مقرر العام");
    expect(lookup(ar, "courses.years.totalsOne")).toBe("السلاسل: {{series}} · المقاعد المشغولة: {{enrolled}}");
    expect(lookup(ar, "courses.choose.description")).toBe("اختاري سلسلة الحلقات التي تناسبكِ.");
    expect(lookup(ar, "courses.choose.oneSeries")).toBe(
      "لكل طالبة سلسلة واحدة في العام الدراسي. يمكنكِ الانتقال إلى سلسلة أخرى أو المغادرة ما دامت فترة التسجيل مفتوحة.",
    );
    expect(lookup(ar, "courses.choose.noCourse")).toBe("لم يُفتح مقرر هذا العام بعد");
    expect(lookup(ar, "courses.choose.noCourseHint")).toBe("ستظهر سلاسل الحلقات هنا عند فتحه.");
    expect(lookup(ar, "courses.overview.noYear")).toBe("لم يُفتح مقرر هذا العام بعد.");
    expect(lookup(ar, "courses.overview.seriesCount")).toBe("السلاسل: {{count}}");
    expect(lookup(ar, "courses.oneCourse.ayahs")).toBe("عدد آياتها {{n}}");
    // The whole refusal for one year reads as the plan's 5.4 text.
    const year = String(lookup(ar, "courses.settings.severalYear"))
      .replace("{{year}}", "١٤٤٨هـ")
      .replace("{{courses}}", "سورة مريم، سورة الحج");
    expect(String(lookup(ar, "courses.settings.severalRefused")).replace("{{years}}", year)).toBe(
      "لا يمكن التحويل إلى مقرر واحد: في العام ١٤٤٨هـ أكثر من مقرر (سورة مريم، سورة الحج). أرشفي ما انتهى منها أولًا.",
    );
  });

  it("no longer names «المقررات المتوازية» in a refusal, and speaks of one مقرر a year on the student's page", () => {
    for (const code of ["course_overlap", "app_settings_required"])
      expect(String(lookup(ar, `courses.errors.${code}`)), code).not.toContain("المتوازية");
    for (const key of ["courses.choose.description", "courses.choose.oneSeries", "courses.choose.noCourse", "courses.overview.noYear"])
      expect(String(lookup(ar, key)), key).not.toMatch(/المقررات|مقررات/);
  });
});

describe("AF-049 W4 strings (the student's مقرر card and her progress in the سورة)", () => {
  const keys = [
    ...[
      "title",
      "titleEnded",
      "surah",
      "assessment",
      "assessmentEnded",
      "progress",
      "lastGrade",
      "grades",
      "notStarted",
      "done",
      "others",
      "openSurah",
      "noSurah",
      "series",
    ].map((k) => `studentHome.course.${k}`),
    ...[
      "progressInCourse",
      "progressInCourseHers",
      "progressInCourseNotStarted",
      "progressInCourseNotStartedHers",
      "progressInCourseDone",
      "progressInCourseDoneHers",
      "progressInCourseGrades",
      "ayahsOfSurah",
      "reachedAyah",
      "reachedAyahHers",
      "otherSurahs",
      "outsideCourseMark",
    ].map((k) => `recitations.${k}`),
    "home.quranMapDescriptionCourse",
  ];
  const holes = (s: string) => [...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]).sort();

  it("has every new key in Arabic, English and French, with the same placeholders", () => {
    for (const key of keys) {
      const want = holes(String(lookup(ar, key)));
      for (const [lang, dict] of Object.entries({ ar, en, fr })) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
        expect(holes(String(value)), `${lang}: ${key}`).toEqual(want);
      }
    }
  });

  it("uses no {{count}} plural for آيات (contract 6)", () => {
    for (const key of keys) expect(String(lookup(ar, key)), key).not.toContain("{{count}}");
  });

  it("pins the assessment line, word for word (plan 5.4)", () => {
    expect(lookup(ar, "studentHome.course.assessment")).toBe("تقييمكِ هذا العام في سورة {{surah}}.");
    expect(lookup(en, "studentHome.course.assessment")).toBe("This year you are assessed on Surah {{surah}}.");
  });

  it("takes the plan's Arabic (5.4) word for word", () => {
    expect(lookup(ar, "studentHome.course.title")).toBe("مقرركِ هذا العام");
    expect(lookup(ar, "studentHome.course.surah")).toBe("سورة {{surah}}");
    expect(lookup(ar, "studentHome.course.progress")).toBe("{{covered}} من {{total}} آية");
    expect(lookup(ar, "studentHome.course.notStarted")).toBe("لم تبدئي التلاوة في هذه السورة بعد.");
    expect(lookup(ar, "studentHome.course.done")).toBe("أتممتِ السورة كاملة. بارك الله فيكِ.");
    expect(lookup(ar, "studentHome.course.others")).toBe("تلاواتكِ في سور أخرى تبقى في سجلّكِ، ولا تُحسب في تقدّم المقرر.");
    expect(lookup(ar, "studentHome.course.openSurah")).toBe("افتحي السورة في المصحف");
    expect(lookup(ar, "studentHome.course.noSurah")).toBe("مقرركِ هذا العام: {{course}}");
    expect(lookup(ar, "recitations.progressInCourse")).toBe("تقدّمكِ في سورة المقرر");
    expect(lookup(ar, "recitations.progressInCourseHers")).toBe("تقدّمها في سورة المقرر");
    expect(lookup(ar, "recitations.ayahsOfSurah")).toBe("آيات سورة {{surah}}");
    expect(lookup(ar, "recitations.reachedAyah")).toBe("وصلتِ إلى الآية {{n}}");
    expect(lookup(ar, "recitations.reachedAyahHers")).toBe("الآية {{n}} من {{total}}");
    expect(lookup(ar, "recitations.otherSurahs")).toBe("تلاوات في سور أخرى: {{n}}");
    expect(lookup(ar, "recitations.outsideCourseMark")).toBe("خارج المقرر");
    expect(lookup(ar, "home.quranMapDescriptionCourse")).toBe(
      "مربّع سورة مقرركِ محاط بإطار. تمتلئ بقية المربّعات إذا تلوتِ سورها مع أميرتكِ.",
    );
  });

  it("keeps «خريطتك للقرآن» as it was for a student with no مقرر", () => {
    expect(lookup(ar, "home.quranMapDescription")).toBe("١١٤ سورة. يمتلئ كل مربّع عند إتمام السورة مع أميرة سلسلة حلقاتك.");
  });
});

describe("AF-049 fix 1 strings (placeholder of the سورة picker, the values lines)", () => {
  it("has the picker's placeholder in Arabic, English and French", () => {
    expect(lookup(ar, "courses.fields.surahPlaceholder")).toBe("اختاري السورة");
    expect(lookup(en, "courses.fields.surahPlaceholder")).toBe("Choose a surah");
    expect(lookup(fr, "courses.fields.surahPlaceholder")).toBe("Choisissez une sourate");
  });

  it("writes the values as «label (unit): number», so no Arabic plural is needed", () => {
    expect(lookup(ar, "courses.fields.valuesValue")).toBe(
      "التأخر بعد (دقيقة): {{late}} · تذكير الأميرة بعد (دقيقة): {{reminder}} · ساعة تنبيه مشرفة الأميرات: {{hour}} · التعديل (يوم): {{days}} · الشهادة: {{percent}}٪",
    );
    expect(lookup(ar, "courses.fields.defaultsValue")).toBe("المقاعد: {{capacity}}، مدة الحلقة (دقيقة): {{minutes}}");
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of ["courses.fields.valuesValue", "courses.fields.defaultsValue"]) {
        const value = String(lookup(dict, key));
        // Every number follows a colon: nothing counts a noun after it.
        expect(value, `${lang}: ${key}`).not.toMatch(/\}\}\s*[^\s·،,:%٪h]/u);
        expect(value, `${lang}: ${key}`).not.toMatch(/(دقيقة|يومًا|مقعدًا)\s*$|\{\{\w+\}\} (دقيقة|يومًا|مقعدًا|min|days|seats|jours|places)/u);
      }
    }
    for (const dict of [en, fr]) {
      expect(String(lookup(dict, "courses.fields.defaultsValue"))).toMatch(/: ?{{capacity}}/);
    }
  });
});
