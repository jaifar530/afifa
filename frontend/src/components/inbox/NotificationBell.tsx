// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: the bell in the header with the unread count; it leads to
// «الإشعارات» (`/notifications`).

import { NavLink } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Bell } from "lucide-react";
import { cn } from "@/lib/utils";
import { useInboxUnread } from "../../data/inbox";

export function NotificationBell({ className }: { className?: string }) {
  const { t } = useTranslation();
  const unread = useInboxUnread().data ?? 0;
  const shown = unread > 99 ? "99+" : String(unread);
  return (
    <NavLink
      to="/notifications"
      data-testid="notification-bell"
      aria-label={unread > 0 ? t("inbox.bellUnread", { count: unread }) : t("inbox.bell")}
      title={t("inbox.bell")}
      className={({ isActive }) =>
        cn(
          "relative inline-flex size-9 shrink-0 items-center justify-center rounded-lg text-[var(--color-text)] hover:bg-muted",
          isActive && "bg-muted",
          className,
        )
      }
    >
      <Bell className="size-5" aria-hidden />
      {unread > 0 ? (
        <span
          data-testid="notification-bell-count"
          className="absolute -top-0.5 -end-0.5 min-w-5 rounded-full bg-red-600 px-1 text-center text-[11px] font-semibold leading-5 text-white"
        >
          {shown}
        </span>
      ) : null}
    </NavLink>
  );
}
