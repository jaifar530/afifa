// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { UserPublic } from "../../types";
import { Button } from "../ui/Button";
import { Input } from "../ui/Input";
import { Modal } from "../ui/Modal";
import { FormSelect } from "../ui/select";
import { useCreateUser, useUpdateUser } from "../../data/users";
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
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [role, setRole] = useState<"student" | "teacher" | "admin">("student");
  const [password, setPassword] = useState("");
  const [demographics, setDemographics] = useState<DemographicsValue>(emptyDemographics);
  // AF-017: the four name parts (edit mode); sent only when all four are filled.
  const [nameParts, setNameParts] = useState<NamePartsValues>(emptyNameParts);
  const [namePartErrors, setNamePartErrors] = useState<NamePartsErrors>({});
  const nameFromParts = mode === "edit" && hasNameParts(user);
  const [error, setError] = useState<string | null>(null);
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
    (message) => setError(message),
  );

  const loading = createMutation.isPending || updateMutation.isPending;

  useEffect(() => {
    if (!open) return;
    setError(null);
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

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (loading) return;
    setError(null);
    const demo = demographicsPayload(demographics, { omitEmpty: true });

    if (mode === "create") {
      if (password.length < 8) {
        setError(t("auth.passwordMin"));
        return;
      }
      createMutation.mutate({
        name: name.trim(),
        email: email.trim(),
        password,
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
      updateMutation.mutate({
        id: user.id,
        name: nameFromParts ? user.name : name.trim(),
        ...(partsToSend ? { name_parts: partsToSend } : {}),
        email: email.trim(),
        role,
        ...demo,
      });
    }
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
            onValueChange={(v: string) => setRole(v as typeof role)}
            options={[
              { value: "student", label: t("auth.student") },
              { value: "teacher", label: t("auth.teacher") },
              // Admins are created on the server (create-admin), not here; an
              // existing admin keeps the option so the form shows their role.
              ...(mode === "edit" && user?.role === "admin"
                ? [{ value: "admin", label: t("auth.admin") }]
                : []),
            ]}
          />
        </div>
        {mode === "create" ? (
          <Input
            label={t("auth.password")}
            name="password"
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            required
            autoComplete="new-password"
          />
        ) : null}
        <DemographicsFields value={demographics} onChange={setDemographics} />
        {error ? (
          <p className="text-center text-sm text-red-600" role="alert">
            {error}
          </p>
        ) : null}
        <div className="flex flex-wrap gap-3 pt-2">
          <Button type="button" variant="secondary" className="min-w-0 flex-1" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button type="submit" variant="primary" className="min-w-0 flex-1" loading={loading}>
            {t("common.save")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
