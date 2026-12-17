// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (A5): the three مقرر fields of the certificate templates (B3's
// registry: after `room_name`, `requires: "course"`): listed for the builder
// with samples, needing a halaqah at issue, and the issue page's notes.

import { describe, expect, it } from "vitest";
import {
  COURSE_PLACEHOLDERS,
  courseFieldsIn,
  courseFieldsNote,
  docNeeds,
  emptyDoc,
  needsFromPlaceholders,
  newTextElement,
  PLACEHOLDER_KEYS,
  PLACEHOLDER_SAMPLES,
} from "./certificates";

describe("the مقرر's certificate fields (A5)", () => {
  it("lists them after room_name, as the server's registry", () => {
    const i = PLACEHOLDER_KEYS.indexOf("room_name");
    expect(PLACEHOLDER_KEYS.slice(i, i + 5)).toEqual(["room_name", "course_name", "course_surah", "academic_year", "achievement"]);
    expect(COURSE_PLACEHOLDERS).toEqual(["course_name", "course_surah", "academic_year"]);
  });

  it("gives the builder the server's samples", () => {
    expect(PLACEHOLDER_SAMPLES.course_name).toBe("مقرر سورة الملك");
    expect(PLACEHOLDER_SAMPLES.course_surah).toBe("سورة الملك");
    expect(PLACEHOLDER_SAMPLES.academic_year).toBe("1448هـ");
  });

  it("needs a halaqah when a template prints any of them (room_required otherwise)", () => {
    for (const key of COURSE_PLACEHOLDERS) expect(needsFromPlaceholders([key]).room, key).toBe(true);
    const doc = emptyDoc();
    expect(docNeeds({ ...doc, elements: [newTextElement(doc, "{{student_full_name}} — {{academic_year}}")] })).toEqual({
      room: true,
      achievement: false,
      grade: false,
    });
    expect(needsFromPlaceholders(["student_full_name", "achievement"]).room).toBe(false);
  });

  it("tells which fields a template prints", () => {
    expect(courseFieldsIn(["student_full_name"])).toEqual({ any: false, surah: false, only: false });
    expect(courseFieldsIn(["course_name", "academic_year"])).toEqual({ any: true, surah: false, only: true });
    expect(courseFieldsIn(["teacher_name", "course_surah"])).toEqual({ any: true, surah: true, only: false });
  });

  it("says when they stay empty for the chosen series", () => {
    const all = courseFieldsIn(["course_name", "course_surah", "academic_year"]);
    const nameOnly = courseFieldsIn(["course_name"]);
    expect(courseFieldsNote(all, { course_id: null, course_surah: null })).toBe("courseFieldsEmpty");
    expect(courseFieldsNote(all, { course_id: "c1", course_surah: null })).toBe("courseSurahEmpty");
    expect(courseFieldsNote(nameOnly, { course_id: "c1", course_surah: null })).toBeNull();
    expect(courseFieldsNote(all, { course_id: "c1", course_surah: 67 })).toBeNull();
    expect(courseFieldsNote(courseFieldsIn(["room_name"]), { course_id: null })).toBeNull();
    expect(courseFieldsNote(all, null)).toBeNull();
  });
});
