-- AF-023: universities, colleges and schools that an admin manages.
-- users.university_code (migration 040) keeps holding the code; there is no
-- foreign key on it, so old stored values stay valid (the API is the gate).
-- Codes are made by the server (inst_ + 8 hex); the seed keeps a_sharqiyah,
-- the code AF-020 stored for every user so far.
-- Idempotent (IF NOT EXISTS, ON CONFLICT DO NOTHING), like 038-040, so a
-- rollback and redeploy can apply it again.
CREATE TABLE IF NOT EXISTS institutions (
    code        TEXT PRIMARY KEY,
    name_ar     TEXT NOT NULL UNIQUE,
    name_en     TEXT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('university', 'college', 'school')),
    enabled     BOOLEAN NOT NULL DEFAULT TRUE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_by  UUID REFERENCES users(id) ON DELETE SET NULL
);

INSERT INTO institutions (code, name_ar, name_en, kind, enabled)
VALUES ('a_sharqiyah', 'جامعة الشرقية', 'A''Sharqiyah University', 'university', TRUE)
ON CONFLICT DO NOTHING;
