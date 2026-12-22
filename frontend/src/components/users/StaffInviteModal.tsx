// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «دعوة أميرة حلقة». `POST /api/admin/staff` creates the account
// by e-mail (no password); she signs in with Google using that address. The
// invitation e-mail goes out only when mail is configured, so the dialog
// always shows the sign-in link to share. An address that already has an
// account (409 email_exists) is offered the role-change dialog instead.
// Phase 4: the role is a choice (أميرة / مشرفة), and a teacher may be given her
// supervisor at once (`supervisor_id`).
// AF-031: a third choice, «مشرفة المنصة», only with `staff_manage` (the super
// admin). The invitation gives the role to whoever owns the typed address, so
// for this role the dialog shows the address again and asks to confirm it
// before anything is sent.

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, Copy } from "lucide-react";
import { Button } from "../ui/Button";
import { Input } from "../ui/Input";
import { Modal } from "../ui/Modal";
import { FormSelect } from "../ui/select";
import { useInviteStaff, type StaffInviteResult } from "../../data/users";
import { useSupervisionBoard } from "../../data/supervision";
import { registerErrorCode } from "../../lib/registerErrors";
import { roleTranslationKey } from "../../lib/roleLabels";
import { can, mayManageAccount } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import type { Role } from "../../types";
import { SupervisorSelect } from "../supervision/SupervisorSelect";
import axios from "axios";
import { VideoGuideButton } from "../help/VideoGuideButton";

export interface ExistingAccount {
  id: string;
  role: Role;
  email: string;
}

export type StaffRole = "teacher" | "supervisor" | "platform_staff";

interface StaffInviteModalProps {
  open: boolean;
  onClose: () => void;
  /** The address already has an account: open the role-change dialog for it, with the role chosen here. */
  onChangeRole: (account: ExistingAccount, role: StaffRole) => void;
}

const INVITE_ERROR_KEYS: Record<string, string> = {
  invalid_email: "users.staffInvite.errors.invalidEmail",
  invalid_name: "auth.errors.invalidName",
  invalid_role: "users.roleChange.invalidRole",
  admin_role_locked: "users.roleChange.adminLocked",
  invalid_supervisor: "users.staffInvite.errors.invalidSupervisor",
  // AF-031: inviting a مشرفة المنصة without `staff_manage`.
  staff_manage_required: "users.roleChange.staffManageRequired",
};

function existingAccount(err: unknown, email: string): ExistingAccount | null {
  if (!axios.isAxiosError(err) || err.response?.status !== 409) return null;
  const data = err.response.data as { id?: unknown; role?: unknown } | undefined;
  if (typeof data?.id !== "string") return null;
  const role =
    data.role === "teacher" || data.role === "supervisor" || data.role === "platform_staff" || data.role === "admin"
      ? data.role
      : "student";
  return { id: data.id, role, email };
}

export function StaffInviteModal({ open, onClose, onChangeRole }: StaffInviteModalProps) {
  const { t, i18n } = useTranslation();
  const viewer = useAuthStore((s) => s.user);
  const mayInviteStaff = can(viewer, "staff_manage");
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [locale, setLocale] = useState("ar");
  const [role, setRole] = useState<StaffRole>("teacher");
  const [supervisorId, setSupervisorId] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [existing, setExisting] = useState<ExistingAccount | null>(null);
  const [result, setResult] = useState<StaffInviteResult | null>(null);
  const [copied, setCopied] = useState(false);
  // AF-031: the address shown again for a مشرفة المنصة, before sending.
  const [confirming, setConfirming] = useState(false);

  const board = useSupervisionBoard(open);
  const supervisors = (board.data?.supervisors ?? []).map((s) => ({ id: s.id, name: s.name, role: s.role }));

  const invite = useInviteStaff(
    (r) => setResult(r),
    (message, err) => {
      setConfirming(false);
      const found = existingAccount(err, email.trim().toLowerCase());
      if (found) {
        setExisting(found);
        setError(null);
        return;
      }
      const code = registerErrorCode(err);
      const key = code ? INVITE_ERROR_KEYS[code] : undefined;
      setError(key ? t(key) : message);
    },
  );

  useEffect(() => {
    if (!open) return;
    setName("");
    setEmail("");
    setLocale(i18n.language === "en" ? "en" : "ar");
    setRole("teacher");
    setSupervisorId("");
    setError(null);
    setExisting(null);
    setResult(null);
    setCopied(false);
    setConfirming(false);
  }, [open, i18n.language]);

  function submit(e: React.FormEvent) {
    e.preventDefault();
    if (invite.isPending) return;
    setError(null);
    setExisting(null);
    if (role === "platform_staff" && !confirming) {
      setConfirming(true);
      return;
    }
    send();
  }

  function send() {
    if (invite.isPending) return;
    if (role === "platform_staff" && !mayInviteStaff) return;
    invite.mutate({
      name: name.trim(),
      email: email.trim(),
      role,
      locale,
      ...(role === "teacher" && supervisorId ? { supervisor_id: supervisorId } : {}),
    });
  }

  async function copyLink() {
    if (!result) return;
    try {
      await navigator.clipboard.writeText(result.sign_in_url);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  }

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("users.staffInvite.title")}
      titleAside={<VideoGuideButton screen="users#invite" compact />}
    >
      {result ? (
        <div className="space-y-4" data-testid="staff-invite-done">
          <p className="text-sm font-medium text-[var(--color-text)]" role="status">
            {t("users.staffInvite.done", { email: result.user.email })}
          </p>
          <p className="text-sm text-[var(--color-text-muted)]">
            {result.email_sent ? t("users.staffInvite.emailSent") : t("users.staffInvite.emailOff")}
          </p>
          <div>
            <label htmlFor="staff-sign-in-link" className="mb-1.5 block text-sm font-medium text-[var(--color-text)]">
              {t("users.staffInvite.linkLabel")}
            </label>
            <div className="flex gap-2">
              <input
                id="staff-sign-in-link"
                readOnly
                dir="ltr"
                value={result.sign_in_url}
                className="min-w-0 flex-1 rounded-xl border border-gray-200 bg-[var(--color-bg)] px-3 py-2 text-sm"
                onFocus={(e) => e.currentTarget.select()}
              />
              <Button type="button" variant="outline" size="icon" aria-label={t("users.staffInvite.copy")} onClick={() => void copyLink()}>
                {copied ? <Check className="h-4 w-4" /> : <Copy className="h-4 w-4" />}
              </Button>
            </div>
            <p className="mt-2 text-xs text-[var(--color-text-muted)]">{t("users.staffInvite.linkHint")}</p>
          </div>
          <Button type="button" variant="primary" fullWidth onClick={onClose}>
            {t("common.close")}
          </Button>
        </div>
      ) : confirming ? (
        <div className="space-y-4" data-testid="staff-invite-confirm" role="alertdialog" aria-labelledby="staff-invite-confirm-text">
          <p id="staff-invite-confirm-text" className="text-sm text-[var(--color-text)]">
            {t("users.staffInvite.confirmPlatformStaff")}
          </p>
          <p
            dir="ltr"
            className="break-all rounded-xl border border-amber-300 bg-amber-50 px-3 py-2.5 text-center text-base font-semibold text-amber-900"
          >
            {email.trim().toLowerCase()}
          </p>
          <p className="text-xs text-[var(--color-text-muted)]">{t("users.staffInvite.confirmPlatformStaffHint")}</p>
          {error ? (
            <p className="text-sm text-red-600" role="alert">
              {error}
            </p>
          ) : null}
          <div className="flex flex-wrap gap-3 pt-2">
            <Button type="button" variant="secondary" className="min-w-0 flex-1" onClick={() => setConfirming(false)}>
              {t("users.staffInvite.confirmEdit")}
            </Button>
            <Button type="button" variant="primary" className="min-w-0 flex-1" loading={invite.isPending} onClick={send}>
              {t("users.staffInvite.confirmSend")}
            </Button>
          </div>
        </div>
      ) : (
        <form onSubmit={submit} className="space-y-4">
          <p className="text-sm text-[var(--color-text-muted)]">{t("users.staffInvite.intro")}</p>
          <Input label={t("auth.name")} name="staff-name" value={name} onChange={(e) => setName(e.target.value)} required />
          <Input
            label={t("auth.email")}
            name="staff-email"
            type="email"
            dir="ltr"
            value={email}
            onChange={(e) => {
              setEmail(e.target.value);
              setExisting(null);
            }}
            required
          />
          <fieldset>
            <legend className="mb-1.5 block text-sm font-medium text-[var(--color-text)]">{t("users.roleField")}</legend>
            <div className={`grid gap-2 ${mayInviteStaff ? "grid-cols-1 sm:grid-cols-3" : "grid-cols-2"}`}>
              {(
                [
                  ["teacher", t("users.staffInvite.roleTeacher")],
                  ["supervisor", t("users.staffInvite.roleSupervisor")],
                  ...(mayInviteStaff ? ([["platform_staff", t("users.staffInvite.rolePlatformStaff")]] as const) : []),
                ] as const
              ).map(([value, label]) => (
                <label
                  key={value}
                  className={`flex cursor-pointer items-center gap-2 rounded-xl border px-3 py-2.5 text-sm ${
                    role === value
                      ? "border-[var(--color-primary)] bg-[var(--color-primary)]/10 font-medium"
                      : "border-gray-200"
                  }`}
                >
                  <input
                    type="radio"
                    name="staff-invite-role"
                    value={value}
                    checked={role === value}
                    onChange={() => {
                      setRole(value);
                      setExisting(null);
                      setConfirming(false);
                    }}
                  />
                  {label}
                </label>
              ))}
            </div>
          </fieldset>
          {role === "teacher" ? (
            <SupervisorSelect
              id="staff-invite-supervisor"
              label={t("users.staffInvite.supervisorLabel")}
              value={supervisorId}
              onChange={setSupervisorId}
              supervisors={supervisors}
              noneLabel={t("users.staffInvite.noSupervisor")}
            />
          ) : null}
          <div className="grid gap-4 sm:grid-cols-2">
            <div>
              <label htmlFor="staff-invite-locale" className="mb-1.5 block text-sm font-medium text-[var(--color-text)]">
                {t("users.staffInvite.emailLanguage")}
              </label>
              <FormSelect
                id="staff-invite-locale"
                aria-label={t("users.staffInvite.emailLanguage")}
                triggerClassName="w-full rounded-xl border border-gray-200 bg-[var(--color-surface)] py-2.5 text-start"
                value={locale}
                onValueChange={setLocale}
                options={[
                  { value: "ar", label: "العربية" },
                  { value: "en", label: "English" },
                ]}
              />
            </div>
          </div>
          {error ? (
            <p className="text-sm text-red-600" role="alert">
              {error}
            </p>
          ) : null}
          {existing ? (
            <div
              className="space-y-2 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900"
              role="alert"
              data-testid="staff-email-exists"
            >
              <p>{t("users.staffInvite.exists", { role: t(roleTranslationKey(existing.role)) })}</p>
              {mayManageAccount(viewer, existing.role) &&
              existing.role !== role &&
              (existing.role === "student" ||
                (existing.role === "teacher" && role === "supervisor") ||
                role === "platform_staff") ? (
                <Button type="button" variant="primary" size="sm" onClick={() => onChangeRole(existing, role)}>
                  {role === "supervisor"
                    ? t("users.staffInvite.changeRoleToSupervisor")
                    : role === "platform_staff"
                      ? t("users.staffInvite.changeRoleToPlatformStaff")
                      : t("users.staffInvite.changeRoleInstead")}
                </Button>
              ) : null}
            </div>
          ) : null}
          <div className="flex flex-wrap gap-3 pt-2">
            <Button type="button" variant="secondary" className="min-w-0 flex-1" onClick={onClose}>
              {t("common.cancel")}
            </Button>
            <Button type="submit" variant="primary" className="min-w-0 flex-1" loading={invite.isPending}>
              {t("users.staffInvite.submit")}
            </Button>
          </div>
        </form>
      )}
    </Modal>
  );
}
