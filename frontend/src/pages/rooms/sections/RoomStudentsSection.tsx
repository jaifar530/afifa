// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { UserPlus, Users } from "lucide-react";
import type { Enrollment, Room, User } from "../../../types";
import { roomCan } from "../../../lib/permissions";
import { courseSurahOf } from "../../../lib/courseSurah";
import { surahProgressOf, type SurahProgress } from "../../../lib/surahProgress";
import { useRoomStudentMemory } from "../../../data/rooms";
import { MoveStudentModal } from "../../../components/enrollment/MoveStudentModal";
import { Button } from "../../../components/ui/Button";
import { PageCard } from "../../../components/layout/PageCard";
import { EnrolledStudentsList } from "../../../components/enrollment/EnrolledStudentsList";
import { PendingRequestsList } from "../../../components/enrollment/PendingRequestsList";
import { EmptyState } from "../../../components/ui/EmptyState";
import { RememberedAccountsCard } from "../../../components/attendance/RememberedAccountsCard";

/**
 * AF-019: the students and their requests on this halaqah (`enrollments_view`).
 * Phase 5: from the halaqah's `capabilities` (a supervisor on her teacher's).
 */
function canManage(user: User | null, room: Room): boolean {
  return roomCan(user, "enrollments_view", room);
}

export interface RoomStudentsSectionProps {
  room: Room;
  user: User | null;
  enrollments: Enrollment[];
  enrolledCount: number;
  showActions: boolean;
  isArchived: boolean;
  onRefresh: () => void;
  onInviteOpen: () => void;
  /** Admin-only direct enrollment of an existing account. */
  onEnrollOpen?: () => void;
  onRemoveEnrollment: (e: Enrollment) => void;
}

export function RoomStudentsSection({
  room,
  user,
  enrollments,
  enrolledCount,
  showActions,
  isArchived,
  onRefresh,
  onInviteOpen,
  onEnrollOpen,
  onRemoveEnrollment,
}: RoomStudentsSectionProps) {
  const { t } = useTranslation();
  const manage = canManage(user, room);
  const mayEnrollDirect = roomCan(user, "enroll_direct", room);
  // AF-019 phase 2: behind the admin's role switches for teachers.
  const mayInvite = roomCan(user, "invite", room);
  const mayDecide = roomCan(user, "enrollments_manage", room);
  // Phase 5: moving a student (the admin; a supervisor with the switch on).
  const mayMove = roomCan(user, "enrollment_move", room) && !isArchived;
  const [moving, setMoving] = useState<Enrollment | null>(null);
  const [moved, setMoved] = useState<string | null>(null);
  // AF-049 S2: in a series of a مقرر with a سورة, each student's furthest آية
  // in it (the series' student memory, the answer the live page reads too).
  // No request in a free حلقة or for whoever does not see the list.
  const readsMemory = manage && showActions && courseSurahOf(room.course_surah) !== null;
  const memoryQuery = useRoomStudentMemory(room.id, readsMemory);
  const surahProgress = useMemo(() => {
    if (!readsMemory || !memoryQuery.data) return undefined;
    const out = new Map<string, SurahProgress>();
    for (const m of memoryQuery.data) {
      const p = surahProgressOf(m);
      if (p) out.set(m.student_id, p);
    }
    return out;
  }, [readsMemory, memoryQuery.data]);

  useEffect(() => {
    if (!moved) return;
    const tm = window.setTimeout(() => setMoved(null), 4000);
    return () => clearTimeout(tm);
  }, [moved]);

  return (
    <>
      <PageCard>
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-lg font-semibold text-[var(--color-text)]">
              {t("enrollment.headerCount", { count: enrolledCount, max: room.max_students })}
            </h2>
            {room.pending_count > 0 && showActions ? (
              <span className="rounded-full bg-[var(--color-gold)]/15 px-2 py-0.5 text-xs font-semibold text-[var(--color-gold)]">
                {t("enrollment.pendingCountChip", { count: room.pending_count })}
              </span>
            ) : null}
          </div>
          {showActions && enrolledCount > 0 && !isArchived ? (
            <div className="flex flex-wrap items-center gap-2">
              {mayInvite ? (
                <Button type="button" variant="primary" onClick={() => onInviteOpen()}>
                  <span className="inline-flex items-center gap-2">
                    <UserPlus className="h-4 w-4" />
                    {t("invite.inviteStudents")}
                  </span>
                </Button>
              ) : null}
              {mayEnrollDirect && onEnrollOpen ? (
                <Button
                  type="button"
                  variant="secondary"
                  disabled={enrolledCount >= room.max_students}
                  onClick={() => onEnrollOpen()}
                >
                  {t("invite.adminDirectAdd")}
                </Button>
              ) : null}
            </div>
          ) : null}
        </div>
        {showActions ? (
          enrolledCount === 0 ? (
            <EmptyState
              icon={<Users className="h-12 w-12" />}
              title={t("enrollment.emptyStudentsTitle")}
              description={t("enrollment.emptyStudentsHint")}
              primaryAction={
                !isArchived && mayInvite
                  ? { label: t("invite.inviteStudents"), onClick: () => onInviteOpen() }
                  : undefined
              }
              secondaryAction={
                !isArchived && mayEnrollDirect && onEnrollOpen
                  ? {
                      label: t("invite.adminDirectAdd"),
                      onClick: () => onEnrollOpen(),
                    }
                  : undefined
              }
            />
          ) : (
            <EnrolledStudentsList
              enrollments={enrollments}
              maxStudents={room.max_students}
              canManage={manage && mayDecide}
              onRemove={(e) => onRemoveEnrollment(e)}
              onMove={mayMove ? (e) => setMoving(e) : undefined}
              surahProgress={surahProgress}
            />
          )
        ) : (
          <div className="space-y-2">
            <p className="text-sm text-[var(--color-text)]">
              {t("enrollment.studentCount", { count: enrolledCount })}
            </p>
            <p className="text-sm text-[var(--color-text-muted)]">{t("enrollment.listRestricted")}</p>
          </div>
        )}
      </PageCard>

      {/* AF-035 (5.9.7): accounts remembered for the students, each with «إزالة» (staff; hidden when none). */}
      {showActions && manage ? <RememberedAccountsCard roomId={room.id} /> : null}

      {mayMove ? (
        <MoveStudentModal
          open={moving !== null}
          room={room}
          user={user}
          enrollment={moving}
          onClose={() => setMoving(null)}
          onMoved={(m, toName) => setMoved(t("enrollment.move.done", { name: m.student_name, room: toName }))}
        />
      ) : null}
      {moved ? (
        <div
          role="status"
          data-testid="move-toast"
          className="fixed inset-x-4 bottom-6 z-50 mx-auto max-w-md rounded-xl bg-[var(--color-text)] px-4 py-3 text-center text-sm text-white shadow-lg"
        >
          {moved}
        </div>
      ) : null}

      {showActions && room.pending_count > 0 && !isArchived ? (
        <PageCard>
          <h2 className="mb-4 text-lg font-semibold text-[var(--color-text)]">
            {t("enrollment.pendingSectionTitle")}
          </h2>
          <PendingRequestsList roomId={room.id} onChanged={() => void onRefresh()} canDecide={mayDecide} />
        </PageCard>
      ) : null}
    </>
  );
}
