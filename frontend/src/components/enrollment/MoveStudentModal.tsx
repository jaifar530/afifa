// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 5: «نقل إلى حلقة أخرى». Moves an approved student to another
// halaqah: the admin to any, a supervisor between her teachers' halaqat while
// the admin's `supervisor_manage` switch is on. The list holds only the
// halaqat where the server says she may (`enrollment_move` in a halaqah's
// `capabilities`), the same teacher's first.
// AF-046 (build notes 1.8 W1): when the targets span more than one مقرر they
// are grouped by مقرر (hers first), and choosing a series of another مقرر shows
// the warning that her attendance share starts again there.

import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Enrollment, Room, User } from "../../types";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { roomCan } from "../../lib/permissions";
import { useMoveEnrollment, useRoomsList, type MovedEnrollment } from "../../data/rooms";

/** Halaqat she may move the student to: active, not this one, `enrollment_move` there; same teacher first. */
export function moveTargets(rooms: Room[], from: Pick<Room, "id" | "teacher_id">, user: User | null) {
  const allowed = rooms
    .filter((r) => r.id !== from.id && r.is_active && roomCan(user, "enrollment_move", r))
    .sort((a, b) => a.name.localeCompare(b.name));
  return {
    sameTeacher: allowed.filter((r) => r.teacher_id === from.teacher_id),
    others: allowed.filter((r) => r.teacher_id !== from.teacher_id),
  };
}

export interface MoveGroup {
  courseId: string | null;
  courseName: string | null;
  current: boolean;
  rooms: Room[];
}

/** AF-046: the targets by مقرر (hers first, free halaqat last), each keeping
 * the same teacher's first; null unless the targets span two مقررات or more
 * (free halaqat do not count as a مقرر). */
export function moveGroups(
  rooms: Room[],
  from: Pick<Room, "id" | "teacher_id" | "course_id">,
  user: User | null,
): MoveGroup[] | null {
  const { sameTeacher, others } = moveTargets(rooms, from, user);
  const all = [...sameTeacher, ...others];
  const here = from.course_id ?? null;
  // Only distinct مقررات count: one مقرر plus free halaqat keeps today's list.
  const courses = new Set([here, ...all.map((r) => r.course_id ?? null)].filter((id): id is string => id !== null));
  if (courses.size < 2) return null;
  const groups = new Map<string | null, MoveGroup>();
  groups.set(here, { courseId: here, courseName: null, current: true, rooms: [] });
  for (const r of all) {
    const id = r.course_id ?? null;
    const g = groups.get(id) ?? { courseId: id, courseName: null, current: false, rooms: [] };
    g.courseName = g.courseName ?? r.course_name ?? null;
    g.rooms.push(r);
    groups.set(id, g);
  }
  const list = [...groups.values()].filter((g) => g.rooms.length > 0);
  const order = (g: MoveGroup) => (g.current ? 0 : g.courseId === null ? 2 : 1);
  return list.sort((a, b) => order(a) - order(b));
}

interface MoveStudentModalProps {
  open: boolean;
  room: Room;
  user: User | null;
  enrollment: Enrollment | null;
  onClose: () => void;
  onMoved: (moved: MovedEnrollment, toRoomName: string) => void;
}

export function MoveStudentModal({ open, room, user, enrollment, onClose, onMoved }: MoveStudentModalProps) {
  const { t } = useTranslation();
  const [target, setTarget] = useState("");
  const [error, setError] = useState<string | null>(null);
  const roomsQuery = useRoomsList("move-targets", { active: true, limit: 100 }, { enabled: open });
  const { sameTeacher, others } = useMemo(
    () => moveTargets(roomsQuery.data ?? [], room, user),
    [roomsQuery.data, room, user],
  );
  const byId = useMemo(() => new Map([...sameTeacher, ...others].map((r) => [r.id, r])), [sameTeacher, others]);
  const groups = useMemo(() => moveGroups(roomsQuery.data ?? [], room, user), [roomsQuery.data, room, user]);
  const chosen = target ? byId.get(target) : undefined;
  const courseChanged = !!chosen?.course_id && !!room.course_id && chosen.course_id !== room.course_id;

  const move = useMoveEnrollment(
    room.id,
    (moved) => {
      onMoved(moved, byId.get(moved.room_id)?.name ?? "");
      onClose();
    },
    (message) => setError(message),
  );

  useEffect(() => {
    if (open) {
      setTarget("");
      setError(null);
    }
  }, [open, enrollment?.id]);

  function confirm() {
    if (!enrollment || !target || move.isPending) return;
    setError(null);
    move.mutate({ enrollmentId: enrollment.id, toRoomId: target });
  }

  const option = (r: Room) => {
    const full = r.enrolled_count >= r.max_students;
    return (
      <option key={r.id} value={r.id} disabled={full}>
        {full ? `${r.name} (${t("enrollment.move.full")})` : r.name}
      </option>
    );
  };
  const empty = !roomsQuery.isPending && sameTeacher.length === 0 && others.length === 0;

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("enrollment.move.title", { name: enrollment?.student_name ?? "—" })}
    >
      <p className="mb-4 text-sm text-[var(--color-text-muted)]">{t("enrollment.move.hint")}</p>
      {roomsQuery.isPending ? (
        <p className="mb-4 text-sm text-[var(--color-text-muted)]">{t("enrollment.move.loading")}</p>
      ) : empty ? (
        <p className="mb-4 text-sm text-[var(--color-text-muted)]" data-testid="move-no-target">
          {t("enrollment.move.none")}
        </p>
      ) : (
        <label className="mb-4 block text-sm font-medium text-[var(--color-text)]">
          {t("enrollment.move.target")}
          <select
            className="mt-1 block w-full rounded-lg border border-gray-200 bg-[var(--color-surface)] px-3 py-2 text-sm"
            value={target}
            onChange={(e) => setTarget(e.target.value)}
            data-testid="move-target"
          >
            <option value="">{t("enrollment.move.choose")}</option>
            {groups ? (
              groups.map((g) => (
                <optgroup
                  key={g.courseId ?? "none"}
                  label={
                    g.courseId === null
                      ? t("enrollment.move.noCourse")
                      : t(g.current ? "enrollment.move.courseGroupCurrent" : "enrollment.move.courseGroup", {
                          course: g.courseName ?? room.course_name ?? "—",
                        })
                  }
                >
                  {g.rooms.map(option)}
                </optgroup>
              ))
            ) : (
              <>
                {sameTeacher.length > 0 ? (
                  <optgroup label={t("enrollment.move.sameTeacher")}>{sameTeacher.map(option)}</optgroup>
                ) : null}
                {others.length > 0 ? (
                  <optgroup label={t("enrollment.move.otherTeachers")}>{others.map(option)}</optgroup>
                ) : null}
              </>
            )}
          </select>
        </label>
      )}
      {courseChanged ? (
        <p className="mb-4 rounded-xl bg-amber-50 p-3 text-sm text-amber-900" role="note" data-testid="move-course-changed">
          {t("enrollment.move.courseChanged")}
        </p>
      ) : null}
      {error ? (
        <p className="mb-4 text-center text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-3">
        <Button type="button" variant="secondary" className="min-w-0 flex-1" onClick={onClose}>
          {t("common.cancel")}
        </Button>
        <Button
          type="button"
          variant="primary"
          className="min-w-0 flex-1"
          disabled={!target}
          loading={move.isPending}
          onClick={confirm}
        >
          {t("enrollment.move.confirm")}
        </Button>
      </div>
    </Modal>
  );
}
