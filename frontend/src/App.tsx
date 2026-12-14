// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useRef, type ReactNode } from "react";
import { createBrowserRouter, Navigate, Outlet, RouterProvider } from "react-router-dom";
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
import { AdminRoute } from "./components/ui/AdminRoute";
import { AppLayout } from "./components/layout/AppLayout";
import { SupportButton } from "./components/support/SupportButton";
import { HomePage } from "./pages/HomePage";
import { UsersPage } from "./pages/users/UsersPage";
import { InstanceInvitesPage } from "./pages/admin/InstanceInvitesPage";
import { AdminDashboardPage } from "./pages/admin/AdminDashboardPage";
import { AdminFunnelPage } from "./pages/admin/AdminFunnelPage";
import { AdminSettingsPage } from "./pages/admin/AdminSettingsPage";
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
import { ShareAcceptPage } from "./pages/share/ShareAcceptPage";
import { MushafPage } from "./pages/mushaf/MushafPage";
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
            <ShareAcceptPage />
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
            <LiveSessionPage />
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
            <DemoSessionPage />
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
            <AppLayout />
          </ProfileCompletionGuard>
        </NameRequiredGuard>
      </ProtectedRoute>
    ),
    children: [
      { index: true, element: <HomePage /> },
      {
        path: "users",
        element: (
          <AdminRoute>
            <UsersPage />
          </AdminRoute>
        ),
      },
      {
        path: "admin/dashboard",
        element: (
          <AdminRoute>
            <AdminDashboardPage />
          </AdminRoute>
        ),
      },
      {
        path: "admin/funnel",
        element: (
          <AdminRoute>
            <AdminFunnelPage />
          </AdminRoute>
        ),
      },
      {
        path: "admin/settings",
        element: (
          <AdminRoute>
            <AdminSettingsPage />
          </AdminRoute>
        ),
      },
      {
        path: "admin/invites",
        element: (
          <AdminRoute>
            <InstanceInvitesPage />
          </AdminRoute>
        ),
      },
      {
        path: "users/:id",
        element: (
          <AdminRoute>
            <UserDetailPage />
          </AdminRoute>
        ),
      },
      { path: "rooms", element: <RoomsPage /> },
      { path: "rooms/new", element: <CreateHalaqaPage /> },
      { path: "rooms/:id/setup", element: <HalaqaSetupPage /> },
      {
        path: "rooms/archived",
        element: (
          <AdminRoute>
            <ArchivedRoomsPage />
          </AdminRoute>
        ),
      },
      { path: "rooms/:id", element: <RoomDetailPage /> },
      { path: "calendar", element: <CalendarPage /> },
      { path: "sessions/:id", element: <SessionDetailPage /> },
      {
        path: "sessions/:sessionId/students/:studentId",
        element: <StudentRecitationPage />,
      },
      { path: "recitations", element: <RecitationsPage /> },
      { path: "live", element: <LiveSessionsPage /> },
      { path: "profile", element: <ProfilePage /> },
      { path: "students/:id/progress", element: <StudentProgressPage /> },
      { path: "mushaf", element: <Navigate to="/mushaf/1" replace /> },
      { path: "mushaf/:page", element: <MushafPage /> },
    ],
  },
    ],
  },
]);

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
