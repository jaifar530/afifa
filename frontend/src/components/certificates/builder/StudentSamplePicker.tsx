// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: «طالبة حقيقية»: preview the template with a real student's data
// (search by name or e-mail; admins only, like the builder).

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Modal } from "../../ui/Modal";
import { Button } from "../../ui/Button";
import { useUsersList } from "../../../data/users";
import { useDebouncedValue } from "../../../hooks/useDebouncedValue";
import { INPUT } from "./fields";

export function StudentSamplePicker({
  open,
  onClose,
  onPick,
}: {
  open: boolean;
  onClose: () => void;
  onPick: (student: { id: string; name: string }) => void;
}) {
  const { t } = useTranslation();
  const [search, setSearch] = useState("");
  const q = useDebouncedValue(search, 300);
  const enabled = open && q.trim().length >= 2;
  const users = useUsersList({ search: q, role: "student", limit: 10, enabled });
  const items = enabled ? (users.data?.items ?? []) : [];

  return (
    <Modal open={open} title={t("certificates.builder.student.title")} onClose={onClose}>
      <div className="space-y-3">
        <input
          type="search"
          className={INPUT}
          placeholder={t("certificates.builder.student.search")}
          aria-label={t("certificates.builder.student.search")}
          value={search}
          onChange={(e) => setSearch(e.target.value)}
        />
        {enabled && items.length === 0 && !users.isFetching ? (
          <p className="text-sm text-[var(--color-text-muted)]">{t("certificates.builder.student.empty")}</p>
        ) : (
          <ul className="divide-y divide-gray-100 rounded-xl border border-gray-100">
            {items.map((u) => (
              <li key={u.id} className="flex items-center justify-between gap-2 px-3 py-2">
                <div className="min-w-0">
                  <p className="truncate text-sm font-medium">{u.full_name || u.name}</p>
                  {u.name_parts_pending ? (
                    <p className="text-xs text-amber-800">{t("certificates.builder.student.pending")}</p>
                  ) : null}
                </div>
                <Button
                  type="button"
                  size="xs"
                  variant="outline"
                  onClick={() => {
                    onPick({ id: u.id, name: u.full_name || u.name });
                    onClose();
                  }}
                >
                  {t("certificates.builder.student.pick")}
                </Button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </Modal>
  );
}
