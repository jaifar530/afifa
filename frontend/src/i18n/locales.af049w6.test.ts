// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 strings (A4 the مقرر's figures in its سورة, S2 the furthest آية
// per student, A5 the certificate fields and the الإنجاز pre-fill, WZ4 the
// next-year notice, T8 «سورة المقرر فقط»). A file of its own, as W5's.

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

const holes = (s: string) => [...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]).sort();

const added = [
  "courses.totals.surahDone",
  "courses.totals.surahDoneValue",
  "courses.totals.surahAverage",
  "courses.totals.surahAverageValue",
  "home.yearCourse.surahDone",
  "home.yearCourse.surahAverage",
  "recitations.surahProgressLine",
  "recitations.surahProgressNotStarted",
  "recitations.onlyCourseSurah",
  "supervision.teacher.students.surahProgress",
  "supervision.teacher.students.surahNotStarted",
  "certificates.builder.placeholders.course_name",
  "certificates.builder.placeholders.course_surah",
  "certificates.builder.placeholders.academic_year",
  "certificates.issue.roomRequiredCourse",
  "certificates.issue.achievementSuggested",
  "certificates.issue.courseFieldsEmpty",
  "certificates.issue.courseSurahEmpty",
  "inbox.kinds.course_next_year",
  "inbox.kinds.course_next_year_detail",
];

describe("AF-049 W6 strings (the second pass)", () => {
  it("has every new key in Arabic, English and French, with the same placeholders", () => {
    for (const key of added) {
      const want = holes(String(lookup(ar, key)));
      for (const [lang, dict] of Object.entries({ ar, en, fr })) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
        expect(holes(String(value)), `${lang}: ${key}`).toEqual(want);
      }
    }
  });

  it("takes the plan's Arabic (5.4) and writes figures as «label: number» with no plural", () => {
    expect(lookup(ar, "courses.totals.surahDone")).toBe("أتممن السورة");
    expect(lookup(ar, "courses.totals.surahAverage")).toBe("متوسط التقدّم في السورة");
    expect(lookup(ar, "home.yearCourse.surahDone")).toBe("أتممن السورة: {{done}} من {{students}}");
    expect(lookup(ar, "home.yearCourse.surahAverage")).toBe("متوسط التقدّم في السورة: {{n}}٪");
    expect(lookup(ar, "supervision.teacher.students.surahProgress")).toBe("التقدّم في السورة");
    expect(lookup(ar, "recitations.surahProgressLine")).toBe("التقدّم في السورة: الآية {{n}} من {{total}}");
    expect(lookup(ar, "recitations.onlyCourseSurah")).toBe("سورة المقرر فقط");
    expect(lookup(ar, "certificates.builder.placeholders.course_name")).toBe("اسم المقرر");
    expect(lookup(ar, "certificates.builder.placeholders.course_surah")).toBe("سورة المقرر");
    expect(lookup(ar, "certificates.builder.placeholders.academic_year")).toBe("العام الدراسي");
    expect(lookup(ar, "inbox.kinds.course_next_year")).toBe("حان وقت إعداد مقرر العام القادم");
    // {{course}} is the whole title («مقرر سورة الملك»).
    expect(
      String(lookup(ar, "inbox.kinds.course_next_year_detail"))
        .replace("{{course}}", "مقرر سورة الملك")
        .replace("{{year}}", "1448")
        .replace("{{date}}", "5 يوليو 2027"),
    ).toBe("ينتهي مقرر سورة الملك (1448) في 5 يوليو 2027.");
    for (const key of added) expect(String(lookup(ar, key)), key).not.toMatch(/{{count}}|آيات {{/);
  });

  // W1 (plan C13): the أميرة's recitation screens address her and name the student as a woman.
  it("words the recitation screens in the feminine (W1), and only those keys", () => {
    const reworded: Record<string, string> = {
      "recitations.student": "الطالبة",
      "recitations.selectSurah": "اختاري السورة",
      "recitations.notesPlaceholder": "أضيفي ملاحظاتكِ حول التلاوة...",
      "recitations.viewProgressForStudent": "عرض تقدّم الطالبة",
      "recitations.noMatchesDescription": "حاولي إزالة بعض المرشحات لتوسيع النتائج.",
      "recitations.filterStudent": "الطالبة",
      "recitations.allStudents": "كل الطالبات",
      "recitations.deletedStudent": "طالبة محذوفة",
      "recitations.selectStudent": "اختاري طالبة",
      "liveSession.gradeRecitationModalDescription": "قيّمي التلاوة واطّلعي على التقييمات في هذه الحلقة.",
      "liveSession.reciter": "القارئة",
      "liveSession.setReciterFirst": "عيّني قارئة أولًا",
      "liveSession.reopenConfirmBody": "يمكنكِ الإبقاء على التقييم أو مسحه. ستتمكّن الطالبة من تلاوة هذه الجولة مرّة أخرى.",
      "liveSession.adHocTitle": "إعطاء الميكروفون — حدّدي السورة والآية",
    };
    for (const [key, text] of Object.entries(reworded)) expect(lookup(ar, key), key).toBe(text);
    // Outside the recitation screens nothing was reworded by W1. AF-052 (fix 6)
    // then put the enrolment dialog of the حلقة pages in the feminine.
    expect(lookup(ar, "enrollment.selectStudent")).toBe("اختاري طالبة");
    // English and French keep theirs.
    expect(lookup(en, "recitations.selectSurah")).toBe("Select surah");
  });

  it("speaks to a woman", () => {
    expect(String(lookup(ar, "certificates.issue.achievementSuggested"))).toContain("يمكنكِ");
    expect(String(lookup(ar, "recitations.surahProgressNotStarted"))).toContain("لم تبدأ");
    expect(String(lookup(ar, "certificates.issue.roomRequiredCourse"))).toContain("فاختاري");
  });
});
