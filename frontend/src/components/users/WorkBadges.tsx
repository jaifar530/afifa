// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-065 phase 2: beside a user's one role, the work she also does: «تدرّس»
// (she is the teacher of an active group) and «تشرف على أميرات» (أميرات are
// assigned to her). Left out where the role itself says it.

import { useTranslation } from "react-i18next";
import type { UserPublic } from "../../types";
import { Badge } from "../ui/Badge";

export function WorkBadges({ user }: { user: Pick<UserPublic, "role" | "teaches" | "supervises"> }) {
  const { t } = useTranslation();
  return (
    <>
      {user.teaches && user.role !== "teacher" ? (
        <Badge variant="outline" data-testid="badge-teaches">
          {t("users.work.teaches")}
        </Badge>
      ) : null}
      {user.supervises && user.role !== "supervisor" ? (
        <Badge variant="outline" data-testid="badge-supervises">
          {t("users.work.supervises")}
        </Badge>
      ) : null}
    </>
  );
}
