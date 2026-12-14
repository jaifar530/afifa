// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-035 phase W3, item 1: the refusal codes the merged server really sends
// (read in `api/handlers/meet_attendance.rs`, `google/meet_space.rs`,
// `google/connection.rs`, `google/handlers.rs`) each read in words.

import { beforeAll, describe, expect, it } from "vitest";
import i18n from "../i18n";
import { ATTENDANCE_ERROR_CODES, attendanceErrorKey } from "./attendance";
import { meetLinkErrorMessage } from "./venue";
import { testersErrorKey } from "./google";

function refusal(code: string) {
  return { isAxiosError: true, response: { status: 409, data: { error: code, code } } };
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

describe("W3: the server's codes, in words", () => {
  it("the leftovers' refusals (B3) each have their own attendance message", () => {
    const b3 = [
      "meet_attendance_off",
      "meet_not_read",
      "participant_not_unknown",
      "nothing_to_undo",
      "not_a_meet_sheet",
      "google_unavailable",
      "records_expired",
      "attendance_unknown_student",
      "attendance_too_early",
      "session_cancelled",
      "not_found",
    ];
    for (const code of b3) {
      expect(ATTENDANCE_ERROR_CODES as readonly string[], code).toContain(code);
      expect(attendanceErrorKey(refusal(code)), code).toBe(`attendance.errors.${code}`);
    }
    expect(i18n.t("attendance.errors.nothing_to_undo")).toBe("لا شيء للتراجع عنه.");
  });

  it("making a room: every refusal of meet_space.rs reads in words, never the generic line", () => {
    const generic = i18n.t("meetLink.errors.generic");
    const codes = [
      "meet_auto_off",
      "teacher_not_connected",
      "google_reconnect_needed",
      "google_unavailable",
      "google_error",
      "forbidden",
      "not_found",
      "room_archived",
      // shared with a venue change: read from `delivery.errors`
      "session_completed",
      "meet_delivery_disabled",
      "in_person_session",
      "permission_disabled",
      // connecting (connection.rs, purpose meet)
      "google_cap_reached",
      "not_offered",
      "scope_missing",
      "invalid_code",
      "refresh_token_missing",
    ];
    for (const code of codes) {
      const err = Object.assign(new Error(code), refusal(code));
      expect(meetLinkErrorMessage(err), code).not.toBe(generic);
    }
    expect(meetLinkErrorMessage(Object.assign(new Error("x"), refusal("session_completed")))).toBe(
      i18n.t("delivery.errors.session_completed"),
    );
    expect(meetLinkErrorMessage(Object.assign(new Error("x"), refusal("something_new")))).toBe(generic);
  });

  it("the testers list: over 200 and an unknown account are said in words", () => {
    expect(i18n.t(testersErrorKey(refusal("too_many_testers")) ?? "")).toBe("لا تتسع القائمة لأكثر من 200 حساب.");
    expect(i18n.t(testersErrorKey(refusal("unknown_user")) ?? "")).toBe("أحد الحسابات لم يعد موجودًا. أعيدي تحميل الصفحة.");
    expect(testersErrorKey(refusal("forbidden"))).toBeNull();
  });

  it("connecting the calendar through the new endpoint: its codes have calendar words", () => {
    for (const code of ["scope_missing", "google_error", "google_cap_reached", "not_offered", "invalid_code", "refresh_token_missing"]) {
      expect(i18n.exists(`googleCalendar.errors.${code}`), code).toBe(true);
    }
  });
});
