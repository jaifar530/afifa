-- AF-047: hand-over («التسليم») of certificates. A certificate is issued with
-- its number and can be printed and checked at once, but its student sees it
-- only once it is handed over: status 'issued' AND released_at IS NOT NULL AND
-- released_at <= now() (written with <= now() so a later "hand over on a date"
-- needs no schema change). released_by: who handed it over (NULL for the rows
-- this migration releases, and after that person's account is deleted).
-- Every certificate issued before this feature was visible at once, so the
-- first run marks them handed over at their issue time. Guarded by the column
-- check: a second run (a rollback and redeploy) never releases a certificate
-- held since. Who may issue is two role switches (app_settings role.*): a
-- missing row is the default, so they need nothing here.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = current_schema() AND table_name = 'certificates' AND column_name = 'released_at'
    ) THEN
        ALTER TABLE certificates
            ADD COLUMN released_at TIMESTAMPTZ,
            ADD COLUMN released_by UUID REFERENCES users(id) ON DELETE SET NULL;
        UPDATE certificates SET released_at = created_at;
    END IF;
END $$;

-- The held certificates of a series (hand-over of a whole series or مقرر).
CREATE INDEX IF NOT EXISTS certificates_held_idx ON certificates (room_id)
    WHERE released_at IS NULL AND status = 'issued';
