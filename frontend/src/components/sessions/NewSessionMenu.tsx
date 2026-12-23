// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { CalendarClock, Plus, Radio, Repeat, type LucideIcon } from "lucide-react";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { InstantHalaqahPickerModal } from "./InstantHalaqahPickerModal";
import { SessionFormModal } from "./SessionFormModal";
import { useRoomsList } from "../../data/rooms";
import { useCreateInstantSession } from "../../data/sessions";
import { can } from "../../lib/permissions";
import { isTeachingRole } from "../../lib/roleLabels";
import { useAuthStore } from "../../stores/authStore";
import { cn } from "@/lib/utils";

export interface NewSessionMenuProps {
  /** Button visual style. */
  variant?: "primary" | "secondary" | "ghost";
  size?: "sm" | "default" | "lg";
  className?: string;
  /** Optional room preselected in the later/recurring form. */
  defaultRoomId?: string;
  /** Override the trigger label (defaults to newSession.button). */
  label?: string;
  /** Controlled open state for the modal (e.g. checklist / cockpit). */
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}

function IntentCard({
  icon: Icon,
  title,
  description,
  onSelect,
}: {
  icon: LucideIcon;
  title: string;
  description: string;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onSelect}
      className={cn(
        "group w-full rounded-xl border border-[#E5E7EB] bg-white p-5 text-start transition hover:shadow-sm",
        "hover:border-primary hover:bg-primary/5",
        "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary",
      )}
    >
      <Icon
        size={32}
        className="shrink-0 text-[#6B7280] transition group-hover:text-[var(--color-gold)]"
        aria-hidden
      />
      <h2 className="mt-3 text-lg font-semibold text-[var(--color-text)]">{title}</h2>
      <p className="mt-1 text-sm text-[#6B7280]">{description}</p>
    </button>
  );
}

export function NewSessionMenu({
  variant = "primary",
  size = "default",
  className,
  defaultRoomId,
  label,
  open: openProp,
  onOpenChange,
}: NewSessionMenuProps) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const user = useAuthStore((s) => s.user);
  // AF-019 phase 2: the admin's role switches for teachers.
  const maySchedule = can(user, "sessions_manage");
  const mayCreateRoom = can(user, "room_create");
  // AF-065: «ابدئي حلقة الآن» is for who teaches; the super admin does not
  // (the server refuses to make a group in her name).
  const teaches = isTeachingRole(user?.role);
  const [uncontrolledOpen, setUncontrolledOpen] = useState(false);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [formOpen, setFormOpen] = useState(false);
  const [defaultRepeat, setDefaultRepeat] = useState(false);
  const [instantError, setInstantError] = useState<string | null>(null);

  const controlled = openProp !== undefined;
  const open = controlled ? openProp : uncontrolledOpen;

  function setOpen(next: boolean) {
    if (!controlled) setUncontrolledOpen(next);
    onOpenChange?.(next);
  }

  // AF-065: «ابدئي حلقة الآن» starts in a halaqah she teaches herself. A
  // مشرفة المنصة (or the admin) sees every halaqah in the plain list, so a
  // platform with one group started that group's حلقة without its teacher;
  // a مشرفة الأميرات was offered her أميرات' groups, which the server refuses.
  const roomsQuery = useRoomsList(
    "new-session-menu-mine",
    { active: true, mine: true },
    { staleTime: 60_000, enabled: teaches },
  );
  const ownRooms = roomsQuery.data ?? [];
  // A مقرر group's حلقات come from the مقرر: the server refuses an instant one
  // there (`course_series_generated`), so only free groups are offered.
  const rooms = ownRooms.filter((r) => !r.course_id);
  // Only مقرر groups and no right to make a free one: nothing to start in.
  const nothingToStart = rooms.length === 0 && ownRooms.length > 0 && !mayCreateRoom;

  /** Said inside the menu, so the menu is open. */
  function explainNothingToStart() {
    setInstantError(t("courses.errors.course_series_generated"));
    setOpen(true);
  }

  const instantMutation = useCreateInstantSession(
    (data) => {
      setPickerOpen(false);
      setInstantError(null);
      void navigate(`/sessions/${data.session_id}/live`);
    },
    (message, code) => {
      if (code === "room_required") {
        // The picker only with something to pick or to create in it.
        if (rooms.length > 0 || mayCreateRoom) setPickerOpen(true);
        else explainNothingToStart();
        return;
      }
      setInstantError(message);
    },
  );

  function startInstant(roomId: string | null, createNew = false) {
    setInstantError(null);
    instantMutation.mutate({ room_id: roomId, create_new: createNew });
  }

  function handleInstantClick() {
    if (nothingToStart) {
      explainNothingToStart();
      return;
    }
    setOpen(false);
    setInstantError(null);
    // Only مقرر groups: she sees the picker with «new group», rather than a
    // free group made without asking.
    if (rooms.length >= 2 || (rooms.length === 0 && ownRooms.length > 0 && mayCreateRoom)) {
      setPickerOpen(true);
      return;
    }
    startInstant(rooms.length === 1 ? rooms[0]!.id : null);
  }

  function openLater(repeat: boolean) {
    setOpen(false);
    setDefaultRepeat(repeat);
    setFormOpen(true);
  }

  return (
    <>
      <Button
        type="button"
        variant={variant}
        size={size}
        loading={instantMutation.isPending}
        className={cn(
          variant === "primary" && "shadow-md shadow-[var(--color-primary)]/25",
          className,
        )}
        onClick={() => setOpen(true)}
      >
        <span className="inline-flex items-center gap-2">
          <Plus className="h-4 w-4" />
          {label ?? t("newSession.button")}
        </span>
      </Button>

      <Modal
        open={open}
        onClose={() => {
          setOpen(false);
          setInstantError(null);
        }}
        title={t("newSession.button")}
        contentClassName="max-w-md sm:max-w-md"
      >
        <div className="grid grid-cols-1 gap-4">
          {teaches ? (
            <IntentCard
              icon={Radio}
              title={t("newSession.now")}
              description={t("newSession.nowDesc")}
              onSelect={handleInstantClick}
            />
          ) : null}
          {maySchedule ? (
            <>
              <IntentCard
                icon={CalendarClock}
                title={t("newSession.later")}
                description={t("newSession.laterDesc")}
                onSelect={() => openLater(false)}
              />
              <IntentCard
                icon={Repeat}
                title={t("newSession.recurring")}
                description={t("newSession.recurringDesc")}
                onSelect={() => openLater(true)}
              />
            </>
          ) : null}
        </div>
        {instantError ? (
          <p className="mt-4 text-center text-sm text-red-600" role="alert">
            {instantError}
          </p>
        ) : null}
      </Modal>

      <InstantHalaqahPickerModal
        open={pickerOpen}
        rooms={rooms}
        loading={instantMutation.isPending}
        onClose={() => setPickerOpen(false)}
        onPick={(roomId) => startInstant(roomId)}
        onNewHalaqah={mayCreateRoom ? () => startInstant(null, true) : undefined}
      />

      <SessionFormModal
        open={formOpen}
        mode="create"
        session={null}
        defaultRoomId={defaultRoomId}
        defaultRepeat={defaultRepeat}
        onClose={() => setFormOpen(false)}
        onSaved={() => setFormOpen(false)}
      />
    </>
  );
}
