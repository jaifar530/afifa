-- AF-024 phase A: a daily e-mail budget with priorities (build note B7, study 7
-- decision 1).
--
-- notifications.email_class: security | change | reminder | nudge, set when the
-- mail is queued (NULL on rows queued before this migration: the worker then
-- classifies by template key). notifications.send_before: the moment after
-- which a held reminder or nudge is useless (a session reminder: the session
-- start); NULL means the end of the Asia/Muscat day it was queued on.
-- notifications.held_at: when the budget first held the mail back. A held
-- reminder or nudge whose moment has passed ends as 'dropped'.
--
-- email_daily_counts: mails handed to the provider per Asia/Muscat day, kept in
-- the database so a restart does not reset the count. warned_at: when the 80%
-- warning was logged for that day.
-- Idempotent (IF NOT EXISTS; the status check is dropped and re-added).

ALTER TABLE notifications
    ADD COLUMN IF NOT EXISTS email_class TEXT,
    ADD COLUMN IF NOT EXISTS send_before TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS held_at TIMESTAMPTZ;

ALTER TABLE notifications DROP CONSTRAINT IF EXISTS notifications_status_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_status_check
    CHECK (status IN ('queued', 'sending', 'sent', 'failed', 'dropped'));

CREATE TABLE IF NOT EXISTS email_daily_counts (
    day         DATE PRIMARY KEY,
    sent        INTEGER NOT NULL DEFAULT 0,
    warned_at   TIMESTAMPTZ,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
