// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 (D7): the label of a حلقة wherever it is listed (calendar, agenda,
// home cards, room lists). Its own title; an untitled حلقة of a course series
// is «الحلقة N» (the same rule as the session page); anything else keeps the
// generic untitled label. The lists show the series name next to it.

type Translate = (key: string, opts?: Record<string, unknown>) => string;

export interface TitledSession {
  title?: string | null;
  sequence_no?: number | null;
}

export function sessionTitle(t: Translate, s: TitledSession): string {
  const own = s.title?.trim();
  if (own) return own;
  if (s.sequence_no) return t("courses.sessionN", { n: s.sequence_no });
  return t("sessions.untitledTitle");
}
