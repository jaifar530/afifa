// SPDX-License-Identifier: AGPL-3.0-or-later

import type { RecitationPublic } from "../types";

/**
 * AF-069: the recitation of this حلقة that a طالبة's turn is about: the one in
 * progress, else her newest (the one her marks go to), while it is neither
 * graded nor skipped. Null when «إنهاء وتقييم» has to record a new one.
 */
export function openRecitationOf(plans: RecitationPublic[], studentId: string | null | undefined): RecitationPublic | null {
  if (!studentId) return null;
  const hers = plans.filter((p) => p.student_id === studentId);
  const row =
    hers.find((p) => p.plan_status === "in_progress") ??
    [...hers].sort((a, b) => new Date(b.created_at).getTime() - new Date(a.created_at).getTime())[0];
  return row && row.plan_status !== "completed" && row.plan_status !== "skipped" ? row : null;
}
