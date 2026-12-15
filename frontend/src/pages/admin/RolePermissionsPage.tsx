// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «صلاحيات الأدوار» (`/admin/roles`). AF-031: opens with
// `users_manage` (platform staff read it to explain a refusal); the switches
// change only with `app_settings` (the super admin).

import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { RolePermissionsSection } from "../../components/admin/RolePermissionsSection";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";

export function RolePermissionsPage() {
  const { t } = useTranslation();
  const readOnly = !can(useAuthStore((s) => s.user), "app_settings");
  return (
    <PageShell
      helpScreen="admin-roles" breadcrumb={[{ label: t("rolePermissions.title") }]} title={t("rolePermissions.title")}>
      <PageCard>
        <RolePermissionsSection readOnly={readOnly} />
      </PageCard>
    </PageShell>
  );
}
