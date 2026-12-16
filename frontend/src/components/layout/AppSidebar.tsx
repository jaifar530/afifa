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
import { can, showsMyCertificates, type Permission } from "../../lib/permissions";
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
  to: string;
  end?: boolean;
  label: string;
  icon: ComponentType<{ className?: string }>;
  active: boolean;
  /** AF-018: a count shown after the label (unseen certificates). */
  badge?: number;
  badgeLabel?: string;
};

function NavMenuItems({
  items,
  onNavigate,
}: {
  items: NavItem[];
  onNavigate: () => void;
}) {
  return (
    <SidebarMenu>
      {items.map((item) => (
        <SidebarMenuItem key={item.to}>
          <SidebarMenuButton
            asChild
            isActive={item.active}
            tooltip={item.label}
            className={cn(
              item.active &&
                "bg-primary/25 font-semibold text-primary data-[active=true]:bg-primary/25 data-[active=true]:text-primary",
            )}
          >
            <NavLink to={item.to} end={item.end} onClick={onNavigate}>
              <item.icon className="opacity-80" aria-hidden />
              <span>{item.label}</span>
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
}: {
  side: "left" | "right";
  dir?: "ltr" | "rtl";
  user: User | null;
  showPendingDot: boolean;
  onLogout: () => void;
  /** AF-018: certificates issued to her that she has not opened yet. */
  certificatesUnseen?: number;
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
  // reaches the same pages from «الإشراف».
  const myTeachersItem: NavItem[] =
    user?.role === "supervisor" && can(user, "supervision_view")
      ? [
          {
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
      ? [{ to: "/choose-series", label: t("courses.nav.choose"), icon: ListChecks, active: navActive.chooseSeries }]
      : []),
    ...(user && can(user, "series_manage") && !can(user, "courses_manage")
      ? [{ to: "/my-series", label: t("courses.nav.mySeries"), icon: CalendarPlus, active: navActive.mySeries }]
      : []),
    // AF-031: whoever opens «الإعدادات» (`operations_settings`) has the places there.
    ...(user && can(user, "places_manage") && !can(user, "operations_settings")
      ? [{ to: "/supervision/places", label: t("courses.nav.places"), icon: MapPin, active: navActive.places }]
      : []),
  ];

  // AF-024 phase D (D35): «حضور لم يؤخذ» for a مشرفة and the admin.
  // AF-046 (1.7): «حلقات الأميرات» before it, for مشرفة الأميرات, مشرفة
  // المنصة and the admin (the three roles with `supervision_view`).
  const attendanceItems: NavItem[] =
    user && can(user, "supervision_view")
      ? [
          {
            to: "/supervision/series",
            label: t("courses.overview.nav"),
            icon: ListChecks,
            active: location.pathname.startsWith("/supervision/series"),
          },
          {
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
            to: "/my-change-requests",
            label: t("changeRequests.nav.mine"),
            icon: CalendarClock,
            active: navActive.myChangeRequests,
          },
        ]
      : []),
  ];

  const teachingItems: NavItem[] = [
    { to: "/", end: true, label: t("nav.home"), icon: Home, active: navActive.home },
    ...myTeachersItem,
    ...attendanceItems,
    ...courseItems,
    ...changeRequestItems,
    {
      to: "/calendar",
      label: t("nav.sessions"),
      icon: Calendar,
      active: navActive.sessions,
    },
    { to: "/rooms", label: t("nav.rooms"), icon: DoorOpen, active: navActive.rooms },
    {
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
    { to: "/help", label: t("help.nav"), icon: CirclePlay, active: navActive.help },
  ];

  // AF-019: each admin link shows with the permission its page needs (App.tsx).
  const adminItems: NavItem[] = (
    [
      {
        need: "users_manage",
        item: { to: "/users", label: t("nav.users"), icon: Users, active: navActive.users },
      },
      {
        need: "courses_manage",
        item: { to: "/admin/courses", label: t("courses.nav.courses"), icon: GraduationCap, active: navActive.courses },
      },
      {
        need: "users_manage",
        item: {
          to: "/admin/supervision",
          label: t("nav.supervision"),
          icon: Network,
          active: navActive.supervision,
        },
      },
      {
        need: "certificate_templates",
        item: {
          to: "/admin/certificates",
          label: t("nav.certificates"),
          icon: Award,
          active: navActive.certificatesAdmin || navActive.certificates,
        },
      },
      {
        need: "admin_dashboard",
        item: {
          to: "/admin/dashboard",
          label: t("admin.dashboard.nav"),
          icon: BarChart3,
          active: navActive.analytics,
        },
      },
      {
        need: "admin_dashboard",
        item: {
          to: "/admin/funnel",
          label: t("adminFunnel.nav"),
          icon: Filter,
          active: navActive.funnel,
        },
      },
      {
        need: "instance_links",
        item: {
          to: "/admin/invites",
          label: t("nav.instanceInvites"),
          icon: Link2,
          active: navActive.invites,
        },
      },
      {
        need: "operations_settings",
        item: {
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
          to: "/admin/roles",
          label: t("rolePermissions.nav"),
          icon: ShieldCheck,
          active: navActive.roles,
        },
      },
      {
        need: "users_manage",
        item: {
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
            <NavMenuItems items={teachingItems} onNavigate={closeMobile} />
          </SidebarGroupContent>
        </SidebarGroup>

        {adminItems.length > 0 ? (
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
              <NavMenuItems items={adminItems} onNavigate={closeMobile} />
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
