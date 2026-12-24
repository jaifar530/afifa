// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: «الإشراف» (`/admin/supervision`, admins only). One column
// per supervisor with her teachers, and a column «بلا مشرفة». AF-065 phase 2:
// the مشرفات المنصة have a column too, so a مشرفة المنصة may take أميرات (she
// may choose herself). A teacher moves
// with her «نقل إلى» list (a native select: the accessible path, and the one
// that works on phones). `PUT /api/admin/supervision/{teacher_id}`.

import { useState } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { Badge } from "../../components/ui/Badge";
import { SUPERVISOR_SELECT_CLASS } from "../../components/supervision/SupervisorSelect";
import { supervisorLabel } from "../../lib/roleLabels";
import {
  useAssignSupervisor,
  useSupervisionBoard,
  type BoardSupervisor,
  type BoardTeacher,
} from "../../data/supervision";

/** The value of «بلا مشرفة» in the «نقل إلى» list. */
const NONE = "none";

function TeacherItem({
  teacher,
  currentId,
  supervisors,
  busy,
  onMove,
}: {
  teacher: BoardTeacher;
  currentId: string | null;
  supervisors: BoardSupervisor[];
  busy: boolean;
  onMove: (teacher: BoardTeacher, to: string | null) => void;
}) {
  const { t } = useTranslation();
  const targets = supervisors.filter((s) => s.id !== currentId);
  const selectId = `move-${teacher.id}`;
  return (
    <li
      className="flex min-w-0 flex-col gap-2 rounded-xl border border-gray-100 bg-white p-3 shadow-sm"
      data-testid={`board-teacher-${teacher.id}`}
    >
      <div className="min-w-0">
        <Link
          to={`/supervision/teachers/${teacher.id}`}
          className="block truncate font-medium text-[var(--color-text)] hover:text-[var(--color-primary)]"
          aria-label={t("supervision.board.openTeacher", { name: teacher.name })}
        >
          {teacher.name}
        </Link>
        <p className="truncate text-xs text-[var(--color-text-muted)]" dir="ltr">
          {teacher.email}
        </p>
      </div>
      <p className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-[var(--color-text-muted)]">
        <span>{t("supervision.board.rooms", { count: teacher.rooms_count })}</span>
        <span>{t("supervision.board.students", { count: teacher.students_count })}</span>
        {teacher.never_signed_in ? <Badge variant="gray">{t("supervision.board.neverSignedIn")}</Badge> : null}
      </p>
      {targets.length > 0 || currentId ? (
        <>
          <label htmlFor={selectId} className="sr-only">
            {t("supervision.board.moveToAria", { name: teacher.name })}
          </label>
          <select
            id={selectId}
            className={SUPERVISOR_SELECT_CLASS}
            value=""
            disabled={busy}
            onChange={(e) => {
              const v = e.target.value;
              if (!v) return;
              onMove(teacher, v === NONE ? null : v);
            }}
          >
            <option value="" disabled>
              {t("supervision.board.moveTo")}
            </option>
            {targets.map((s) => (
              <option key={s.id} value={s.id}>
                {supervisorLabel(t, s)}
              </option>
            ))}
            {currentId ? <option value={NONE}>{t("supervision.board.unassigned")}</option> : null}
          </select>
        </>
      ) : null}
    </li>
  );
}

function Column({
  title,
  subtitle,
  platformStaff = false,
  testId,
  teachers,
  currentId,
  supervisors,
  busy,
  onMove,
}: {
  title: string;
  subtitle?: string;
  /** AF-065 phase 2: her role is مشرفة المنصة. */
  platformStaff?: boolean;
  testId: string;
  teachers: BoardTeacher[];
  currentId: string | null;
  supervisors: BoardSupervisor[];
  busy: boolean;
  onMove: (teacher: BoardTeacher, to: string | null) => void;
}) {
  const { t } = useTranslation();
  return (
    <section
      className="flex min-w-0 flex-col gap-3 rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm"
      data-testid={testId}
      aria-label={title}
    >
      <header className="min-w-0">
        <div className="flex min-w-0 items-center justify-between gap-2">
          <h2 className="min-w-0 truncate text-base font-semibold text-[var(--color-text)]">{title}</h2>
          {platformStaff ? <Badge variant="navy">{t("auth.platformStaff")}</Badge> : null}
        </div>
        {subtitle ? (
          <p className="truncate text-xs text-[var(--color-text-muted)]" dir="ltr">
            {subtitle}
          </p>
        ) : null}
        <p className="mt-1 text-xs text-[var(--color-text-muted)]">
          {t("supervision.board.teachersCount", { count: teachers.length })}
        </p>
      </header>
      {teachers.length === 0 ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("supervision.board.emptyColumn")}</p>
      ) : (
        <ul className="space-y-2">
          {teachers.map((teacher) => (
            <TeacherItem
              key={teacher.id}
              teacher={teacher}
              currentId={currentId}
              supervisors={supervisors}
              busy={busy}
              onMove={onMove}
            />
          ))}
        </ul>
      )}
    </section>
  );
}

export function SupervisionBoardPage() {
  const { t } = useTranslation();
  const board = useSupervisionBoard();
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const assign = useAssignSupervisor(undefined, (text) => setMessage({ kind: "error", text }));

  const supervisors = board.data?.supervisors ?? [];

  function move(teacher: BoardTeacher, to: string | null) {
    setMessage(null);
    const target = supervisors.find((s) => s.id === to);
    assign.mutate(
      { teacherId: teacher.id, supervisorId: to },
      {
        onSuccess: () =>
          setMessage({
            kind: "ok",
            text: target
              ? t("supervision.board.moved", { name: teacher.name, to: target.name })
              : t("supervision.board.unassignedDone", { name: teacher.name }),
          }),
      },
    );
  }

  return (
    <PageShell
      helpScreen="supervision-board"
      breadcrumb={[{ label: t("nav.home"), to: "/" }, { label: t("supervision.board.title") }]}
      title={t("supervision.board.title")}
      description={t("supervision.board.intro")}
      contentClassName="space-y-4"
    >
      {message ? (
        <p
          className={message.kind === "ok" ? "text-sm text-[#1B5E20]" : "text-sm text-red-600"}
          role={message.kind === "ok" ? "status" : "alert"}
        >
          {message.text}
        </p>
      ) : null}
      {board.isPending ? (
        <div className="flex justify-center py-8">
          <div className="h-8 w-8 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
        </div>
      ) : board.isError || !board.data ? (
        <p className="text-sm text-red-600" role="alert">
          {t("supervision.board.loadError")}
        </p>
      ) : (
        <>
          {supervisors.length === 0 ? (
            <div className="flex flex-wrap items-center gap-3" role="note">
              <p className="text-sm text-[var(--color-text-muted)]">{t("supervision.board.noSupervisors")}</p>
              {/* AF-050 (plan 4.6): the invitation itself, one click away. */}
              <Link
                to="/users?invite=1"
                className="rounded-lg border-2 border-[var(--color-primary)] px-3 py-1.5 text-sm font-medium text-[var(--color-primary)] hover:bg-[var(--color-primary)]/5"
              >
                {t("users.staffInvite.open")}
              </Link>
            </div>
          ) : null}
          <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
            {supervisors.map((s) => (
              <Column
                key={s.id}
                title={s.name}
                subtitle={s.email}
                platformStaff={s.role === "platform_staff"}
                testId={`board-column-${s.id}`}
                teachers={s.teachers}
                currentId={s.id}
                supervisors={supervisors}
                busy={assign.isPending}
                onMove={move}
              />
            ))}
            <Column
              title={t("supervision.board.unassigned")}
              testId="board-column-unassigned"
              teachers={board.data.unassigned}
              currentId={null}
              supervisors={supervisors}
              busy={assign.isPending}
              onMove={move}
            />
          </div>
        </>
      )}
    </PageShell>
  );
}
