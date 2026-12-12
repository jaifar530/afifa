// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useTranslation } from "react-i18next";
import type { Room } from "../../types";
import { Modal } from "../ui/Modal";
import { RoomForm } from "./RoomForm";

interface RoomFormModalProps {
  open: boolean;
  mode: "create" | "edit";
  room: Room | null;
  /** AF-019: the form offers a teacher picker (`room_assign_teacher`). */
  choosesTeacher: boolean;
  /** AF-019 phase 5: create the halaqah for this teacher (no picker). */
  forTeacher?: { id: string; name: string } | null;
  onClose: () => void;
  /** On create, receives the new room; on edit, called with no argument. */
  onSaved: (createdRoom?: Room) => void;
}

export function RoomFormModal({
  open,
  mode,
  room,
  choosesTeacher,
  forTeacher = null,
  onClose,
  onSaved,
}: RoomFormModalProps) {
  const { t } = useTranslation();

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={mode === "create" ? t("rooms.addRoomModal") : t("rooms.editRoomModal")}
    >
      <RoomForm
        active={open}
        mode={mode}
        room={room}
        choosesTeacher={choosesTeacher}
        forTeacher={forTeacher}
        onCancel={onClose}
        onSuccess={(created) => {
          onSaved(created);
          onClose();
        }}
      />
    </Modal>
  );
}
