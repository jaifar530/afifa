// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 ST5 (C11): `/mushaf` with no page in the address. A student with a
// مقرر that has a سورة opens on its first page (her progress answer, the one
// her home already loads); anyone else, or a student without one, opens on
// page 1 as before. An address with a page (`/mushaf/:page`) never comes here.

import { Navigate } from "react-router-dom";
import { useStudentProgress } from "../../data/users";
import { focusOf, mushafStartHref } from "../../lib/courseFocus";
import { useAuthStore } from "../../stores/authStore";

export function MushafStart() {
  const user = useAuthStore((s) => s.user);
  const student = user?.role === "student";
  const progress = useStudentProgress(user?.id, student);
  if (!student) return <Navigate to="/mushaf/1" replace />;
  if (progress.isPending) {
    return (
      <div className="flex justify-center py-16" data-testid="mushaf-start-loading">
        <div className="h-10 w-10 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
      </div>
    );
  }
  // A failed request opens page 1, as before AF-049.
  return <Navigate to={mushafStartHref(focusOf(progress.data))} replace />;
}
