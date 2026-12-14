-- AF-030: one Afifa join link per series (plans/AF-030-join-link.md section 8).
--
-- rooms.join_code: 8 characters of `abcdefghjkmnpqrstuvwxyz23456789` (no
-- i l o 0 1), shown as `xxxx-xxxx`, link `/j/xxxx-xxxx`. Unique, filled for
-- every existing room, and a column default for new ones (rooms are inserted
-- in several places; a default cannot be forgotten in one of them). The code
-- is not a secret: opening the link gives nothing without a seat. Only an
-- admin replaces it («رابط جديد»).
--
-- rooms.meet_link / sessions.meet_link: the Google Meet link pasted by the
-- أميرة (the series' standing link, and optionally one for a single حلقة,
-- which wins). New columns on purpose: the calendar worker writes
-- sessions.meet_url, which is no longer read for delivery.
--
-- sessions.venue_changed_at / _by: the last switch between the Afifa room and
-- Meet during the حلقة.
--
-- join_link_hits: one row per opening of the link by a signed-in user (who,
-- her relation to the series then, the حلقة picked, the mode in effect, the
-- outcome). Rows are only added.
--
-- Idempotent (CREATE OR REPLACE, IF NOT EXISTS, a backfill of NULL codes
-- only): it can be applied twice.

-- 8 characters of the alphabet from 8 random bytes (pgcrypto, migration 001).
CREATE OR REPLACE FUNCTION afifa_new_join_code() RETURNS TEXT AS $$
DECLARE
    alphabet CONSTANT TEXT := 'abcdefghjkmnpqrstuvwxyz23456789';
    bytes BYTEA := gen_random_bytes(8);
    result TEXT := '';
BEGIN
    FOR i IN 0..7 LOOP
        result := result || substr(alphabet, 1 + (get_byte(bytes, i) % 31), 1);
    END LOOP;
    RETURN result;
END;
$$ LANGUAGE plpgsql VOLATILE;

ALTER TABLE rooms ADD COLUMN IF NOT EXISTS join_code TEXT;

-- Every room without a code gets one (a collision is drawn again).
DO $$
DECLARE
    rid UUID;
    code TEXT;
BEGIN
    FOR rid IN SELECT id FROM rooms WHERE join_code IS NULL LOOP
        LOOP
            code := afifa_new_join_code();
            EXIT WHEN NOT EXISTS (SELECT 1 FROM rooms WHERE join_code = code);
        END LOOP;
        UPDATE rooms SET join_code = code WHERE id = rid;
    END LOOP;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS rooms_join_code_key ON rooms (join_code);
ALTER TABLE rooms ALTER COLUMN join_code SET DEFAULT afifa_new_join_code();
ALTER TABLE rooms ALTER COLUMN join_code SET NOT NULL;

-- The pasted Meet links (never touched by the calendar worker).
ALTER TABLE rooms    ADD COLUMN IF NOT EXISTS meet_link TEXT;
ALTER TABLE rooms    ADD COLUMN IF NOT EXISTS meet_link_set_by UUID REFERENCES users(id) ON DELETE SET NULL;
ALTER TABLE rooms    ADD COLUMN IF NOT EXISTS meet_link_set_at TIMESTAMPTZ;
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS meet_link TEXT;
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS venue_changed_at TIMESTAMPTZ;
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS venue_changed_by UUID REFERENCES users(id) ON DELETE SET NULL;

-- The log of openings.
CREATE TABLE IF NOT EXISTS join_link_hits (
    id         BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    room_id    UUID NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    session_id UUID REFERENCES sessions(id) ON DELETE SET NULL,
    user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    relation   TEXT NOT NULL CHECK (relation IN ('student', 'teacher', 'observer', 'none')),
    mode       TEXT CHECK (mode IN ('livekit', 'google_meet', 'in_person')),
    outcome    TEXT NOT NULL,
    hit_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS join_link_hits_session_idx ON join_link_hits (session_id, user_id, hit_at);
CREATE INDEX IF NOT EXISTS join_link_hits_room_idx    ON join_link_hits (room_id, hit_at);
