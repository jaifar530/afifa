// SPDX-License-Identifier: AGPL-3.0-or-later

import type { RecitationPublic } from "../types";

/**
 * AF-069: the recitation of this حلقة that a طالبة's turn is about; her marks
 * and her grade both go to it. The one in progress, else the first of hers in
 * the order of «التالية». One that already has a grade is never it: a new turn
 * must not write over a grade. Null when a new recitation has to be recorded.
 */
export function openRecitationOf(plans: RecitationPublic[], studentId: string | null | undefined): RecitationPublic | null {
  if (!studentId) return null;
  const open = plans
    .filter(
      (p) =>
        p.student_id === studentId &&
        !p.grade &&
        (p.plan_status === "in_progress" || p.plan_status === "planned" || p.plan_status === "paused"),
    )
    .sort((a, b) => a.order_index - b.order_index || new Date(a.created_at).getTime() - new Date(b.created_at).getTime());
  return open.find((p) => p.plan_status === "in_progress") ?? open[0] ?? null;
}
