// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useMemo, type ComponentType } from "react";
import { NavLink, useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  Award,
  BarChart3,
  BookOpen,
  Calendar,
  ClipboardCheck,
  DoorOpen,
  Filter,
  Home,
  Link2,
  MapPin,
  Network,
  ScrollText,
  Settings,
  ShieldCheck,
  UserRoundSearch,
  Users,
  CalendarPlus,
  CalendarClock,
  GraduationCap,
  ListChecks,
  CirclePlay,
  Clapperboard,
} from "lucide-react";
import { cn } from "@/lib/utils";
import { myTeachersHref, staffAssignedTeachers } from "../../lib/workAreas";
import { can, showsMyCertificates, type Permission } from "../../lib/permissions";
import { menuState, type MenuEntryId } from "../../lib/menuGuidance";
import type { GuidanceFacts } from "../../data/guidance";
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
  useSidebar,
} from "../ui/sidebar";
import { ProfileMenu } from "./ProfileMenu";
import type { User } from "../../types";

type NavItem = {
  /** AF-050: the entry's id for `menuState`. */
  id: MenuEntryId;
  to: string;
  end?: boolean;
  label: string;
  icon: ComponentType<{ className?: string }>;
  active: boolean;
  /** AF-018: a count shown after the label (unseen certificates). */
  badge?: number;
  badgeLabel?: string;
  /** AF-050: set when the page is still empty for her (greyed, with this reason). */
  reason?: string;
};

/** AF-050: greyed entries keep at least 4.5:1 on the sidebar and on hover (build notes). */
const MUTED_TEXT = "text-[#5B6472]";

function NavMenuItems({
  items,
  onNavigate,
}: {
  items: NavItem[];
  onNavigate: () => void;
}) {
  const { t } = useTranslation();
  return (
    <SidebarMenu>
      {items.map((item) => (
        <SidebarMenuItem key={item.to}>
          <SidebarMenuButton
            asChild
            isActive={item.active}
            tooltip={item.reason ? `${item.label} — ${item.reason}` : item.label}
            className={cn(
              // AF-050: a greyed entry grows to two lines (label, then its reason).
              item.reason && "h-auto min-h-8 py-1",
              item.reason && !item.active && MUTED_TEXT,
              item.active &&
                "bg-primary/25 font-semibold text-primary data-[active=true]:bg-primary/25 data-[active=true]:text-primary",
            )}
          >
            <NavLink
              to={item.to}
              end={item.end}
              onClick={onNavigate}
              data-nav-state={item.reason ? "empty" : undefined}
              data-nav-id={item.id}
            >
              <item.icon className={item.reason ? "opacity-60" : "opacity-80"} aria-hidden />
              {item.reason ? (
                <span className="flex min-w-0 flex-col text-start leading-tight">
                  <span className="truncate">{item.label}</span>
                  <span className="sr-only">{t("guidance.menu.separator")}</span>
                  <span className="truncate text-xs font-normal group-data-[collapsible=icon]:hidden">
                    {item.reason}
                  </span>
                </span>
              ) : (
                <span>{item.label}</span>
              )}
              {item.badge ? (
                <span
                  className="ms-auto inline-flex min-w-5 items-center justify-center rounded-full bg-[var(--color-gold)] px-1.5 text-xs font-bold text-[#1A1A1A] group-data-[collapsible=icon]:hidden"
                  aria-label={item.badgeLabel}
                  data-testid={`nav-badge-${item.to}`}
                >
                  {item.badge}
                </span>
              ) : null}
            </NavLink>
          </SidebarMenuButton>
        </SidebarMenuItem>
      ))}
    </SidebarMenu>
  );
}

export function AppSidebar({
  side,
  dir,
  user,
  showPendingDot,
  onLogout,
  certificatesUnseen = 0,
  guidance = null,
}: {
  side: "left" | "right";
  dir?: "ltr" | "rtl";
  user: User | null;
  showPendingDot: boolean;
  onLogout: () => void;
  /** AF-018: certificates issued to her that she has not opened yet. */
  certificatesUnseen?: number;
  /** AF-050: the facts of `GET /api/me/guidance`; none means today's menu. */
  guidance?: GuidanceFacts | null;
}) {
  const { t, i18n } = useTranslation();
  const location = useLocation();
  const { isMobile, setOpenMobile, state } = useSidebar();
  const localeBase = (i18n.language || "ar").split("-")[0] ?? "ar";
  const logoSrc = localeBase === "ar" ? "/logo-ar.svg" : "/logo.svg";
  const collapsed = state === "collapsed" && !isMobile;
  const markSrc = collapsed ? "/logo-icon.svg" : logoSrc;

  const navActive = useMemo(() => {
    const p = location.pathname;
    return {
      home: p === "/" || p === "",
      users: p.startsWith("/users"),
      analytics: p.startsWith("/admin/dashboard"),
      funnel: p.startsWith("/admin/funnel"),
      invites: p.startsWith("/admin/invites"),
      settings: p.startsWith("/admin/settings"),
      roles: p.startsWith("/admin/roles"),
      audit: p.startsWith("/admin/audit"),
      supervision: p.startsWith("/admin/supervision"),
      myTeachers: p.startsWith("/supervision"),
      rooms: p.startsWith("/rooms"),
      sessions: p === "/calendar",
      recitations: p === "/recitations",
      certificatesAdmin: p.startsWith("/admin/certificates"),
      certificates: p === "/certificates" || p.startsWith("/certificates/"),
      courses: p.startsWith("/admin/courses"),
      mySeries: p.startsWith("/my-series") || p.startsWith("/series/"),
      chooseSeries: p.startsWith("/choose-series"),
      places: p.startsWith("/supervision/places"),
      attendanceOpen: p.startsWith("/attendance"),
      changeRequests: p.startsWith("/change-requests"),
      help: p === "/help",
      helpAdmin: p.startsWith("/admin/help-videos"),
      myChangeRequests: p.startsWith("/my-change-requests"),
    };
  }, [location.pathname]);

  // AF-019 phase 4: a supervisor gets «أميراتي» after the home link. The admin
  // reaches the same pages from «الإشراف». AF-065 phase 2: a مشرفة المنصة gets
  // it too once أميرات are assigned to her, narrowed to hers.
  const staffTeachers = staffAssignedTeachers(user, guidance) > 0;
  const myTeachersItem: NavItem[] = user && staffTeachers
    ? [
        {
          id: "myTeachers",
          to: myTeachersHref(user.id),
          label: t("nav.myTeachers"),
          icon: UserRoundSearch,
          active:
            location.pathname === "/supervision/teachers" &&
            new URLSearchParams(location.search).get("supervisor_id") === user.id,
        },
      ]
    : user?.role === "supervisor" && can(user, "supervision_view")
      ? [
          {
            id: "myTeachers",
            to: "/supervision/teachers",
            label: t("nav.myTeachers"),
            icon: UserRoundSearch,
            // AF-046: «حلقات الأميرات» lives under /supervision too.
            active: navActive.myTeachers && !location.pathname.startsWith("/supervision/series"),
          },
        ]
      : [];

  // AF-024: «أضيفي حلقاتك» for those who teach (not the admin, who adds
  // from «المقررات»); a supervisor's «الأماكن» for her أميرات' institutions.
  const courseItems: NavItem[] = [
    // AF-024 phase C: «اختاري حلقتك» for students.
    ...(user && can(user, "room_join")
      ? [{ id: "chooseSeries" as const, to: "/choose-series", label: t("courses.nav.choose"), icon: ListChecks, active: navActive.chooseSeries }]
      : []),
    ...(user && can(user, "series_manage") && !can(user, "courses_manage")
      ? [{ id: "mySeries" as const, to: "/my-series", label: t("courses.nav.mySeries"), icon: CalendarPlus, active: navActive.mySeries }]
      : []),
    // AF-031: whoever opens «الإعدادات» (`operations_settings`) has the places there.
    ...(user && can(user, "places_manage") && !can(user, "operations_settings")
      ? [{ id: "places" as const, to: "/supervision/places", label: t("courses.nav.places"), icon: MapPin, active: navActive.places }]
      : []),
  ];

  // AF-024 phase D (D35): «حضور لم يؤخذ» for a مشرفة and the admin.
  // AF-046 (1.7): «حلقات الأميرات» before it, for مشرفة الأميرات, مشرفة
  // المنصة and the admin (the three roles with `supervision_view`).
  const attendanceItems: NavItem[] =
    user && can(user, "supervision_view")
      ? [
          {
            id: "seriesOverview",
            to: "/supervision/series",
            label: t("courses.overview.nav"),
            icon: ListChecks,
            active: location.pathname.startsWith("/supervision/series"),
          },
          {
            id: "attendanceOpen",
            to: "/attendance/open",
            label: t("attendance.nav"),
            icon: ClipboardCheck,
            active: navActive.attendanceOpen,
          },
        ]
      : [];

  // AF-024 phase E: «طلبات التغيير» for those who decide (a مشرفة, the
  // admin) and «طلباتي» for those who ask (an أميرة, a مشرفة who teaches).
  const changeRequestItems: NavItem[] = [
    ...(user && can(user, "change_request_decide")
      ? [
          {
            id: "changeRequests" as const,
            to: "/change-requests",
            label: t("changeRequests.nav.decide"),
            icon: CalendarClock,
            active: navActive.changeRequests,
          },
        ]
      : []),
    ...(user && can(user, "change_request_create")
      ? [
          {
            id: "myChangeRequests" as const,
            to: "/my-change-requests",
            label: t("changeRequests.nav.mine"),
            icon: CalendarClock,
            active: navActive.myChangeRequests,
          },
        ]
      : []),
  ];

  const teachingItems: NavItem[] = [
    { id: "home", to: "/", end: true, label: t("nav.home"), icon: Home, active: navActive.home },
    ...myTeachersItem,
    ...attendanceItems,
    ...courseItems,
    ...changeRequestItems,
    {
      id: "calendar",
      to: "/calendar",
      label: t("nav.sessions"),
      icon: Calendar,
      active: navActive.sessions,
    },
    { id: "rooms", to: "/rooms", label: t("nav.rooms"), icon: DoorOpen, active: navActive.rooms },
    {
      id: "recitations",
      to: "/recitations",
      label: t("nav.recitations"),
      icon: BookOpen,
      active: navActive.recitations,
    },
    // AF-018: «شهاداتي» for everyone who does not manage templates; they get
    // «الشهادات» in the admin group instead. AF-047: and only for a student
    // or someone who issues (staff never receive certificates, so without
    // `certificates_issue` the page would be empty).
    ...(showsMyCertificates(user)
      ? [
          {
            id: "myCertificates",
            to: "/certificates",
            label: t("nav.myCertificates"),
            icon: Award,
            active: navActive.certificates,
            badge: certificatesUnseen > 0 ? certificatesUnseen : undefined,
            badgeLabel: t("nav.certificatesUnseen", { count: certificatesUnseen }),
          } satisfies NavItem,
        ]
      : []),
    // AF-042: «فيديوهات الشرح» for every signed-in role, below «شهاداتي».
    { id: "help", to: "/help", label: t("help.nav"), icon: CirclePlay, active: navActive.help },
  ];

  // AF-019: each admin link shows with the permission its page needs (App.tsx).
  const adminItems: NavItem[] = (
    [
      {
        need: "users_manage",
        item: { id: "users", to: "/users", label: t("nav.users"), icon: Users, active: navActive.users },
      },
      {
        need: "courses_manage",
        item: { id: "courses", to: "/admin/courses", label: t("courses.nav.courses"), icon: GraduationCap, active: navActive.courses },
      },
      {
        need: "users_manage",
        item: {
          id: "supervision",
          to: "/admin/supervision",
          label: t("nav.supervision"),
          icon: Network,
          active: navActive.supervision,
        },
      },
      {
        need: "certificate_templates",
        item: {
          id: "certificatesAdmin",
          to: "/admin/certificates",
          label: t("nav.certificates"),
          icon: Award,
          active: navActive.certificatesAdmin || navActive.certificates,
        },
      },
      {
        need: "admin_dashboard",
        item: {
          id: "analytics",
          to: "/admin/dashboard",
          label: t("admin.dashboard.nav"),
          icon: BarChart3,
          active: navActive.analytics,
        },
      },
      {
        need: "admin_dashboard",
        item: {
          id: "funnel",
          to: "/admin/funnel",
          label: t("adminFunnel.nav"),
          icon: Filter,
          active: navActive.funnel,
        },
      },
      {
        need: "instance_links",
        item: {
          id: "invites",
          to: "/admin/invites",
          label: t("nav.instanceInvites"),
          icon: Link2,
          active: navActive.invites,
        },
      },
      {
        need: "operations_settings",
        item: {
          id: "settings",
          to: "/admin/settings",
          label: t("adminSettings.nav"),
          icon: Settings,
          active: navActive.settings,
        },
      },
      {
        // AF-042: the help videos catalogue.
        need: "operations_settings",
        item: {
          id: "helpAdmin",
          to: "/admin/help-videos",
          label: t("help.admin.nav"),
          icon: Clapperboard,
          active: navActive.helpAdmin,
        },
      },
      {
        // AF-031: platform staff read the role switches; only the super admin changes them.
        need: "users_manage",
        item: {
          id: "roles",
          to: "/admin/roles",
          label: t("rolePermissions.nav"),
          icon: ShieldCheck,
          active: navActive.roles,
        },
      },
      {
        need: "users_manage",
        item: {
          id: "audit",
          to: "/admin/audit",
          label: t("auditLog.nav"),
          icon: ScrollText,
          active: navActive.audit,
        },
      },
    ] satisfies { need: Permission; item: NavItem }[]
  )
    .filter((entry) => can(user, entry.need))
    .map((entry) => entry.item);

  // AF-050 (plan 4.5): greyed while the page is empty for her; «فيديوهات الشرح»
  // hidden while the catalogue is empty. No facts: every entry as today.
  function guided(items: NavItem[]): NavItem[] {
    return items.flatMap((item) => {
      const st = menuState(item.id, user, guidance, item.badge);
      if (st.kind === "hidden") return [];
      if (st.kind === "muted") return [{ ...item, reason: t(st.reasonKey) }];
      return [item];
    });
  }
  const shownTeachingItems = guided(teachingItems);
  const shownAdminItems = guided(adminItems);

  function closeMobile() {
    if (isMobile) setOpenMobile(false);
  }

  return (
    <Sidebar side={side} dir={dir} collapsible="icon" variant="sidebar">
      <SidebarHeader className="flex h-20 shrink-0 flex-row items-center px-2 py-0 group-data-[collapsible=icon]:h-14 group-data-[collapsible=icon]:px-1">
        <NavLink
          to="/"
          end
          onClick={closeMobile}
          className="flex h-full min-w-0 flex-1 items-center justify-center gap-2 rounded-md px-2 outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring group-data-[collapsible=icon]:px-0"
          aria-label={t("common.appName")}
        >
          <img
            src={markSrc}
            alt=""
            decoding="async"
            className={cn(
              "object-contain object-start",
              collapsed ? "size-9" : "h-16 w-auto max-w-[min(100%,12rem)]",
            )}
          />
        </NavLink>
      </SidebarHeader>

      <SidebarContent>
        <SidebarGroup>
          <SidebarGroupContent>
            <NavMenuItems items={shownTeachingItems} onNavigate={closeMobile} />
          </SidebarGroupContent>
        </SidebarGroup>

        {shownAdminItems.length > 0 ? (
          <SidebarGroup className="border-t border-black/5 pt-0">
            <p
              className={cn(
                "px-3 pt-4 pb-1 text-xs uppercase tracking-wide text-[#6B7280]",
                "group-data-[collapsible=icon]:hidden",
              )}
            >
              {t("nav.groupAdmin")}
            </p>
            <SidebarGroupContent>
              <NavMenuItems items={shownAdminItems} onNavigate={closeMobile} />
            </SidebarGroupContent>
          </SidebarGroup>
        ) : null}
      </SidebarContent>

      <SidebarFooter className="border-t border-sidebar-border">
        <ProfileMenu user={user} showPendingDot={showPendingDot} onLogout={onLogout} />
      </SidebarFooter>

      <SidebarRail />
    </Sidebar>
  );
}
