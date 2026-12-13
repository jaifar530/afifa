// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: a مقرر's derived state (study 4.2).

import { useTranslation } from "react-i18next";
import { Badge } from "../ui/Badge";
import type { CourseState } from "../../data/courses";

const CLASSES: Record<CourseState, string> = {
  draft: "border-gray-200 bg-gray-50 text-[#6B7280]",
  preparing: "border-blue-200 bg-blue-50 text-blue-900",
  registration: "border-amber-200 bg-amber-50 text-amber-900",
  running: "border-[#1B5E20]/30 bg-[#E8F5E9] text-[#1B5E20]",
  finished: "border-gray-200 bg-gray-100 text-[#374151]",
  archived: "border-gray-200 bg-gray-50 text-[#6B7280]",
};

export function CourseStateBadge({ state }: { state: CourseState }) {
  const { t } = useTranslation();
  return (
    <Badge variant="outline" className={CLASSES[state]}>
      {t(`courses.states.${state}`)}
    </Badge>
  );
}
