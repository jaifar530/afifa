-- AF-007 / AF-008: recordings of live sessions, stored in an S3 bucket (Garage).
-- One row per recording (one LiveKit room-composite egress). The file itself is
-- in the bucket under object_key; the row is deleted together with the file.
-- status: starting -> active -> ending -> ready, or failed. Kept up to date by
-- the backend's reconcile loop, which asks LiveKit about every unfinished row.
-- bytes / duration_ms are filled in when the recording is ready.
-- keep: the teacher or an admin exempted it from the age-based deletion.
-- Idempotent (IF NOT EXISTS), like 038-040, so a rollback and redeploy can apply it again.
CREATE TABLE IF NOT EXISTS session_recordings (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    session_id   UUID NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    room_id      UUID NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    started_by   UUID REFERENCES users(id) ON DELETE SET NULL,
    egress_id    TEXT UNIQUE,
    mode         TEXT NOT NULL DEFAULT 'video' CHECK (mode IN ('video', 'audio')),
    status       TEXT NOT NULL DEFAULT 'starting'
                 CHECK (status IN ('starting', 'active', 'ending', 'ready', 'failed')),
    object_key   TEXT NOT NULL,
    bytes        BIGINT NOT NULL DEFAULT 0,
    duration_ms  BIGINT,
    keep         BOOLEAN NOT NULL DEFAULT false,
    error        TEXT,
    started_at   TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    ended_at     TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- At most one unfinished recording per session.
CREATE UNIQUE INDEX IF NOT EXISTS uq_session_recordings_unfinished
    ON session_recordings (session_id)
    WHERE status IN ('starting', 'active', 'ending');

CREATE INDEX IF NOT EXISTS idx_session_recordings_session
    ON session_recordings (session_id, started_at DESC);

-- The retention job scans finished rows by age.
CREATE INDEX IF NOT EXISTS idx_session_recordings_finished_created
    ON session_recordings (created_at)
    WHERE status IN ('ready', 'failed');
