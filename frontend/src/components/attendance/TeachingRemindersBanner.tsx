// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: the home-page banners of an أميرة. Her open attendance
// (D32: with whether her مشرفة was told) and her untitled course حلقات of
// the next 7 days (D8).
// AF-046: a مقرر chip per line when her lines span more than one مقرر.

import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { AlertTriangle, PenLine } from "lucide-react";
import { useTeachingReminders, type UntitledItem } from "../../data/attendance";
import { isTeachingRole } from "../../lib/roleLabels";
import { formatAgeMinutes, formatDayTime } from "./format";
import { sheetLabel } from "./AttendanceSheetPanel";
import { CourseChip } from "../courses/CourseChip";
import { spansCourses } from "../../lib/courseChips";

function byRoom(
  items: UntitledItem[],
): { roomId: string; name: string; courseName: string | null; items: UntitledItem[] }[] {
  const out: { roomId: string; name: string; courseName: string | null; items: UntitledItem[] }[] = [];
  for (const it of items) {
    let g = out.find((x) => x.roomId === it.room_id);
    if (!g) {
      g = { roomId: it.room_id, name: it.room_name, courseName: it.course_name ?? null, items: [] };
      out.push(g);
    }
    g.items.push(it);
  }
  return out;
}

export function TeachingRemindersBanner({ role }: { role: string }) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const query = useTeachingReminders(isTeachingRole(role));
  const data = query.data;
  if (!data || (data.open_attendance.length === 0 && data.untitled.length === 0)) return null;
  const showCourse = spansCourses([...data.open_attendance, ...data.untitled]);

  return (
    <div className="space-y-3" data-testid="teaching-reminders">
      {data.open_attendance.length > 0 ? (
        <section
          className="rounded-xl border border-amber-300 bg-amber-50 p-4 text-amber-950"
          aria-labelledby="open-attendance-title"
          data-testid="banner-open-attendance"
        >
          <h2 id="open-attendance-title" className="flex items-center gap-2 font-semibold">
            <AlertTriangle className="size-4 shrink-0" aria-hidden />
            {t("attendance.banner.openTitle", { count: data.open_attendance.length })}
          </h2>
          <ul className="mt-2 space-y-2 text-sm">
            {data.open_attendance.map((s) => (
              <li key={s.session_id} className="flex flex-wrap items-center gap-x-2 gap-y-1">
                <Link className="font-medium underline underline-offset-2" to={`/sessions/${s.session_id}/attendance`}>
                  <bdi>{s.room_name}</bdi> · <bdi>{sheetLabel(t, s.title, s.sequence_no)}</bdi>
                </Link>
                {showCourse ? <CourseChip name={s.course_name} /> : null}
                <span className="text-xs">{formatDayTime(s.scheduled_at, s.timezone, lang)}</span>
                <span className="text-xs">· {t("attendance.banner.endedAgo", { age: formatAgeMinutes(s.age_minutes, lang) })}</span>
                {s.supervisor_told_at ? (
                  <span className="rounded-full bg-amber-200 px-2 py-0.5 text-xs" data-testid="banner-told">
                    {t(s.notice_to === "admins" ? "attendance.banner.adminsTold" : "attendance.banner.supervisorTold")}
                  </span>
                ) : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}

      {data.untitled.length > 0 ? (
        <section
          className="rounded-xl border border-sky-300 bg-sky-50 p-4 text-sky-950"
          aria-labelledby="untitled-title"
          data-testid="banner-untitled"
        >
          <h2 id="untitled-title" className="flex items-center gap-2 font-semibold">
            <PenLine className="size-4 shrink-0" aria-hidden />
            {t("attendance.banner.untitledTitle", { count: data.untitled.length })}
          </h2>
          <ul className="mt-2 space-y-2 text-sm">
            {byRoom(data.untitled).map((g) => (
              <li key={g.roomId}>
                <Link className="font-medium underline underline-offset-2" to={`/series/${g.roomId}/titles`}>
                  <bdi>{g.name}</bdi>
                </Link>
                {showCourse ? <CourseChip name={g.courseName} className="ms-2 align-middle" /> : null}
                <span className="ms-2 text-xs">
                  {g.items
                    .map((s) => `${sheetLabel(t, null, s.sequence_no)} (${formatDayTime(s.scheduled_at, s.timezone, lang)})`)
                    .join("، ")}
                </span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </div>
  );
}
