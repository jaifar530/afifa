// SPDX-License-Identifier: AGPL-3.0-or-later

import type { User } from "../types";

/**
 * True when the account's e-mail comes from Google and cannot be changed in
 * the profile (AF-012): an account without a password signs in with Google.
 * Linking to Google removes any password, and the backend refuses the change
 * for linked accounts (`email_managed_by_google`), which the profile page also
 * reports if this guess is ever wrong. AF-031: whatever the role, so a super
 * admin linked to Google (promoted on the server) is covered too.
 */
export function emailManagedByGoogle(user: Pick<User, "role" | "has_password"> | null | undefined): boolean {
  if (!user) return false;
  return !user.has_password;
}
