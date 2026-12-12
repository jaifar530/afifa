-- AF-013: per-user notification preferences.
-- One row per user, created on first change. A user without a row receives
-- everything, so existing users keep every notification without a backfill.
CREATE TABLE notification_preferences (
    user_id            UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    calendar_invites   BOOLEAN NOT NULL DEFAULT TRUE,
    invitation_emails  BOOLEAN NOT NULL DEFAULT TRUE,
    session_reminders  BOOLEAN NOT NULL DEFAULT TRUE,
    session_updates    BOOLEAN NOT NULL DEFAULT TRUE,
    other_emails       BOOLEAN NOT NULL DEFAULT TRUE,
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

