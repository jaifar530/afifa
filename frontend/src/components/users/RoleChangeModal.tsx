// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «تغيير الدور». The role changes only through
// `PUT /api/admin/users/{id}/role`; the server's guards are shown as messages,
// and a student with enrolments needs a confirmation (they are removed).

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { FormSelect } from "../ui/select";
import { useChangeUserRole } from "../../data/users";
import { userFacingApiError } from "../../lib/api";
import { registerErrorCode } from "../../lib/registerErrors";
import { roleTranslationKey } from "../../lib/roleLabels";
import type { User } from "../../types";
import { ROLE_CHANGE_ERROR_KEYS } from "./UserFormModal";

export interface RoleChangeTarget {
  id: string;
  /** Name or e-mail, for the sentence at the top. */
  label: string;
  role: User["role"];
}

interface RoleChangeModalProps {
  open: boolean;
  target: RoleChangeTarget | null;
  /** The role to preselect (e.g. "teacher" when offered from the staff invitation). */
  suggestedRole?: "student" | "teacher";
  onClose: () => void;
  onChanged?: () => void;
}

export function RoleChangeModal({ open, target, suggestedRole, onClose, onChanged }: RoleChangeModalProps) {
  const { t } = useTranslation();
  const [role, setRole] = useState<"student" | "teacher">("teacher");
  const [error, setError] = useState<string | null>(null);
  const [confirmDrop, setConfirmDrop] = useState(false);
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
      const key = code ? ROLE_CHANGE_ERROR_KEYS[code] : undefined;
      setError(key ? t(key) : message || userFacingApiError(err));
    },
  );

  useEffect(() => {
    if (!open || !target) return;
    setError(null);
    setConfirmDrop(false);
    const other = target.role === "teacher" ? "student" : "teacher";
    setRole(suggestedRole ?? other);
  }, [open, target, suggestedRole]);

  function submit(dropEnrollments: boolean) {
    if (!target || change.isPending) return;
    setError(null);
    change.mutate({ id: target.id, role, ...(dropEnrollments ? { drop_enrollments: true } : {}) });
  }

  const locked = target?.role === "admin";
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
              {t("users.roleChange.adminLocked")}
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
                  setRole(v as "student" | "teacher");
                  setConfirmDrop(false);
                  setError(null);
                }}
                options={[
                  { value: "student", label: t("auth.student") },
                  { value: "teacher", label: t("auth.teacher") },
                ]}
              />
              <p className="mt-2 text-xs text-[var(--color-text-muted)]">{t("users.roleDialog.rules")}</p>
            </div>
          )}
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
