-- AF-013: per-user notification preferences.
-- One row per user, created on first change. A user without a row receives
-- everything, so existing users keep every notification without a backfill.
-- Idempotent (IF NOT EXISTS): deploy.sh rollback forgets the migration record but
-- keeps the table, so a later deploy can apply this file again.
CREATE TABLE IF NOT EXISTS notification_preferences (
    user_id            UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    calendar_invites   BOOLEAN NOT NULL DEFAULT TRUE,
    invitation_emails  BOOLEAN NOT NULL DEFAULT TRUE,
    session_reminders  BOOLEAN NOT NULL DEFAULT TRUE,
    session_updates    BOOLEAN NOT NULL DEFAULT TRUE,
    other_emails       BOOLEAN NOT NULL DEFAULT TRUE,
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

