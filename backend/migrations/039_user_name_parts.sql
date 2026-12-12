-- AF-017: the four parts of a user's name (first, second, third, tribe).
-- Nullable, no backfill: existing names are not split here (Arabic names do
-- not split reliably). users.name stays and holds the short name
-- (first + tribe) once the parts are saved.
-- Idempotent (IF NOT EXISTS), like 038, so a rollback and redeploy can apply it again.
ALTER TABLE users
    ADD COLUMN IF NOT EXISTS first_name  TEXT,
    ADD COLUMN IF NOT EXISTS second_name TEXT,
    ADD COLUMN IF NOT EXISTS third_name  TEXT,
    ADD COLUMN IF NOT EXISTS tribe_name  TEXT;
