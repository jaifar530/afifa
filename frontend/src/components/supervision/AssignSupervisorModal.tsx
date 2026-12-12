// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: «تغيير» next to a teacher's supervisor on `/users/:id`
// (`PUT /api/admin/supervision/{teacher_id}`).

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { useAssignSupervisor, useSupervisionBoard } from "../../data/supervision";
import type { SupervisorRef } from "../../types";
import { SupervisorSelect } from "./SupervisorSelect";

interface AssignSupervisorModalProps {
  open: boolean;
  teacher: { id: string; name: string };
  current: SupervisorRef | null;
  onClose: () => void;
  onSaved?: (supervisor: SupervisorRef | null) => void;
}

export function AssignSupervisorModal({ open, teacher, current, onClose, onSaved }: AssignSupervisorModalProps) {
  const { t } = useTranslation();
  const board = useSupervisionBoard(open);
  const [value, setValue] = useState(current?.id ?? "");
  const [error, setError] = useState<string | null>(null);
  const assign = useAssignSupervisor(
    (r) => {
      onSaved?.(r.supervisor);
      onClose();
    },
    (message) => setError(message),
  );

  useEffect(() => {
    if (!open) return;
    setValue(current?.id ?? "");
    setError(null);
  }, [open, current?.id]);

  const supervisors: SupervisorRef[] = (board.data?.supervisors ?? []).map((s) => ({ id: s.id, name: s.name }));

  return (
    <Modal open={open} onClose={onClose} title={t("users.supervisor.dialogTitle", { name: teacher.name })}>
      <form
        className="space-y-4"
        onSubmit={(e) => {
          e.preventDefault();
          if (assign.isPending) return;
          setError(null);
          assign.mutate({ teacherId: teacher.id, supervisorId: value || null });
        }}
      >
        <SupervisorSelect
          id="assign-supervisor"
          label={t("users.supervisor.title")}
          value={value}
          onChange={setValue}
          supervisors={supervisors}
          noneLabel={t("users.supervisor.none")}
          disabled={board.isPending}
        />
        {error ? (
          <p className="text-sm text-red-600" role="alert">
            {error}
          </p>
        ) : null}
        <div className="flex flex-wrap gap-3 pt-2">
          <Button type="button" variant="secondary" className="min-w-0 flex-1" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button
            type="submit"
            variant="primary"
            className="min-w-0 flex-1"
            loading={assign.isPending}
            disabled={(current?.id ?? "") === value}
          >
            {t("users.supervisor.save")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
