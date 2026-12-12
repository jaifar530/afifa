-- AF-020: site settings that admins can switch, and the user's university.
-- app_settings: one row per key; a missing row means the default in code
-- (for male_registration_open the default is off).
-- users.university_code: a code from the list in src/profile_policy.rs, not a
-- name, so more universities need no data change. Nullable, no backfill: it is
-- set when the user saves the profile step or the profile page.
-- Idempotent (IF NOT EXISTS), like 038 and 039, so a rollback and redeploy can apply it again.
CREATE TABLE IF NOT EXISTS app_settings (
    key         TEXT PRIMARY KEY,
    value       JSONB NOT NULL,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_by  UUID REFERENCES users(id) ON DELETE SET NULL
);

ALTER TABLE users
    ADD COLUMN IF NOT EXISTS university_code TEXT;
