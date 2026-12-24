// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «تغيير الدور». The role changes only through
// `PUT /api/admin/users/{id}/role`; the server's guards are shown as messages,
// and a student with enrolments needs a confirmation (they are removed).
// Phase 4: the supervisor. A supervisor who follows teachers leaves only once
// the admin says where they go: to another supervisor (`reassign_to`) or to
// no one (`unassign`); the server answers `409 supervisor_has_teachers` with
// the count until then.
// AF-031: the rank rule. A super admin's role never changes here; a مشرفة
// المنصة's only with `staff_manage`, which also offers «مشرفة المنصة» as a
// new role.
// AF-065 phase 2: أميرات may be assigned to a مشرفة المنصة too. Between مشرفة
// الأميرات and مشرفة المنصة they stay hers; the question is asked only when the
// new role supervises nobody, and either role may take them.

import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import axios from "axios";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { FormSelect } from "../ui/select";
import { useChangeUserRole, type ChangeableRole } from "../../data/users";
import { useSupervisionBoard } from "../../data/supervision";
import { userFacingApiError } from "../../lib/api";
import { registerErrorCode } from "../../lib/registerErrors";
import { isSupervisingRole, roleTranslationKey } from "../../lib/roleLabels";
import { accountLockReason, assignableRoles } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import type { Role } from "../../types";
import { SupervisorSelect } from "../supervision/SupervisorSelect";
import { ROLE_CHANGE_ERROR_KEYS } from "./UserFormModal";

export interface RoleChangeTarget {
  id: string;
  /** Name or e-mail, for the sentence at the top. */
  label: string;
  role: Role;
}

interface RoleChangeModalProps {
  open: boolean;
  target: RoleChangeTarget | null;
  /** The role to preselect (e.g. "teacher" when offered from the staff invitation). */
  suggestedRole?: ChangeableRole;
  onClose: () => void;
  onChanged?: () => void;
}

type TeachersPlan = "reassign" | "unassign";

/** `count` of a `409 supervisor_has_teachers` answer. */
function teachersCountOf(err: unknown): number | null {
  if (!axios.isAxiosError(err)) return null;
  const count = (err.response?.data as { count?: unknown } | undefined)?.count;
  return typeof count === "number" ? count : null;
}

export function RoleChangeModal({ open, target, suggestedRole, onClose, onChanged }: RoleChangeModalProps) {
  const { t } = useTranslation();
  const viewer = useAuthStore((s) => s.user);
  const [role, setRole] = useState<ChangeableRole>("teacher");
  const [error, setError] = useState<string | null>(null);
  const [confirmDrop, setConfirmDrop] = useState(false);
  const [refusedCount, setRefusedCount] = useState<number | null>(null);
  const [plan, setPlan] = useState<TeachersPlan>("reassign");
  const [reassignTo, setReassignTo] = useState("");
  const supervises = isSupervisingRole(target?.role);
  const board = useSupervisionBoard(open && supervises);

  const otherSupervisors = useMemo(
    () =>
      (board.data?.supervisors ?? [])
        .filter((s) => s.id !== target?.id)
        .map((s) => ({ id: s.id, name: s.name, role: s.role })),
    [board.data, target?.id],
  );
  const boardCount = board.data?.supervisors.find((s) => s.id === target?.id)?.teachers.length ?? null;
  const teachersCount = refusedCount ?? boardCount ?? 0;
  // AF-065 phase 2: from one supervising role to the other she keeps them.
  const leavingSupervisor = supervises && !isSupervisingRole(role);
  const askTeachers = leavingSupervisor && teachersCount > 0;

  const change = useChangeUserRole(
    () => {
      onChanged?.();
      onClose();
    },
    (message, err) => {
      const code = registerErrorCode(err);
      if (code === "has_enrollments") {
        setConfirmDrop(true);
        setError(null);
        return;
      }
      if (code === "supervisor_has_teachers") {
        setRefusedCount(teachersCountOf(err) ?? Math.max(teachersCount, 1));
        setError(t("users.roleChange.supervisorHasTeachers", { count: teachersCountOf(err) ?? teachersCount }));
        return;
      }
      const key = code ? ROLE_CHANGE_ERROR_KEYS[code] : undefined;
      setError(key ? t(key) : message || userFacingApiError(err));
    },
  );

  useEffect(() => {
    if (!open || !target) return;
    setError(null);
    setConfirmDrop(false);
    setRefusedCount(null);
    setReassignTo("");
    const other = target.role === "teacher" ? "student" : "teacher";
    setRole(suggestedRole ?? other);
  }, [open, target, suggestedRole]);

  useEffect(() => {
    // Nobody to move them to: leaving them without a supervisor is the only way.
    setPlan(otherSupervisors.length > 0 ? "reassign" : "unassign");
  }, [otherSupervisors.length]);

  function submit(dropEnrollments: boolean) {
    if (!target || change.isPending) return;
    setError(null);
    if (askTeachers && plan === "reassign" && !reassignTo) {
      setError(t("users.roleChange.invalidReassign"));
      return;
    }
    change.mutate({
      id: target.id,
      role,
      ...(dropEnrollments ? { drop_enrollments: true } : {}),
      ...(askTeachers && plan === "reassign" ? { reassign_to: reassignTo } : {}),
      ...(askTeachers && plan === "unassign" ? { unassign: true } : {}),
    });
  }

  const lockReason = target ? accountLockReason(viewer, target.role) : null;
  const locked = lockReason !== null;
  const unchanged = target?.role === role;

  return (
    <Modal open={open} onClose={onClose} title={t("users.roleDialog.title")}>
      {target ? (
        <form
          className="space-y-4"
          onSubmit={(e) => {
            e.preventDefault();
            setConfirmDrop(false);
            submit(false);
          }}
        >
          <p className="text-sm text-[var(--color-text)]">
            {t("users.roleDialog.current", { name: target.label, role: t(roleTranslationKey(target.role)) })}
          </p>
          {locked ? (
            <p className="text-sm text-[var(--color-text-muted)]" role="note">
              {target.role === "admin" ? t("users.roleChange.adminLocked") : t(lockReason ?? "")}
            </p>
          ) : (
            <div>
              <label htmlFor="role-change-select" className="mb-1.5 block text-sm font-medium text-[var(--color-text)]">
                {t("users.roleDialog.newRole")}
              </label>
              <FormSelect
                id="role-change-select"
                aria-label={t("users.roleDialog.newRole")}
                triggerClassName="w-full rounded-xl border border-gray-200 bg-[var(--color-surface)] py-2.5 text-start"
                triggerStyle={{ color: "var(--color-text)" }}
                value={role}
                onValueChange={(v) => {
                  setRole(v as ChangeableRole);
                  setConfirmDrop(false);
                  setError(null);
                }}
                options={assignableRoles(viewer).map((value) => ({
                  value,
                  label: t(roleTranslationKey(value)),
                }))}
              />
              <p className="mt-2 text-xs text-[var(--color-text-muted)]">{t("users.roleDialog.rules")}</p>
              {role === "platform_staff" && target.role !== "platform_staff" ? (
                <p className="mt-2 text-xs text-[var(--color-text-muted)]" role="note">
                  {t("users.roleDialog.toPlatformStaffNote")}
                </p>
              ) : null}
              {target.role === "teacher" && role === "supervisor" ? (
                <p className="mt-2 text-xs text-[var(--color-text-muted)]" role="note">
                  {t("users.roleDialog.toSupervisorNote")}
                </p>
              ) : null}
            </div>
          )}
          {askTeachers && !locked ? (
            <fieldset className="space-y-3 rounded-lg border border-gray-200 p-3" data-testid="supervisor-teachers">
              <legend className="px-1 text-sm font-medium text-[var(--color-text)]">
                {t("users.roleDialog.teachersTitle")} ({teachersCount})
              </legend>
              <label className="flex items-center gap-2 text-sm text-[var(--color-text)]">
                <input
                  type="radio"
                  name="supervisor-teachers-plan"
                  value="reassign"
                  checked={plan === "reassign"}
                  disabled={otherSupervisors.length === 0}
                  onChange={() => setPlan("reassign")}
                />
                {t("users.roleDialog.reassign")}
              </label>
              {plan === "reassign" ? (
                <SupervisorSelect
                  id="role-change-reassign"
                  label={t("users.roleDialog.reassignTo")}
                  value={reassignTo}
                  onChange={setReassignTo}
                  supervisors={otherSupervisors}
                  placeholder={t("users.roleDialog.reassignTo")}
                />
              ) : null}
              {otherSupervisors.length === 0 ? (
                <p className="text-xs text-[var(--color-text-muted)]">{t("users.roleDialog.noOtherSupervisor")}</p>
              ) : null}
              <label className="flex items-center gap-2 text-sm text-[var(--color-text)]">
                <input
                  type="radio"
                  name="supervisor-teachers-plan"
                  value="unassign"
                  checked={plan === "unassign"}
                  onChange={() => setPlan("unassign")}
                />
                {t("users.roleDialog.unassign")}
              </label>
            </fieldset>
          ) : null}
          {error ? (
            <p className="text-sm text-red-600" role="alert">
              {error}
            </p>
          ) : null}
          {confirmDrop ? (
            <div
              className="space-y-2 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900"
              role="alert"
              data-testid="drop-enrollments-confirm"
            >
              <p>{t("users.roleChange.hasEnrollments")}</p>
              <Button type="button" variant="danger" size="sm" loading={change.isPending} onClick={() => submit(true)}>
                {t("users.roleChange.dropAndContinue")}
              </Button>
            </div>
          ) : null}
          <div className="flex flex-wrap gap-3 pt-2">
            <Button type="button" variant="secondary" className="min-w-0 flex-1" onClick={onClose}>
              {t("common.cancel")}
            </Button>
            {!locked ? (
              <Button
                type="submit"
                variant="primary"
                className="min-w-0 flex-1"
                loading={change.isPending}
                disabled={unchanged}
              >
                {t("users.roleDialog.submit")}
              </Button>
            ) : null}
          </div>
        </form>
      ) : null}
    </Modal>
  );
}
