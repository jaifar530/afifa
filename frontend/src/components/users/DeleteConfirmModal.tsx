// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org
//
// AF-062: the delete dialog of /users and the user page. It asks the server
// first what the account holds (`GET /api/users/{id}/delete-preview`). An
// account with no حلقات is deleted as before. For a أميرة who still has
// some, the dialog speaks to the admin about her (third person), lists her
// حلقات, and offers two choices: move them all to another أميرة (the
// default, recommended), or delete them with her, which is offered only when
// they hold no record and the viewer is the super admin, and asks for the
// word «حذف» typed out.

import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { FormSelect } from "../ui/select";
import { useDeletePreview, useDeleteUser, type DeletePreview, type DeletePreviewRoom } from "../../data/users";
import { ACCOUNT_ERROR_KEYS, registerErrorCode } from "../../lib/registerErrors";
import axios from "axios";

interface DeleteConfirmModalProps {
  open: boolean;
  userId: string | null;
  userName: string;
  onClose: () => void;
  onDeleted: () => void;
}

type RoomsChoice = "move" | "delete";

/** The dialog names her by her role: a مشرفة الأميرات (AF-062) or a مشرفة
 * المنصة (AF-065) who teaches has the same choices, her own wording. */
const TEACHER_TEXTS = { title: "users.deleteTeacher.title", intro: "users.deleteTeacher.intro" };
const ROLE_TEXTS: Record<string, typeof TEACHER_TEXTS> = {
  supervisor: { title: "users.deleteTeacher.titleSupervisor", intro: "users.deleteTeacher.introSupervisor" },
  platform_staff: { title: "users.deleteTeacher.titlePlatformStaff", intro: "users.deleteTeacher.introPlatformStaff" },
};

/** AF-062: refusals of `DELETE /api/users/{id}` about her rooms. */
const ROOMS_ERROR_KEYS: Record<string, string> = {
  teacher_has_rooms: "errors.teacher_has_rooms",
  invalid_move_target: "users.deleteTeacher.errors.invalid_move_target",
  rooms_have_history: "users.deleteTeacher.errors.rooms_have_history",
  delete_rooms_forbidden: "users.deleteTeacher.errors.delete_rooms_forbidden",
  teacher_session_live: "users.deleteTeacher.errors.teacher_session_live",
  teacher_time_clash: "users.deleteTeacher.errors.teacher_time_clash",
  room_options_conflict: "users.deleteTeacher.errors.room_options_conflict",
};

function errorBody(err: unknown): Record<string, unknown> {
  if (!axios.isAxiosError(err)) return {};
  const data = err.response?.data;
  return data && typeof data === "object" ? (data as Record<string, unknown>) : {};
}

export function DeleteConfirmModal({ open, userId, userName, onClose, onDeleted }: DeleteConfirmModalProps) {
  const { t } = useTranslation();
  const [error, setError] = useState<string | null>(null);
  const [choice, setChoice] = useState<RoomsChoice>("move");
  const [moveTo, setMoveTo] = useState("");
  const [typed, setTyped] = useState("");

  const preview = useDeletePreview(userId, open);
  const data: DeletePreview | undefined = preview.data;
  const rooms = data?.rooms ?? [];
  const hasRooms = rooms.length > 0;
  const texts = ROLE_TEXTS[data?.role ?? ""] ?? TEACHER_TEXTS;

  const deleteMutation = useDeleteUser(
    () => {
      onDeleted();
      onClose();
    },
    (message, err) => {
      const code = registerErrorCode(err);
      const key = code ? (ROOMS_ERROR_KEYS[code] ?? ACCOUNT_ERROR_KEYS[code]) : undefined;
      if (code === "teacher_time_clash") {
        const body = errorBody(err);
        setError(
          t(key ?? "", {
            moving: String(body.moving_series_name ?? ""),
            series: String(body.series_name ?? ""),
          }),
        );
        return;
      }
      setError(key ? t(key) : message);
    },
  );
  const loading = deleteMutation.isPending;

  useEffect(() => {
    if (open) {
      setError(null);
      setChoice("move");
      setMoveTo("");
      setTyped("");
    }
  }, [open]);

  const blockers = data?.delete_rooms_blockers ?? [];
  const live = rooms.some((r) => r.live);
  const mayDeleteRooms = !!data?.may_delete_rooms && blockers.length === 0;
  const needsSuperAdmin = !!data?.needs_super_admin;
  const confirmWord = t("users.deleteTeacher.confirmWord");
  const candidates = data?.candidates ?? [];
  const showGoogle = !!data && hasRooms && (data.google_connected || data.totals.google_events > 0);

  const canSubmit = useMemo(() => {
    if (!userId || loading || preview.isLoading) return false;
    if (needsSuperAdmin || live) return false;
    if (!hasRooms) return true;
    if (choice === "move") return moveTo !== "";
    return mayDeleteRooms && typed.trim() === confirmWord;
  }, [userId, loading, preview.isLoading, needsSuperAdmin, live, hasRooms, choice, moveTo, mayDeleteRooms, typed, confirmWord]);

  function confirmDelete() {
    if (!userId || !canSubmit) return;
    setError(null);
    if (!hasRooms) {
      deleteMutation.mutate(userId);
    } else if (choice === "move") {
      deleteMutation.mutate({ id: userId, moveRoomsTo: moveTo });
    } else {
      deleteMutation.mutate({ id: userId, deleteRooms: true });
    }
  }

  const submitLabel = !hasRooms
    ? t("common.delete")
    : choice === "move"
      ? t("users.deleteTeacher.submitMove")
      : t("users.deleteTeacher.submitDelete");

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={hasRooms ? t(texts.title, { name: userName || "—" }) : t("users.deleteTitle")}
      contentClassName={hasRooms ? "sm:max-w-xl" : undefined}
    >
      {preview.isLoading ? (
        <p className="mb-6 text-sm text-[var(--color-text-muted)]" role="status">
          {t("users.deleteTeacher.loading")}
        </p>
      ) : hasRooms && data ? (
        <div className="mb-4 space-y-4" data-testid="delete-teacher-rooms">
          <p className="text-[var(--color-text)]">{t(texts.intro, { count: rooms.length })}</p>
          <ul className="space-y-2" aria-label={t("users.deleteTeacher.roomsLabel")}>
            {rooms.map((room) => (
              <RoomLine key={room.id} room={room} />
            ))}
          </ul>

          {live ? (
            <p className="rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900" role="alert">
              {t("users.deleteTeacher.errors.teacher_session_live")}
            </p>
          ) : null}
          {needsSuperAdmin ? (
            <p className="rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900" role="note">
              {t("users.deleteTeacher.needsSuperAdmin")}
            </p>
          ) : null}

          {!needsSuperAdmin && !live ? (
            <fieldset className="space-y-3 rounded-lg border border-gray-200 p-3" data-testid="delete-teacher-choice">
              <legend className="px-1 text-sm font-medium text-[var(--color-text)]">
                {t("users.deleteTeacher.choose")}
              </legend>
              <label className="flex items-start gap-2 text-sm text-[var(--color-text)]">
                <input
                  type="radio"
                  className="mt-1"
                  name="delete-teacher-rooms"
                  value="move"
                  checked={choice === "move"}
                  onChange={() => setChoice("move")}
                />
                <span>
                  <span className="font-medium">{t("users.deleteTeacher.move")}</span>
                  <span className="block text-xs text-[var(--color-text-muted)]">{t("users.deleteTeacher.moveHint")}</span>
                </span>
              </label>
              {choice === "move" ? (
                candidates.length > 0 ? (
                  <div className="ps-6">
                    <label
                      htmlFor="delete-teacher-move-to"
                      className="mb-1.5 block text-sm font-medium text-[var(--color-text)]"
                    >
                      {t("users.deleteTeacher.moveTo")}
                    </label>
                    <FormSelect
                      id="delete-teacher-move-to"
                      aria-label={t("users.deleteTeacher.moveTo")}
                      triggerClassName="w-full rounded-xl border border-gray-200 bg-[var(--color-surface)] py-2.5 text-start"
                      triggerStyle={{ color: "var(--color-text)" }}
                      value={moveTo}
                      placeholder={t("users.deleteTeacher.movePlaceholder")}
                      onValueChange={(v) => {
                        setMoveTo(v);
                        setError(null);
                      }}
                      options={[
                        { value: "", label: t("users.deleteTeacher.movePlaceholder") },
                        ...candidates.map((c) => ({
                          value: c.id,
                          label: t("users.deleteTeacher.candidate", {
                            name: c.name || c.email,
                            email: c.email,
                            count: c.rooms,
                          }),
                        })),
                      ]}
                    />
                  </div>
                ) : (
                  <p className="ps-6 text-xs text-[var(--color-text-muted)]" role="note">
                    {t("users.deleteTeacher.noCandidates")}
                  </p>
                )
              ) : null}

              <label className="flex items-start gap-2 text-sm text-[var(--color-text)]">
                <input
                  type="radio"
                  className="mt-1"
                  name="delete-teacher-rooms"
                  value="delete"
                  checked={choice === "delete"}
                  disabled={!mayDeleteRooms}
                  onChange={() => setChoice("delete")}
                />
                <span>
                  <span className="font-medium">{t("users.deleteTeacher.delete")}</span>
                  {!data.may_delete_rooms ? (
                    <span className="block text-xs text-[var(--color-text-muted)]">
                      {t("users.deleteTeacher.errors.delete_rooms_forbidden")}
                    </span>
                  ) : blockers.length > 0 ? (
                    <span className="block text-xs text-[var(--color-text-muted)]" data-testid="delete-rooms-blocked">
                      {t("users.deleteTeacher.blocked", {
                        reasons: blockers.map((b) => t(`users.deleteTeacher.blockers.${b}`)).join("، "),
                      })}
                    </span>
                  ) : null}
                </span>
              </label>
              {choice === "delete" && mayDeleteRooms ? (
                <div
                  className="space-y-2 rounded-lg border border-red-200 bg-red-50 p-3 text-sm text-red-900"
                  data-testid="delete-rooms-loss"
                >
                  <p className="font-medium">{t("users.deleteTeacher.loses")}</p>
                  <ul className="list-disc space-y-0.5 ps-5">
                    <li>{t("users.deleteTeacher.loseRooms", { count: rooms.length })}</li>
                    <li>{t("users.deleteTeacher.loseUpcoming", { count: data.totals.sessions_upcoming })}</li>
                    <li>{t("users.deleteTeacher.loseEnrolments", { count: data.totals.students + data.totals.pending })}</li>
                    <li>{t("users.deleteTeacher.loseLinks")}</li>
                  </ul>
                  <p className="text-xs">{t("users.deleteTeacher.loseNote")}</p>
                  <label htmlFor="delete-teacher-typed" className="block pt-1 font-medium">
                    {t("users.deleteTeacher.typeToConfirm", { word: confirmWord })}
                  </label>
                  <input
                    id="delete-teacher-typed"
                    className="w-full rounded-lg border border-red-300 bg-white px-3 py-2 text-[var(--color-text)]"
                    value={typed}
                    autoComplete="off"
                    onChange={(e) => setTyped(e.target.value)}
                  />
                </div>
              ) : null}
            </fieldset>
          ) : null}

          {showGoogle ? (
            <p className="text-xs text-[var(--color-text-muted)]" role="note">
              {t("users.deleteTeacher.google")}
            </p>
          ) : null}
        </div>
      ) : (
        <>
          <p className="mb-6 text-[var(--color-text-muted)]">{t("users.deleteConfirm", { name: userName || "—" })}</p>
          {preview.isError ? (
            <div
              className="mb-4 flex flex-wrap items-center gap-2 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900"
              role="note"
              data-testid="delete-preview-failed"
            >
              <span className="flex-1">{t("users.deleteTeacher.loadFailed")}</span>
              <Button type="button" variant="secondary" size="sm" onClick={() => void preview.refetch()}>
                {t("users.deleteTeacher.retry")}
              </Button>
            </div>
          ) : null}
          {needsSuperAdmin ? (
            <p className="mb-4 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900" role="note">
              {t("users.accountErrors.userHasHistory")}
            </p>
          ) : null}
        </>
      )}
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
          variant="danger"
          className="min-w-0 flex-1"
          loading={loading}
          disabled={!canSubmit}
          onClick={confirmDelete}
        >
          {submitLabel}
        </Button>
      </div>
    </Modal>
  );
}

function RoomLine({ room }: { room: DeletePreviewRoom }) {
  const { t } = useTranslation();
  return (
    <li className="rounded-lg border border-gray-200 px-3 py-2 text-sm" data-testid="delete-teacher-room">
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-medium text-[var(--color-text)]">{room.name}</span>
        {!room.is_active ? (
          <span className="rounded bg-gray-100 px-1.5 py-0.5 text-xs text-[var(--color-text-muted)]">
            {t("users.deleteTeacher.archived")}
          </span>
        ) : null}
        {room.live ? (
          <span className="rounded bg-amber-100 px-1.5 py-0.5 text-xs text-amber-900">{t("users.deleteTeacher.live")}</span>
        ) : null}
      </div>
      <p className="mt-0.5 text-xs text-[var(--color-text-muted)]">
        {t("users.deleteTeacher.roomStats", {
          students: room.students,
          pending: room.pending,
          upcoming: room.sessions_upcoming,
          held: room.sessions_held,
        })}
      </p>
      {room.recitations + room.attendance + room.certificates > 0 ? (
        <p className="text-xs text-[var(--color-text-muted)]">
          {t("users.deleteTeacher.roomRecords", {
            recitations: room.recitations,
            attendance: room.attendance,
            certificates: room.certificates,
          })}
        </p>
      ) : null}
    </li>
  );
}
