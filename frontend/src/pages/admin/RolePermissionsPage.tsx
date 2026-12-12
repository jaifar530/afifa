// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «صلاحيات الأدوار» (`/admin/roles`, admins only).

import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { RolePermissionsSection } from "../../components/admin/RolePermissionsSection";

export function RolePermissionsPage() {
  const { t } = useTranslation();
  return (
    <PageShell breadcrumb={[{ label: t("rolePermissions.title") }]} title={t("rolePermissions.title")}>
      <PageCard>
        <RolePermissionsSection />
      </PageCard>
    </PageShell>
  );
}
