-- AF-019 phase 2: the audit log. One row per audited change (role changes,
-- staff invitations, setting changes, user deletions, e-mail changes,
-- halaqah purges, admins created by the CLI), written by `audit::record` in
-- the same transaction as the change. The application never updates or
-- deletes a row. `actor_email` and `target_label` keep the e-mail or name of
-- the moment, so a row still reads after the account is gone.
-- Idempotent (IF NOT EXISTS), like 038-040, so a rollback and redeploy can apply it again.
CREATE TABLE IF NOT EXISTS audit_log (
    id           BIGSERIAL PRIMARY KEY,
    at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    actor_id     UUID REFERENCES users(id) ON DELETE SET NULL,
    actor_email  TEXT NOT NULL,
    actor_role   TEXT NOT NULL,
    action       TEXT NOT NULL,
    target_type  TEXT,
    target_id    UUID,
    target_label TEXT,
    details      JSONB NOT NULL DEFAULT '{}'::jsonb,
    ip           INET
);
CREATE INDEX IF NOT EXISTS audit_log_at_idx ON audit_log (at DESC);
CREATE INDEX IF NOT EXISTS audit_log_target_idx ON audit_log (target_type, target_id);
