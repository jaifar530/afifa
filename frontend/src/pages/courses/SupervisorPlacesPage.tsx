// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: «الأماكن» for a supervisor (study D20): the places of the
// institutions of her أميرات, to add, rename, disable or delete.

import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PlacesCard } from "../../components/courses/PlacesCard";

export function SupervisorPlacesPage() {
  const { t } = useTranslation();
  return (
    <PageShell
      helpScreen="places" title={t("courses.nav.places")} description={t("courses.places.supervisorDescription")}>
      <PlacesCard />
    </PageShell>
  );
}
