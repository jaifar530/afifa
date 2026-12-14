// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * AF-019 phase 5: the halaqah page sends a user to the unfinished setup wizard
 * only when she is the halaqah's own teacher. A supervisor (or the admin) who
 * may manage her teacher's halaqah but only came to look is not forced to
 * schedule a session first; «إنشاء حلقة لها» still opens the wizard directly.
 */
export function shouldOpenSetupWizard(
  user: { id: string } | null,
  room: { teacher_id: string; setup_completed_at: string | null },
  canManageRoom: boolean,
): boolean {
  return !!user && canManageRoom && room.setup_completed_at == null && room.teacher_id === user.id;
}
