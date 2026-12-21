// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useRef, type ReactNode } from "react";
import { createBrowserRouter, Outlet, RouterProvider } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Direction } from "radix-ui";
import { LoginPage } from "./pages/auth/LoginPage";
import { StaffLoginPage } from "./pages/auth/StaffLoginPage";
import { RegisterPage } from "./pages/auth/RegisterPage";
import { ForgotPasswordPage } from "./pages/auth/ForgotPasswordPage";
import { ResetPasswordPage } from "./pages/auth/ResetPasswordPage";
import { VerifyEmailPage } from "./pages/auth/VerifyEmailPage";
import { ProtectedRoute } from "./components/ui/ProtectedRoute";
import { ProfileCompletionGuard } from "./components/auth/ProfileCompletionGuard";
import { NameRequiredGuard } from "./components/auth/NameRequiredGuard";
import { UniversityEmailGuard } from "./components/auth/UniversityEmailGuard";
import { RequirePermission } from "./components/ui/RequirePermission";
import { CoursesPage } from "./pages/admin/CoursesPage";
import { CourseDetailPage } from "./pages/admin/CourseDetailPage";
import { CourseSetupPage } from "./pages/admin/CourseSetupPage";
import { MySeriesPage } from "./pages/courses/MySeriesPage";
import { ChooseSeriesPage } from "./pages/courses/ChooseSeriesPage";
import { SeriesTitlesPage } from "./pages/courses/SeriesTitlesPage";
import { SupervisorPlacesPage } from "./pages/courses/SupervisorPlacesPage";
import { AttendanceOpenPage } from "./pages/attendance/AttendanceOpenPage";
import { ChangeRequestsPage } from "./pages/changeRequests/ChangeRequestsPage";
import { MyChangeRequestsPage } from "./pages/changeRequests/MyChangeRequestsPage";
import { AttendanceSheetPage } from "./pages/sessions/AttendanceSheetPage";
import { NotificationsPage } from "./pages/inbox/NotificationsPage";
import { AppLayout } from "./components/layout/AppLayout";
import { SupportButton } from "./components/support/SupportButton";
import { HelpVideoPlayerHost } from "./components/help/HelpVideoPlayer";
import { ConsentBanner } from "./components/consent/ConsentBanner";
import { trackRouter } from "./lib/analytics";
import { HelpVideosPage } from "./pages/help/HelpVideosPage";
import { HelpVideosAdminPage } from "./pages/admin/HelpVideosAdminPage";
import { HomePage } from "./pages/HomePage";
import { UsersPage } from "./pages/users/UsersPage";
import { InstanceInvitesPage } from "./pages/admin/InstanceInvitesPage";
import { AdminDashboardPage } from "./pages/admin/AdminDashboardPage";
import { AdminFunnelPage } from "./pages/admin/AdminFunnelPage";
import { AdminSettingsPage } from "./pages/admin/AdminSettingsPage";
import { RolePermissionsPage } from "./pages/admin/RolePermissionsPage";
import { AuditLogPage } from "./pages/admin/AuditLogPage";
import { SupervisionBoardPage } from "./pages/admin/SupervisionBoardPage";
import { SupervisedTeachersPage } from "./pages/supervision/SupervisedTeachersPage";
import { TeacherDetailPage } from "./pages/supervision/TeacherDetailPage";
import { SeriesOverviewPage } from "./pages/supervision/SeriesOverviewPage";
import { UserDetailPage } from "./pages/users/UserDetailPage";
import { RoomsPage } from "./pages/rooms/RoomsPage";
import { ArchivedRoomsPage } from "./pages/rooms/ArchivedRoomsPage";
import { RoomDetailPage } from "./pages/rooms/RoomDetailPage";
import { CreateHalaqaPage } from "./pages/rooms/CreateHalaqaPage";
import { HalaqaSetupPage } from "./pages/rooms/HalaqaSetupPage";
import { CalendarPage } from "./pages/sessions/CalendarPage";
import { SessionDetailPage } from "./pages/sessions/SessionDetailPage";
import { StudentRecitationPage } from "./pages/sessions/StudentRecitationPage";
import { LiveSessionPage } from "./pages/sessions/LiveSessionPage";
import { LiveSessionsPage } from "./pages/sessions/LiveSessionsPage";
import { DemoSessionPage } from "./pages/demo/DemoSessionPage";
import { RecitationsPage } from "./pages/recitations/RecitationsPage";
import { StudentProgressPage } from "./pages/recitations/StudentProgressPage";
import { ProfilePage } from "./pages/profile/ProfilePage";
import { ProfileCompletePage } from "./pages/profile/ProfileCompletePage";
import { ProfileNamePage } from "./pages/profile/ProfileNamePage";
import { UniversityEmailPage } from "./pages/profile/UniversityEmailPage";
import { ShareAcceptPage } from "./pages/share/ShareAcceptPage";
import { JoinLinkPage } from "./pages/join/JoinLinkPage";
import { MushafPage } from "./pages/mushaf/MushafPage";
import { MushafStart } from "./pages/mushaf/MushafStart";
import { VerifyCertificatePage } from "./pages/certificates/VerifyCertificatePage";
import { CertificatesPage } from "./pages/certificates/CertificatesPage";
import { IssueCertificatesPage } from "./pages/certificates/IssueCertificatesPage";
import { AdminCertificatesPage } from "./pages/admin/certificates/AdminCertificatesPage";
import { TemplateBuilderPage } from "./pages/admin/certificates/TemplateBuilderPage";
import {
  NotificationSettingsEntry,
  NotificationSettingsPage,
} from "./pages/settings/NotificationSettingsPage";
import { useAuthStore } from "./stores/authStore";
import { useSyncDetectedTimezone } from "./hooks/useSyncDetectedTimezone";
import { TooltipProvider } from "@/components/ui/tooltip";
import { ErrorBoundary } from "./components/ui/ErrorBoundary";
import { QueryClientProvider } from "@tanstack/react-query";
import { ReactQueryDevtools } from "@tanstack/react-query-devtools";
import { queryClient } from "./lib/queryClient";
import { LiveSessionsProvider } from "./contexts/LiveSessionsContext";
import { setFontLoadFailureHandler } from "./lib/mushafFontLoader";

/** Radix `useDirection()` defaults to LTR unless this provider is set; it does not read `document.dir`. */
function RadixDirectionProvider({ children }: { children: ReactNode }) {
  const { i18n } = useTranslation();
  const base = (i18n.language || "ar").split("-")[0] ?? "ar";
  const dir = base === "ar" ? "rtl" : "ltr";
  return <Direction.Provider dir={dir}>{children}</Direction.Provider>;
}

function AppRootLayout() {
  return (
    <div className="flex min-h-[100dvh] w-full min-w-0 flex-1 flex-col">
      <Outlet />
      {/* AF-026: floating support button (hidden in live rooms and while no contact is set). */}
      <SupportButton />
      {/* AF-042: the help video player, one for the whole app (opens over any page, tab or dialog). */}
      <HelpVideoPlayerHost />
      {/* AF-058: analytics consent banner (hidden in live rooms; only on afifa.om). */}
      <ConsentBanner />
    </div>
  );
}

const router = createBrowserRouter([
  {
    element: <AppRootLayout />,
    children: [
  { path: "/login", element: <LoginPage /> },
  { path: "/staff-login", element: <StaffLoginPage /> },
  { path: "/register", element: <RegisterPage /> },
  { path: "/forgot-password", element: <ForgotPasswordPage /> },
  { path: "/reset-password/:token", element: <ResetPasswordPage /> },
  { path: "/reset-password", element: <ResetPasswordPage /> },
  { path: "/verify-email/:token", element: <VerifyEmailPage /> },
  { path: "/verify-email", element: <VerifyEmailPage /> },
  // AF-018: public certificate verification, no sign-in and no app chrome.
  { path: "/c", element: <VerifyCertificatePage /> },
  { path: "/c/:serial", element: <VerifyCertificatePage /> },
  {
    // AF-017: four-part name step, before everything else (no deferral).
    path: "/profile/name",
    element: (
      <ProtectedRoute>
        <ProfileNamePage />
      </ProtectedRoute>
    ),
  },
  {
    path: "/profile/complete",
    element: (
      <ProtectedRoute>
        <NameRequiredGuard>
          <ProfileCompletePage />
        </NameRequiredGuard>
      </ProtectedRoute>
    ),
  },
  {
    // AF-024: the university e-mail step, after the name and profile steps (no deferral).
    path: "/profile/university-email",
    element: (
      <ProtectedRoute>
        <NameRequiredGuard>
          <ProfileCompletionGuard>
            <UniversityEmailPage />
          </ProfileCompletionGuard>
        </NameRequiredGuard>
      </ProtectedRoute>
    ),
  },
  {
    // AF-013: works signed in (app layout) or from an email link with ?token= (no sign-in).
    path: "/settings/notifications",
    element: <NotificationSettingsEntry />,
    children: [{ index: true, element: <NotificationSettingsPage /> }],
  },
  {
    path: "/share/:token",
    element: (
      <ProtectedRoute>
        <NameRequiredGuard>
          <ProfileCompletionGuard>
            <UniversityEmailGuard>
              <ShareAcceptPage />
            </UniversityEmailGuard>
          </ProfileCompletionGuard>
        </NameRequiredGuard>
      </ProtectedRoute>
    ),
  },
  {
    // AF-030: the series join link. Outside the app layout; sign-in and the
    // three profile steps first, then back here (`?next=`).
    path: "/j/:code",
    element: (
      <ProtectedRoute>
        <NameRequiredGuard>
          <ProfileCompletionGuard>
            <UniversityEmailGuard>
              <JoinLinkPage />
            </UniversityEmailGuard>
          </ProfileCompletionGuard>
        </NameRequiredGuard>
      </ProtectedRoute>
    ),
  },
  {
    path: "/sessions/:id/live",
    element: (
      <ProtectedRoute>
        <NameRequiredGuard>
          <ProfileCompletionGuard>
            <UniversityEmailGuard>
              <LiveSessionPage />
            </UniversityEmailGuard>
          </ProfileCompletionGuard>
        </NameRequiredGuard>
      </ProtectedRoute>
    ),
  },
  {
    path: "/demo",
    element: (
      <ProtectedRoute>
        <NameRequiredGuard>
          <ProfileCompletionGuard>
            <UniversityEmailGuard>
              <DemoSessionPage />
            </UniversityEmailGuard>
          </ProfileCompletionGuard>
        </NameRequiredGuard>
      </ProtectedRoute>
    ),
  },
  {
    path: "/",
    element: (
      <ProtectedRoute>
        <NameRequiredGuard>
          <ProfileCompletionGuard>
            <UniversityEmailGuard>
              <AppLayout />
            </UniversityEmailGuard>
          </ProfileCompletionGuard>
        </NameRequiredGuard>
      </ProtectedRoute>
    ),
    children: [
      { index: true, element: <HomePage /> },
      {
        path: "users",
        element: (
          <RequirePermission need="users_manage">
            <UsersPage />
          </RequirePermission>
        ),
      },
      {
        path: "admin/dashboard",
        element: (
          <RequirePermission need="admin_dashboard">
            <AdminDashboardPage />
          </RequirePermission>
        ),
      },
      {
        path: "admin/funnel",
        element: (
          <RequirePermission need="admin_dashboard">
            <AdminFunnelPage />
          </RequirePermission>
        ),
      },
      // AF-031: platform staff open both pages; the platform switches, the
      // recordings usage and the role switches stay with the super admin
      // (`app_settings`, checked inside the pages).
      {
        path: "admin/settings",
        element: (
          <RequirePermission need="operations_settings">
            <AdminSettingsPage />
          </RequirePermission>
        ),
      },
      {
        path: "admin/roles",
        element: (
          <RequirePermission need="users_manage">
            <RolePermissionsPage />
          </RequirePermission>
        ),
      },
      {
        path: "admin/audit",
        element: (
          <RequirePermission need="users_manage">
            <AuditLogPage />
          </RequirePermission>
        ),
      },
      {
        path: "admin/supervision",
        element: (
          <RequirePermission need="users_manage">
            <SupervisionBoardPage />
          </RequirePermission>
        ),
      },
      {
        // AF-018: templates and every issued certificate.
        path: "admin/certificates",
        element: (
          <RequirePermission need="certificate_templates">
            <AdminCertificatesPage />
          </RequirePermission>
        ),
      },
      {
        path: "admin/certificates/templates/:id",
        element: (
          <RequirePermission need="certificate_templates">
            <TemplateBuilderPage />
          </RequirePermission>
        ),
      },
      {
        path: "supervision/teachers",
        element: (
          <RequirePermission need="supervision_view">
            <SupervisedTeachersPage />
          </RequirePermission>
        ),
      },
      {
        path: "supervision/teachers/:id",
        element: (
          <RequirePermission need="supervision_view">
            <TeacherDetailPage />
          </RequirePermission>
        ),
      },
      {
        // AF-046 (1.7): «حلقات الأميرات».
        path: "supervision/series",
        element: (
          <RequirePermission need="supervision_view">
            <SeriesOverviewPage />
          </RequirePermission>
        ),
      },
      // AF-024 phase B: المقررات (admin), «أضيفي حلقاتك», titles, places.
      {
        path: "admin/courses",
        element: (
          <RequirePermission need="courses_manage">
            <CoursesPage />
          </RequirePermission>
        ),
      },
      // AF-049 (WZ1): the set-up wizard «إعداد مقرر العام».
      {
        path: "admin/courses/setup",
        element: (
          <RequirePermission need="courses_manage">
            <CourseSetupPage />
          </RequirePermission>
        ),
      },
      {
        path: "admin/courses/:id",
        element: (
          <RequirePermission need="courses_manage">
            <CourseDetailPage />
          </RequirePermission>
        ),
      },
      // AF-024 phase C: «اختاري حلقتك» (students).
      {
        path: "choose-series",
        element: (
          <RequirePermission need="room_join">
            <ChooseSeriesPage />
          </RequirePermission>
        ),
      },
      {
        path: "my-series",
        element: (
          <RequirePermission need="series_manage">
            <MySeriesPage />
          </RequirePermission>
        ),
      },
      {
        path: "series/:id/titles",
        element: (
          <RequirePermission need="series_manage">
            <SeriesTitlesPage />
          </RequirePermission>
        ),
      },
      {
        path: "supervision/places",
        element: (
          <RequirePermission need="places_manage">
            <SupervisorPlacesPage />
          </RequirePermission>
        ),
      },
      // AF-024 phase D: attendance (the server decides who sees which sheet),
      // «حضور لم يؤخذ» and the in-app list.
      {
        path: "attendance/open",
        element: (
          <RequirePermission need="supervision_view">
            <AttendanceOpenPage />
          </RequirePermission>
        ),
      },
      { path: "notifications", element: <NotificationsPage /> },
      // AF-042: «فيديوهات الشرح» for everyone signed in (the server filters by role),
      // and its catalogue for whoever opens the settings.
      { path: "help", element: <HelpVideosPage /> },
      {
        path: "admin/help-videos",
        element: (
          <RequirePermission need="operations_settings">
            <HelpVideosAdminPage />
          </RequirePermission>
        ),
      },
      // AF-024 phase E: change requests — the deciders' list and hers.
      {
        path: "change-requests",
        element: (
          <RequirePermission need="change_request_decide">
            <ChangeRequestsPage />
          </RequirePermission>
        ),
      },
      {
        path: "my-change-requests",
        element: (
          <RequirePermission need="change_request_create">
            <MyChangeRequestsPage />
          </RequirePermission>
        ),
      },
      {
        path: "admin/invites",
        element: (
          <RequirePermission need="instance_links">
            <InstanceInvitesPage />
          </RequirePermission>
        ),
      },
      {
        path: "users/:id",
        element: (
          <RequirePermission need="users_manage">
            <UserDetailPage />
          </RequirePermission>
        ),
      },
      { path: "rooms", element: <RoomsPage /> },
      { path: "rooms/new", element: <CreateHalaqaPage /> },
      { path: "rooms/:id/setup", element: <HalaqaSetupPage /> },
      {
        path: "rooms/archived",
        element: (
          <RequirePermission need="scope_all">
            <ArchivedRoomsPage />
          </RequirePermission>
        ),
      },
      { path: "rooms/:id", element: <RoomDetailPage /> },
      { path: "calendar", element: <CalendarPage /> },
      { path: "sessions/:id", element: <SessionDetailPage /> },
      { path: "sessions/:id/attendance", element: <AttendanceSheetPage /> },
      {
        path: "sessions/:sessionId/students/:studentId",
        element: <StudentRecitationPage />,
      },
      { path: "recitations", element: <RecitationsPage /> },
      // AF-018: «شهاداتي» for everyone signed in (staff also see «ما أصدرتُه»).
      { path: "certificates", element: <CertificatesPage /> },
      {
        path: "certificates/issue",
        element: (
          <RequirePermission need="certificates_issue">
            <IssueCertificatesPage />
          </RequirePermission>
        ),
      },
      { path: "live", element: <LiveSessionsPage /> },
      { path: "profile", element: <ProfilePage /> },
      { path: "students/:id/progress", element: <StudentProgressPage /> },
      // AF-049 ST5: the student opens on her مقرر's سورة; everyone else on page 1.
      { path: "mushaf", element: <MushafStart /> },
      { path: "mushaf/:page", element: <MushafPage /> },
    ],
  },
    ],
  },
]);

// AF-058: one page view per route change, with the route template only (no ids, no query).
trackRouter(router);

function RouterWithAuth() {
  const loadUser = useAuthStore((s) => s.loadUser);
  const { t } = useTranslation();
  const fontFailureAlerted = useRef(false);

  useEffect(() => {
    void loadUser();
  }, [loadUser]);

  useSyncDetectedTimezone();

  useEffect(() => {
    setFontLoadFailureHandler(() => {
      if (fontFailureAlerted.current) return;
      fontFailureAlerted.current = true;
      alert(t("mushaf.fontLoadFailed"));
    });
    return () => setFontLoadFailureHandler(null);
  }, [t]);

  return <RouterProvider router={router} />;
}

export default function App() {
  return (
    <RadixDirectionProvider>
      <QueryClientProvider client={queryClient}>
        <TooltipProvider delayDuration={300} skipDelayDuration={200}>
          <ErrorBoundary scope="app">
            <LiveSessionsProvider>
              <RouterWithAuth />
            </LiveSessionsProvider>
          </ErrorBoundary>
        </TooltipProvider>
        {import.meta.env.DEV ? (
          <ReactQueryDevtools client={queryClient} initialIsOpen={false} />
        ) : null}
      </QueryClientProvider>
    </RadixDirectionProvider>
  );
}
