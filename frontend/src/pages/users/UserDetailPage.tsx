// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Lock, Pencil, Repeat, Trash2 } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { UserFormModal } from "../../components/users/UserFormModal";
import { DeleteConfirmModal } from "../../components/users/DeleteConfirmModal";
import { RoleChangeModal } from "../../components/users/RoleChangeModal";
import { UserCommunicationSection } from "../../components/users/UserCommunicationSection";
import { UserNotificationsSection } from "../../components/users/UserNotificationsSection";
import { PageCard } from "../../components/layout/PageCard";
import { PageShell } from "../../components/layout/PageShell";
import { ProfileDetailsSummary } from "../../components/profile/ProfileDetailsSummary";
import { AssignSupervisorModal } from "../../components/supervision/AssignSupervisorModal";
import { UniversityEmailCard } from "../../components/users/UniversityEmailCard";
import { AssignedTeachersCard } from "../../components/users/AssignedTeachersCard";
import { WorkBadges } from "../../components/users/WorkBadges";
import { isSupervisingRole, roleBadgeVariant, roleTranslationKey } from "../../lib/roleLabels";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { useUser } from "../../data/users";
import { fullName, shortName } from "../../lib/personName";
import { accountLockReason, mayManageAccount } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";

export function UserDetailPage() {
  const { t } = useTranslation();
  const { full } = useLocaleDate();
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const [formOpen, setFormOpen] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [supervisorOpen, setSupervisorOpen] = useState(false);
  const [roleOpen, setRoleOpen] = useState(false);

  const userQuery = useUser(id);
  const viewer = useAuthStore((s) => s.user);

  const user = userQuery.data ?? null;
  const loading = userQuery.isPending;
  // Stable while the user is unchanged: the dialog resets when its target changes.
  const roleTarget = useMemo(
    () => (user ? { id: user.id, label: fullName(user), role: user.role } : null),
    [user],
  );

  if (loading) {
    return (
      <div className="flex justify-center py-16">
        <div className="h-10 w-10 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
      </div>
    );
  }

  if (!user) {
    return (
      <PageShell
      helpScreen="user" title={t("users.userNotFound")}>
        <PageCard className="text-center">
          <p className="text-[var(--color-text-muted)]">{t("users.userNotFound")}</p>
          <Link to="/users" className="mt-4 inline-block text-[var(--color-primary)]">
            {t("users.backToList")}
          </Link>
        </PageCard>
      </PageShell>
    );
  }

  // AF-031: the rank rule. A super admin account is locked for everyone; a
  // مشرفة المنصة account unless the viewer has `staff_manage`. Locked: no edit,
  // role change, e-mails or delete, and a short line why.
  const manageable = mayManageAccount(viewer, user.role);
  const lockReason = manageable ? null : (accountLockReason(viewer, user.role) ?? "users.locked.admin");

  return (
    <PageShell
      helpScreen="user"
      backTo={{ to: "/users", label: t("users.backToList") }}
      breadcrumb={[
        { label: t("users.title"), to: "/users" },
        { label: fullName(user) },
      ]}
      title={fullName(user)}
      description={fullName(user) !== shortName(user) ? `${shortName(user)} · ${user.email}` : user.email}
      titleAside={
        <span className="flex flex-wrap items-center gap-1">
          <Badge variant={roleBadgeVariant(user.role)}>{t(roleTranslationKey(user.role))}</Badge>
          <WorkBadges user={user} />
        </span>
      }
      meta={`${t("users.registrationDate")}: ${full(user.created_at)}`}
      actions={
        manageable ? (
          <>
            <Button type="button" variant="secondary" onClick={() => setFormOpen(true)}>
              <span className="inline-flex items-center gap-2">
                <Pencil className="h-4 w-4" />
                {t("common.edit")}
              </span>
            </Button>
            <Button type="button" variant="secondary" onClick={() => setRoleOpen(true)}>
              <span className="inline-flex items-center gap-2">
                <Repeat className="h-4 w-4" />
                {t("users.roleDialog.title")}
              </span>
            </Button>
            <Button type="button" variant="danger" onClick={() => setDeleteOpen(true)}>
              <span className="inline-flex items-center gap-2">
                <Trash2 className="h-4 w-4" />
                {t("common.delete")}
              </span>
            </Button>
          </>
        ) : undefined
      }
    >
      {lockReason ? (
        <p
          className="flex items-start gap-2 rounded-xl border border-gray-200 bg-[var(--color-bg)] px-4 py-3 text-sm text-[var(--color-text)]"
          role="note"
          data-testid="account-locked"
        >
          <Lock className="mt-0.5 h-4 w-4 shrink-0 text-[var(--color-text-muted)]" aria-hidden />
          <span>{t(lockReason)}</span>
        </p>
      ) : null}
      <PageCard>
        <h2 className="mb-4 text-lg font-semibold text-[var(--color-text)]">{t("users.personalDetails")}</h2>
        <ProfileDetailsSummary user={user} />
      </PageCard>

      {user.university_email_status?.applies ? (
        <UniversityEmailCard
          userId={user.id}
          status={user.university_email_status}
          universityCode={user.university_code ?? null}
          onChanged={() => void userQuery.refetch()}
        />
      ) : null}

      {user.role === "teacher" && manageable ? (
        <PageCard data-testid="teacher-supervisor">
          <h2 className="mb-2 text-lg font-semibold text-[var(--color-text)]">{t("users.supervisor.title")}</h2>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <p className="min-w-0 text-sm text-[var(--color-text)]">
              {user.supervisor ? user.supervisor.name : t("users.supervisor.none")}
            </p>
            <Button type="button" variant="secondary" size="sm" onClick={() => setSupervisorOpen(true)}>
              {t("users.supervisor.change")}
            </Button>
          </div>
        </PageCard>
      ) : null}

      {isSupervisingRole(user.role) ? <AssignedTeachersCard supervisorId={user.id} /> : null}

      {user.role === "teacher" || user.role === "supervisor" || user.role === "student" ? (
        <UserCommunicationSection
          userId={user.id}
          userName={user.name}
          userEmail={user.email}
          // AF-019 phase 4: a supervisor gets the teacher's messages.
          role={user.role === "student" ? "student" : "teacher"}
          profileCompletionPending={user.profile_completion_pending}
        />
      ) : null}

      <UserNotificationsSection userId={user.id} readOnly={!manageable} />

      {manageable ? (
        <UserFormModal
          open={formOpen}
          mode="edit"
          user={user}
          onClose={() => setFormOpen(false)}
          onSaved={() => void userQuery.refetch()}
        />
      ) : null}

      {user.role === "teacher" && manageable ? (
        <AssignSupervisorModal
          open={supervisorOpen}
          teacher={{ id: user.id, name: fullName(user) }}
          current={user.supervisor ?? null}
          onClose={() => setSupervisorOpen(false)}
          onSaved={() => void userQuery.refetch()}
        />
      ) : null}

      {manageable ? (
        <>
          <RoleChangeModal
            open={roleOpen}
            target={roleOpen ? roleTarget : null}
            onClose={() => setRoleOpen(false)}
            onChanged={() => void userQuery.refetch()}
          />

          <DeleteConfirmModal
            open={deleteOpen}
            userId={user.id}
            userName={user.name}
            onClose={() => setDeleteOpen(false)}
            onDeleted={() => navigate("/users", { replace: true })}
          />
        </>
      ) : null}
    </PageShell>
  );
}
