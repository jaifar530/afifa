-- AF-024 phase A: the university e-mail check at sign-up (study R12, D17-D19).
--
-- institutions.email_domains: the student-mail domains an admin enters per
-- institution (lowercase, exact match, no sub-domains). An institution with no
-- domains (a school, or one whose domains are not known yet) skips the check.
--
-- users.university_email*: the address a student proved with a code (or the
-- admin confirmed by hand: verified_by is then that admin). While a code is
-- pending the address is stored unverified. One verified address belongs to one
-- account (partial unique index on the canonical address).
--
-- university_email_codes: one row per code sent. Only a keyed hash of the code
-- is stored (HMAC with a key derived from the server secret), never the code.
--
-- Seeds: the two Ibra institutions (enabled, no domains: the admin enters them)
-- and the switch university_email_check (on; no effect until domains exist).
-- Idempotent (IF NOT EXISTS, ON CONFLICT DO NOTHING), like 038-047.

ALTER TABLE institutions
    ADD COLUMN IF NOT EXISTS email_domains TEXT[] NOT NULL DEFAULT '{}';

ALTER TABLE users
    ADD COLUMN IF NOT EXISTS university_email TEXT,
    ADD COLUMN IF NOT EXISTS university_email_verified_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS university_email_verified_by UUID REFERENCES users(id) ON DELETE SET NULL;

-- AF-024 fix pass 1 (finding 13): addresses are compared in their canonical
-- form (the local part without a `+tag`, lowercased), so `s+1@` and `s+2@` of
-- one mailbox are one address. The address is stored as typed.
CREATE OR REPLACE FUNCTION afifa_canonical_email(e TEXT) RETURNS TEXT
    LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT lower(regexp_replace(split_part(e, '@', 1), '\+.*$', '')) || '@' || lower(split_part(e, '@', 2))
$$;

DROP INDEX IF EXISTS users_university_email_verified_key;
CREATE UNIQUE INDEX IF NOT EXISTS users_university_email_canonical_key
    ON users (afifa_canonical_email(university_email))
    WHERE university_email IS NOT NULL AND university_email_verified_at IS NOT NULL;

CREATE TABLE IF NOT EXISTS university_email_codes (
    id           UUID PRIMARY KEY,
    user_id      UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    email        TEXT NOT NULL,
    code_hash    TEXT NOT NULL,
    expires_at   TIMESTAMPTZ NOT NULL,
    attempts     INTEGER NOT NULL DEFAULT 0,
    consumed_at  TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS university_email_codes_user_idx
    ON university_email_codes (user_id, created_at DESC);
-- At most 3 codes a day to one address across all accounts (fix pass 1).
CREATE INDEX IF NOT EXISTS university_email_codes_address_idx
    ON university_email_codes (afifa_canonical_email(email), created_at);

INSERT INTO institutions (code, name_ar, name_en, kind, enabled)
VALUES
    ('utas_ibra', 'جامعة التقنية والعلوم التطبيقية بإبراء',
     'University of Technology and Applied Sciences – Ibra', 'university', TRUE),
    ('chs_ibra', 'كلية العلوم الصحية إبراء', 'College of Health Sciences – Ibra', 'college', TRUE)
ON CONFLICT DO NOTHING;

INSERT INTO app_settings (key, value)
VALUES ('university_email_check', 'true'::jsonb)
ON CONFLICT DO NOTHING;
