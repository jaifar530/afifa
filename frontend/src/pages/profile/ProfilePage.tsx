// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { BellRing } from "lucide-react";
import { api, userFacingApiError } from "../../lib/api";
import { useUpdatePassword } from "../../data/users";
import { useAuthStore } from "../../stores/authStore";
import { can } from "../../lib/permissions";
import type { User } from "../../types";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { PageCard } from "../../components/layout/PageCard";
import { PageShell } from "../../components/layout/PageShell";
import {
  ProfileDetailsForm,
  useProfileDetailsState,
  useProfileDetailsValidation,
} from "../../components/profile/ProfileDetailsForm";
import { normalizeUserFromApi } from "../../lib/profileDetails";
import { TimezoneSelect } from "../../components/time/TimezoneSelect";
import { GoogleCalendarCard } from "../../components/google/GoogleCalendarCard";
import { detectBrowserTimezone } from "../../lib/sessionTime";
import { passwordSectionShown, usePublicConfig } from "../../lib/publicConfig";
import { emailManagedByGoogle } from "../../lib/accountEmail";
import { registerErrorCode } from "../../lib/registerErrors";
import { fullName, hasNameParts, namePartsFromUser, shortName } from "../../lib/personName";
import { NamePartsForm } from "../../components/profile/NamePartsForm";

export function ProfilePage() {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const setUser = useAuthStore((s) => s.setUser);
  const publicConfig = usePublicConfig();
  // Only roles that sign in with a password get a password section; everyone
  // else signs in with Google, and the backend refuses to set one for them.
  // AF-031: not for a super admin linked to Google (no password to change).
  const showPasswordSection = passwordSectionShown(publicConfig, user);
  // The e-mail of an account that signs in with Google comes from Google.
  const emailLocked = emailManagedByGoogle(user);
  // AF-017: with the four parts saved, the name is derived from them (read-only here).
  const nameFromParts = hasNameParts(user);

  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [timezone, setTimezone] = useState(() => user?.timezone ?? detectBrowserTimezone());
  const [showDetectedHint] = useState(() => user?.timezone == null);
  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [profileLoading, setProfileLoading] = useState(false);
  const [detailsLoading, setDetailsLoading] = useState(false);
  const [passwordLoading, setPasswordLoading] = useState(false);
  const [profileError, setProfileError] = useState<string | null>(null);
  const [detailsError, setDetailsError] = useState<string | null>(null);
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [profileSuccess, setProfileSuccess] = useState(false);
  const [detailsSuccess, setDetailsSuccess] = useState(false);
  const [passwordSuccess, setPasswordSuccess] = useState(false);
  const [detailsFieldErrors, setDetailsFieldErrors] = useState<Record<string, string>>({});

  const [detailsValues, setDetailsValues] = useProfileDetailsState(user);
  const { validate: validateDetails, payload: detailsPayload, ready: detailsReady } = useProfileDetailsValidation(
    user,
    detailsValues,
  );

  const updatePasswordMutation = useUpdatePassword(
    () => {
      setCurrentPassword("");
      setNewPassword("");
      setConfirmPassword("");
      setPasswordSuccess(true);
      window.setTimeout(() => setPasswordSuccess(false), 4000);
      if (user && !user.has_password) {
        setUser({ ...user, has_password: true });
      }
    },
    (message) => setPasswordError(message),
  );

  useEffect(() => {
    if (user) {
      setName(user.name);
      setEmail(user.email);
      setTimezone(user.timezone ?? detectBrowserTimezone());
    }
  }, [user]);

  async function handleProfile(e: React.FormEvent) {
    e.preventDefault();
    if (!user || profileLoading) return;
    setProfileError(null);
    setProfileSuccess(false);
    setProfileLoading(true);
    try {
      const { data } = await api.request<User>({
        method: "put",
        url: "auth/me",
        data: {
          name: nameFromParts ? user.name : name.trim(),
          email: emailLocked ? user.email : email.trim(),
          timezone,
        },
      });
      setUser(normalizeUserFromApi(data));
      setProfileSuccess(true);
      window.setTimeout(() => setProfileSuccess(false), 4000);
    } catch (err) {
      setProfileError(
        registerErrorCode(err) === "email_managed_by_google"
          ? t("profile.emailManagedByGoogle")
          : userFacingApiError(err),
      );
    } finally {
      setProfileLoading(false);
    }
  }

  async function handleDetails(e: React.FormEvent) {
    e.preventDefault();
    // AF-023: wait for the institutions list.
    if (!user || detailsLoading || !detailsReady) return;
    const nextErrors = validateDetails();
    setDetailsFieldErrors(nextErrors);
    if (Object.keys(nextErrors).length > 0) return;

    setDetailsError(null);
    setDetailsSuccess(false);
    setDetailsLoading(true);
    try {
      const { data } = await api.request<User>({
        method: "put",
        url: "profile",
        data: detailsPayload(),
      });
      setUser(normalizeUserFromApi(data));
      setDetailsSuccess(true);
      window.setTimeout(() => setDetailsSuccess(false), 4000);
    } catch (err) {
      setDetailsError(userFacingApiError(err, "profile.errRequired"));
    } finally {
      setDetailsLoading(false);
    }
  }

  function handlePassword(e: React.FormEvent) {
    e.preventDefault();
    if (!user || passwordLoading) return;
    setPasswordError(null);
    setPasswordSuccess(false);
    if (newPassword !== confirmPassword) {
      setPasswordError(t("profile.passwordMismatch"));
      return;
    }
    if (newPassword.length < 8) {
      setPasswordError(t("auth.passwordMin"));
      return;
    }
    if (user.has_password && !currentPassword) {
      setPasswordError(t("errors.wrong_password"));
      return;
    }
    setPasswordLoading(true);
    updatePasswordMutation
      .mutateAsync({
        ...(user.has_password ? { current_password: currentPassword } : {}),
        new_password: newPassword,
      })
      .catch(() => {})
      .finally(() => setPasswordLoading(false));
  }

  if (!user) {
    return null;
  }

  return (
    <PageShell
      helpScreen="profile"
      breadcrumb={[
        { label: t("nav.home"), to: "/" },
        { label: t("profile.title") },
      ]}
      title={t("profile.title")}
      description={t("profile.subtitle")}
      contentClassName="space-y-10"
    >
      <PageCard>
        <h2 className="mb-1 text-lg font-semibold text-[var(--color-text)]">{t("nameParts.profileSection")}</h2>
        <p className="mb-4 text-sm text-[var(--color-text-muted)]">
          {nameFromParts ? t("nameParts.profileHint") : t("nameParts.profileHintEmpty")}
        </p>
        {nameFromParts ? (
          <dl className="mb-4 grid grid-cols-1 gap-2 text-sm sm:grid-cols-2">
            <div>
              <dt className="text-xs text-[var(--color-text-muted)]">{t("nameParts.shortLabel")}</dt>
              <dd className="font-medium text-[var(--color-text)]">{shortName(user)}</dd>
            </div>
            <div>
              <dt className="text-xs text-[var(--color-text-muted)]">{t("nameParts.fullLabel")}</dt>
              <dd className="font-medium text-[var(--color-text)]">{fullName(user)}</dd>
            </div>
          </dl>
        ) : null}
        <NamePartsForm
          key={user.id}
          initialValues={namePartsFromUser(user)}
          submitLabel={t("nameParts.save")}
          successMessage={t("nameParts.saved")}
          onSaved={(saved) => setUser(saved)}
        />
      </PageCard>

      <PageCard>
        <h2 className="mb-4 text-lg font-semibold text-[var(--color-text)]">{t("profile.accountSection")}</h2>
        <form onSubmit={handleProfile} className="space-y-4">
          {nameFromParts ? (
            <div>
              <Input
                label={t("auth.name")}
                name="name"
                value={user.name}
                readOnly
                aria-describedby="profile-name-from-parts-note"
                className="cursor-default bg-[var(--color-bg)] text-[var(--color-text-muted)]"
              />
              <p id="profile-name-from-parts-note" className="mt-1 text-start text-xs text-[var(--color-text-muted)]">
                {t("nameParts.nameFromParts")}
              </p>
            </div>
          ) : (
            <Input
              label={t("auth.name")}
              name="name"
              value={name}
              onChange={(e) => setName(e.target.value)}
              autoComplete="name"
              required
            />
          )}
          <div>
            <Input
              label={t("auth.email")}
              name="email"
              type="email"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              autoComplete="email"
              readOnly={emailLocked}
              aria-describedby={emailLocked ? "profile-email-google-note" : undefined}
              className={emailLocked ? "cursor-default bg-[var(--color-bg)] text-[var(--color-text-muted)]" : ""}
              required
            />
            {emailLocked ? (
              <p id="profile-email-google-note" className="mt-1 text-start text-xs text-[var(--color-text-muted)]">
                {t("profile.emailManagedByGoogle")}
              </p>
            ) : null}
          </div>
          <TimezoneSelect
            value={timezone}
            onChange={setTimezone}
            showDetectedHint={showDetectedHint}
          />
          {profileError ? (
            <p className="text-sm text-red-600" role="alert">
              {profileError}
            </p>
          ) : null}
          {profileSuccess ? (
            <p className="text-sm text-[var(--color-primary)]" role="status">
              {t("profile.profileSaved")}
            </p>
          ) : null}
          <Button type="submit" variant="primary" disabled={profileLoading}>
            {profileLoading ? t("common.loading") : t("profile.saveProfile")}
          </Button>
        </form>
      </PageCard>

      <PageCard>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-start gap-3">
            <BellRing className="mt-1 h-5 w-5 shrink-0 text-[var(--color-primary)]" aria-hidden />
            <div>
              <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("notificationPrefs.title")}</h2>
              <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("notificationPrefs.profileHint")}</p>
            </div>
          </div>
          <Link
            to="/settings/notifications"
            className="inline-flex items-center rounded-lg border border-[var(--border)] px-4 py-2 text-sm font-medium text-[var(--color-primary)] hover:bg-[var(--color-primary-tint)]"
          >
            {t("notificationPrefs.manage")}
          </Link>
        </div>
      </PageCard>

      <PageCard>
        <h2 className="mb-4 text-lg font-semibold text-[var(--color-text)]">{t("profile.detailsSection")}</h2>
        <form onSubmit={(e) => void handleDetails(e)} className="space-y-4">
          <ProfileDetailsForm
            user={user}
            fieldErrors={detailsFieldErrors}
            values={detailsValues}
            onChange={setDetailsValues}
          />
          {detailsError ? (
            <p className="text-sm text-red-600" role="alert">
              {detailsError}
            </p>
          ) : null}
          {detailsSuccess ? (
            <p className="text-sm text-[var(--color-primary)]" role="status">
              {t("profile.detailsSaved")}
            </p>
          ) : null}
          <Button type="submit" variant="primary" disabled={detailsLoading || !detailsReady}>
            {detailsLoading ? t("common.loading") : t("profile.saveDetails")}
          </Button>
        </form>
      </PageCard>

      {showPasswordSection ? (
        <PageCard>
          <h2 className="mb-4 text-lg font-semibold text-[var(--color-text)]">
            {user.has_password ? t("profile.passwordSection") : t("settings.setPassword")}
          </h2>
          {!user.has_password ? (
            <p className="mb-4 text-sm text-[var(--color-text-muted)]">{t("settings.setPasswordHint")}</p>
        ) : null}
        <form onSubmit={handlePassword} className="space-y-4">
          {user.has_password ? (
            <Input
              label={t("profile.currentPassword")}
              name="current_password"
              type="password"
              value={currentPassword}
              onChange={(e) => setCurrentPassword(e.target.value)}
              autoComplete="current-password"
            />
          ) : null}
          <Input
            label={t("profile.newPassword")}
            name="new_password"
            type="password"
            value={newPassword}
            onChange={(e) => setNewPassword(e.target.value)}
            autoComplete="new-password"
          />
          <Input
            label={t("profile.confirmPassword")}
            name="confirm_password"
            type="password"
            value={confirmPassword}
            onChange={(e) => setConfirmPassword(e.target.value)}
            autoComplete="new-password"
          />
          {passwordError ? (
            <p className="text-sm text-red-600" role="alert">
              {passwordError}
            </p>
          ) : null}
          {passwordSuccess ? (
            <p className="text-sm text-[var(--color-primary)]" role="status">
              {t("profile.passwordChanged")}
            </p>
          ) : null}
          <Button
            type="submit"
            variant="secondary"
            disabled={passwordLoading || (user.has_password && !currentPassword) || !newPassword}
          >
            {passwordLoading
              ? t("common.loading")
              : user.has_password
                ? t("profile.changePassword")
                : t("settings.setPassword")}
          </Button>
        </form>
      </PageCard>
      ) : null}

      {/* AF-035: «ربط Google» (Calendar and Meet). */}
      {can(user, "calendar_connect") || can(user, "meet_connect") ? <GoogleCalendarCard email={user.email} /> : null}
    </PageShell>
  );
}
