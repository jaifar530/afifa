-- AF-024 phase E: change requests (study R8, D9-D11, owner question 5).
--
-- An أميرة asks her مشرفة (the admin when she has none; the admin may always
-- decide) to move or cancel one of her future حلقات (scope 'one',
-- session_id set), or, while the admin's switch
-- role.teacher_change_series_time is on, to move her whole series to another
-- weekday and time (scope 'series', session_id NULL; a series is never
-- cancelled by request).
--
-- The proposed time is kept as typed, in the course zone: one حلقة a date and
-- a start minute (proposed_at holds the instant it was read as when asked);
-- a series a weekday (0 = Monday) and a start minute. original_* keep what
-- the حلقة or the series had when she asked.
--
-- status: pending -> approved | rejected (by decided_by, with an optional
-- note; a reject needs one) or withdrawn (by her). One pending request per
-- حلقة and one pending series request per series, enforced by partial unique
-- indexes. applied_count: حلقات moved or cancelled by the approval.
-- Idempotent (IF NOT EXISTS).
CREATE TABLE IF NOT EXISTS session_change_requests (
    id                       UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    room_id                  UUID NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    session_id               UUID NULL REFERENCES sessions(id) ON DELETE CASCADE,
    scope                    TEXT NOT NULL CHECK (scope IN ('one', 'series')),
    kind                     TEXT NOT NULL CHECK (kind IN ('time', 'cancel')),
    proposed_date            DATE NULL,
    proposed_weekday         SMALLINT NULL CHECK (proposed_weekday BETWEEN 0 AND 6),
    proposed_start_minute    SMALLINT NULL CHECK (proposed_start_minute BETWEEN 0 AND 1439),
    proposed_at              TIMESTAMPTZ NULL,
    original_at              TIMESTAMPTZ NULL,
    original_weekday         SMALLINT NULL,
    original_start_minute    SMALLINT NULL,
    reason                   TEXT NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 500),
    status                   TEXT NOT NULL DEFAULT 'pending'
                             CHECK (status IN ('pending', 'approved', 'rejected', 'withdrawn')),
    requested_by             UUID NULL REFERENCES users(id) ON DELETE SET NULL,
    decided_by               UUID NULL REFERENCES users(id) ON DELETE SET NULL,
    decided_at               TIMESTAMPTZ NULL,
    decision_note            TEXT NULL CHECK (decision_note IS NULL OR char_length(decision_note) <= 500),
    applied_count            INTEGER NULL,
    created_at               TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at               TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT session_change_requests_scope_target CHECK ((scope = 'one') = (session_id IS NOT NULL)),
    CONSTRAINT session_change_requests_no_series_cancel CHECK (NOT (scope = 'series' AND kind = 'cancel')),
    CONSTRAINT session_change_requests_time_given CHECK (
        kind <> 'time'
        OR (scope = 'one' AND proposed_date IS NOT NULL AND proposed_start_minute IS NOT NULL)
        OR (scope = 'series' AND proposed_weekday IS NOT NULL AND proposed_start_minute IS NOT NULL)
    ),
    CONSTRAINT session_change_requests_decided CHECK (
        (status IN ('pending', 'withdrawn')) OR (decided_at IS NOT NULL)
    )
);
CREATE UNIQUE INDEX IF NOT EXISTS session_change_requests_one_pending_per_session
    ON session_change_requests (session_id) WHERE status = 'pending' AND session_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS session_change_requests_one_pending_per_series
    ON session_change_requests (room_id) WHERE status = 'pending' AND scope = 'series';
CREATE INDEX IF NOT EXISTS session_change_requests_room_idx ON session_change_requests (room_id, created_at DESC);
CREATE INDEX IF NOT EXISTS session_change_requests_pending_idx
    ON session_change_requests (created_at) WHERE status = 'pending';
