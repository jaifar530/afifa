// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: «أخذ الحضور», the sheet of one حلقة on its own page (the
// link of the reminder e-mail, the banners and the in-app list).

import { useParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { AttendanceSheetPanel } from "../../components/attendance/AttendanceSheetPanel";

export function AttendanceSheetPage() {
  const { t } = useTranslation();
  const { id = "" } = useParams<{ id: string }>();
  return (
    <PageShell
      helpScreen="attendance-sheet"
      title={t("attendance.pageTitle")}
      breadcrumb={[
        { label: t("nav.home"), to: "/" },
        { label: t("attendance.sessionLink"), to: `/sessions/${id}` },
        { label: t("attendance.pageTitle") },
      ]}
    >
      <PageCard>
        <AttendanceSheetPanel sessionId={id} />
      </PageCard>
    </PageShell>
  );
}
