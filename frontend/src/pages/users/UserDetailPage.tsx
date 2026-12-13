// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Pencil, Repeat, Trash2 } from "lucide-react";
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
import { roleBadgeVariant, roleTranslationKey } from "../../lib/roleLabels";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { useUser } from "../../data/users";
import { fullName, shortName } from "../../lib/personName";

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
      <PageShell title={t("users.userNotFound")}>
        <PageCard className="text-center">
          <p className="text-[var(--color-text-muted)]">{t("users.userNotFound")}</p>
          <Link to="/users" className="mt-4 inline-block text-[var(--color-primary)]">
            {t("users.backToList")}
          </Link>
        </PageCard>
      </PageShell>
    );
  }

  return (
    <PageShell
      backTo={{ to: "/users", label: t("users.backToList") }}
      breadcrumb={[
        { label: t("users.title"), to: "/users" },
        { label: fullName(user) },
      ]}
      title={fullName(user)}
      description={fullName(user) !== shortName(user) ? `${shortName(user)} · ${user.email}` : user.email}
      titleAside={<Badge variant={roleBadgeVariant(user.role)}>{t(roleTranslationKey(user.role))}</Badge>}
      meta={`${t("users.registrationDate")}: ${full(user.created_at)}`}
      actions={
        <>
          <Button type="button" variant="secondary" onClick={() => setFormOpen(true)}>
            <span className="inline-flex items-center gap-2">
              <Pencil className="h-4 w-4" />
              {t("common.edit")}
            </span>
          </Button>
          {user.role !== "admin" ? (
            <Button type="button" variant="secondary" onClick={() => setRoleOpen(true)}>
              <span className="inline-flex items-center gap-2">
                <Repeat className="h-4 w-4" />
                {t("users.roleDialog.title")}
              </span>
            </Button>
          ) : null}
          <Button type="button" variant="danger" onClick={() => setDeleteOpen(true)}>
            <span className="inline-flex items-center gap-2">
              <Trash2 className="h-4 w-4" />
              {t("common.delete")}
            </span>
          </Button>
        </>
      }
    >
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

      {user.role === "teacher" ? (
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

      {user.role === "supervisor" ? (
        <PageCard>
          <h2 className="mb-2 text-lg font-semibold text-[var(--color-text)]">{t("users.supervisor.teachersLink")}</h2>
          <Link to="/admin/supervision" className="text-sm text-[var(--color-primary)] underline-offset-4 hover:underline">
            {t("nav.supervision")}
          </Link>
        </PageCard>
      ) : null}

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

      <UserNotificationsSection userId={user.id} />

      <UserFormModal
        open={formOpen}
        mode="edit"
        user={user}
        onClose={() => setFormOpen(false)}
        onSaved={() => void userQuery.refetch()}
      />

      {user.role === "teacher" ? (
        <AssignSupervisorModal
          open={supervisorOpen}
          teacher={{ id: user.id, name: fullName(user) }}
          current={user.supervisor ?? null}
          onClose={() => setSupervisorOpen(false)}
          onSaved={() => void userQuery.refetch()}
        />
      ) : null}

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
    </PageShell>
  );
}
