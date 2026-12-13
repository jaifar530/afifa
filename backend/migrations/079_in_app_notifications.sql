-- AF-024 phase D: the in-app notifications list (study section 7, decision 5),
-- so nothing depends on e-mail alone. One row per entry: `kind` and `payload`
-- (JSON) are drawn by the website in the reader's language; `dedupe_key`
-- (optional, unique per user) makes a job that runs twice write one entry.
-- Written by `in_app::notify`; the user reads and marks them read.
-- Idempotent (IF NOT EXISTS).
CREATE TABLE IF NOT EXISTS in_app_notifications (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    payload     JSONB NOT NULL DEFAULT '{}'::jsonb,
    dedupe_key  TEXT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    read_at     TIMESTAMPTZ NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS in_app_notifications_dedupe_idx
    ON in_app_notifications (user_id, dedupe_key) WHERE dedupe_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS in_app_notifications_user_idx
    ON in_app_notifications (user_id, created_at DESC);
CREATE INDEX IF NOT EXISTS in_app_notifications_unread_idx
    ON in_app_notifications (user_id) WHERE read_at IS NULL;
