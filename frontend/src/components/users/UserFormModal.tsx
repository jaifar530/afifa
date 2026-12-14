// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { Role, UserPublic } from "../../types";
import { Button } from "../ui/Button";
import { Input } from "../ui/Input";
import { Modal } from "../ui/Modal";
import { FormSelect } from "../ui/select";
import { useChangeUserRole, useCreateUser, useUpdateUser } from "../../data/users";
import { userFacingApiError } from "../../lib/api";
import { ACCOUNT_ERROR_KEYS, registerErrorCode } from "../../lib/registerErrors";
import { accountLockReason, assignableRoles, mayManageAccount } from "../../lib/permissions";
import { roleTranslationKey } from "../../lib/roleLabels";
import { useAuthStore } from "../../stores/authStore";
import {
  allPartsFilled,
  anyPartFilled,
  emptyNameParts,
  hasNameParts,
  namePartsPayload,
  validateNameParts,
  type NamePartsValues,
} from "../../lib/personName";
import { NamePartsFields, namePartsErrorMessages, type NamePartsErrors } from "../profile/NamePartsFields";
import {
  DemographicsFields,
  demographicsFromUser,
  demographicsPayload,
  emptyDemographics,
  type DemographicsValue,
} from "./DemographicsFields";

/** AF-019: role-change refusals from `PUT /api/admin/users/{id}/role`. */
export const ROLE_CHANGE_ERROR_KEYS: Record<string, string> = {
  teacher_has_rooms: "users.roleChange.teacherHasRooms",
  own_role: "users.roleChange.ownRole",
  admin_role_locked: "users.roleChange.adminLocked",
  invalid_role: "users.roleChange.invalidRole",
  // AF-019 phase 4: her teachers need a decision, which the role dialog asks.
  supervisor_has_teachers: "users.roleChange.supervisorUseDialog",
  invalid_reassign: "users.roleChange.invalidReassign",
  // AF-031: the rank rule, and to or from مشرفة المنصة without `staff_manage`.
  account_locked: "users.accountErrors.accountLocked",
  staff_manage_required: "users.roleChange.staffManageRequired",
};

interface UserFormModalProps {
  open: boolean;
  mode: "create" | "edit";
  user: UserPublic | null;
  onClose: () => void;
  onSaved: () => void;
}

export function UserFormModal({
  open,
  mode,
  user,
  onClose,
  onSaved,
}: UserFormModalProps) {
  const { t } = useTranslation();
  const viewer = useAuthStore((s) => s.user);
  // AF-031: the rank rule. The pages do not open the form for a locked
  // account; if one is ever opened, it says why and saves nothing.
  const locked = mode === "edit" && !!user && !mayManageAccount(viewer, user.role);
  const lockReason = locked && user ? accountLockReason(viewer, user.role) : null;
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [role, setRole] = useState<Role>("student");
  const [password, setPassword] = useState("");
  const [demographics, setDemographics] = useState<DemographicsValue>(emptyDemographics);
  // AF-017: the four name parts (edit mode); sent only when all four are filled.
  const [nameParts, setNameParts] = useState<NamePartsValues>(emptyNameParts);
  const [namePartErrors, setNamePartErrors] = useState<NamePartsErrors>({});
  const nameFromParts = mode === "edit" && hasNameParts(user);
  const [error, setError] = useState<string | null>(null);
  // AF-019 (S10): a student with enrolments becomes a teacher only after the
  // admin confirms that her enrolments are removed.
  const [confirmDrop, setConfirmDrop] = useState(false);
  const createMutation = useCreateUser(
    () => {
      onSaved();
      onClose();
    },
    (message) => setError(message),
  );

  const updateMutation = useUpdateUser(
    () => {
      onSaved();
      onClose();
    },
    (message, err) => {
      const code = registerErrorCode(err);
      const key = code ? ACCOUNT_ERROR_KEYS[code] : undefined;
      setError(key ? t(key) : message);
    },
  );
  // AF-019 phase 2: a role change goes through its own endpoint, before the
  // other fields are saved.
  const changeRoleMutation = useChangeUserRole();

  const loading = createMutation.isPending || updateMutation.isPending || changeRoleMutation.isPending;

  useEffect(() => {
    if (!open) return;
    setError(null);
    setConfirmDrop(false);
    if (mode === "edit" && user) {
      setName(user.name);
      setEmail(user.email);
      setRole(user.role);
      setPassword("");
      setDemographics(demographicsFromUser(user));
      setNameParts({
        first_name: user.first_name ?? "",
        second_name: user.second_name ?? "",
        third_name: user.third_name ?? "",
        tribe_name: user.tribe_name ?? "",
      });
    } else {
      setName("");
      setEmail("");
      setRole("student");
      setPassword("");
      setDemographics(emptyDemographics());
      setNameParts(emptyNameParts());
    }
    setNamePartErrors({});
  }, [open, mode, user]);

  async function submit(dropEnrollments: boolean) {
    if (loading || locked) return;
    setError(null);
    const demo = demographicsPayload(demographics, { omitEmpty: true });

    if (mode === "create") {
      // AF-019: no password needed; the person signs in with Google using
      // this e-mail. A password, when given, still needs 8 characters.
      if (password.length > 0 && password.length < 8) {
        setError(t("auth.passwordMin"));
        return;
      }
      createMutation.mutate({
        name: name.trim(),
        email: email.trim(),
        ...(password.length > 0 ? { password } : {}),
        role,
        ...demo,
      });
    } else if (user) {
      let partsToSend: NamePartsValues | undefined;
      if (anyPartFilled(nameParts)) {
        if (!allPartsFilled(nameParts)) {
          setNamePartErrors({});
          setError(t("nameParts.adminAllOrNone"));
          return;
        }
        const messages = namePartsErrorMessages(validateNameParts(nameParts), t);
        setNamePartErrors(messages);
        if (Object.keys(messages).length > 0) return;
        partsToSend = namePartsPayload(nameParts);
      } else {
        setNamePartErrors({});
      }
      if (role !== user.role && role !== "admin") {
        try {
          await changeRoleMutation.mutateAsync({
            id: user.id,
            role,
            ...(dropEnrollments ? { drop_enrollments: true } : {}),
          });
        } catch (err) {
          const code = registerErrorCode(err);
          if (code === "has_enrollments") {
            setConfirmDrop(true);
            setError(null);
            return;
          }
          const key = code ? ROLE_CHANGE_ERROR_KEYS[code] : undefined;
          setError(key ? t(key) : userFacingApiError(err));
          return;
        }
      }
      updateMutation.mutate({
        id: user.id,
        name: nameFromParts ? user.name : name.trim(),
        ...(partsToSend ? { name_parts: partsToSend } : {}),
        email: email.trim(),
        ...demo,
      });
    }
  }

  // Admins are made on the server (create-admin, promote-admin), never here;
  // AF-031: «مشرفة المنصة» by invitation (with the address confirmation) or a
  // role change, with `staff_manage`, never by «إضافة مستخدم». An account
  // keeps its own role in the list so the form shows it.
  const roleOptions: Role[] = [
    ...(mode === "create" ? assignableRoles(viewer).filter((r) => r !== "platform_staff") : assignableRoles(viewer)),
  ];
  if (mode === "edit" && user && !roleOptions.includes(user.role)) roleOptions.push(user.role);

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setConfirmDrop(false);
    void submit(false);
  }

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={mode === "create" ? t("users.addUserModal") : t("users.editUserModal")}
    >
      <form onSubmit={handleSubmit} className="space-y-4">
        {nameFromParts ? (
          <div>
            <Input
              label={t("auth.name")}
              name="name"
              value={user?.name ?? ""}
              readOnly
              className="cursor-default bg-[var(--color-bg)] text-[var(--color-text-muted)]"
            />
            <p className="mt-1 text-start text-xs text-[var(--color-text-muted)]">{t("nameParts.nameFromParts")}</p>
          </div>
        ) : (
          <Input
            label={t("auth.name")}
            name="name"
            value={name}
            onChange={(e) => setName(e.target.value)}
            required
          />
        )}
        {mode === "edit" ? (
          <fieldset className="space-y-2 rounded-xl border border-[var(--border)] p-3">
            <legend className="px-1 text-sm font-medium text-[var(--color-text)]">
              {t("nameParts.profileSection")}
            </legend>
            <p className="text-start text-xs text-[var(--color-text-muted)]">{t("nameParts.adminHint")}</p>
            <NamePartsFields
              values={nameParts}
              onChange={setNameParts}
              errors={namePartErrors}
              idPrefix="admin-name-part"
            />
          </fieldset>
        ) : null}
        <Input
          label={t("auth.email")}
          name="email"
          type="email"
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          required
        />
        <div>
          <label className="mb-1.5 block text-sm font-medium text-[var(--color-text)]">
            {t("users.roleField")}
          </label>
          <FormSelect
            triggerClassName="w-full rounded-xl border border-gray-200 bg-[var(--color-surface)] py-2.5 text-start focus-visible:ring-2 focus-visible:ring-[var(--color-primary)]"
            triggerStyle={{ color: "var(--color-text)" }}
            value={role}
            onValueChange={(v: string) => {
              setRole(v as typeof role);
              setConfirmDrop(false);
            }}
            options={roleOptions.map((value) => ({ value, label: t(roleTranslationKey(value)) }))}
          />
        </div>
        {mode === "create" ? (
          <div>
            <Input
              label={t("users.passwordOptional")}
              name="password"
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              autoComplete="new-password"
            />
            <p className="mt-1 text-start text-xs text-[var(--color-text-muted)]">
              {t("users.passwordOptionalHint")}
            </p>
          </div>
        ) : null}
        <DemographicsFields value={demographics} onChange={setDemographics} />
        {lockReason ? (
          <p className="text-sm text-[var(--color-text-muted)]" role="note">
            {t(lockReason)}
          </p>
        ) : null}
        {error ? (
          <p className="text-center text-sm text-red-600" role="alert">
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
            <Button type="button" variant="danger" size="sm" loading={loading} onClick={() => void submit(true)}>
              {t("users.roleChange.dropAndContinue")}
            </Button>
          </div>
        ) : null}
        <div className="flex flex-wrap gap-3 pt-2">
          <Button type="button" variant="secondary" className="min-w-0 flex-1" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button type="submit" variant="primary" className="min-w-0 flex-1" loading={loading} disabled={locked}>
            {t("common.save")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
