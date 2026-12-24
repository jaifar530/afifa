-- AF-032: move every date and time in the clone's database by one interval (whole weeks keep every weekday).
-- Used by the seed (to let the year's calendar pass) and by reset (to bring a snapshot to today).
-- Two passes through +400 years (one full Gregorian cycle, so 29 February maps to itself): no unique index
-- can collide in between, however the rows are spaced. Triggers are off while it runs.
-- Dates written as text inside JSON (notification payloads, audit details): every string that is an ISO date or an
-- ISO UTC timestamp moves too. Certificate snapshots (printed dates in words) are left as they were issued.
CREATE OR REPLACE FUNCTION pg_temp.guide_shift_json(j jsonb, d interval) RETURNS jsonb LANGUAGE plpgsql IMMUTABLE AS $$
DECLARE k text; v jsonb; o jsonb; s text;
BEGIN
  CASE jsonb_typeof(j)
  WHEN 'object' THEN
    o := '{}'::jsonb;
    FOR k, v IN SELECT * FROM jsonb_each(j) LOOP o := o || jsonb_build_object(k, pg_temp.guide_shift_json(v, d)); END LOOP;
    RETURN o;
  WHEN 'array' THEN
    RETURN COALESCE((SELECT jsonb_agg(pg_temp.guide_shift_json(e, d) ORDER BY n) FROM jsonb_array_elements(j) WITH ORDINALITY x(e, n)), '[]'::jsonb);
  WHEN 'string' THEN
    s := j #>> '{}';
    IF s ~ '^\d{4}-\d{2}-\d{2}$' THEN
      RETURN to_jsonb(to_char(s::date + d, 'YYYY-MM-DD'));
    ELSIF s ~ '^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|\+00:00)$' THEN
      RETURN to_jsonb(to_char((s::timestamptz + d) AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'));
    END IF;
    RETURN j;
  ELSE RETURN j;
  END CASE;
END $$;

CREATE OR REPLACE FUNCTION pg_temp.guide_shift(d interval) RETURNS void LANGUAGE plpgsql AS $$
DECLARE r record; sets1 text; sets2 text;
BEGIN
  SET LOCAL timezone = 'UTC';
  SET LOCAL session_replication_role = replica;
  FOR r IN
    SELECT c.table_name, string_agg(format('%I', c.column_name), ',') AS cols
    FROM information_schema.columns c JOIN information_schema.tables t
      ON t.table_schema = c.table_schema AND t.table_name = c.table_name AND t.table_type = 'BASE TABLE'
    WHERE c.table_schema = 'public' AND c.table_name <> '_sqlx_migrations' AND c.is_generated = 'NEVER'
      AND c.data_type IN ('timestamp with time zone', 'timestamp without time zone', 'date')
    GROUP BY c.table_name
  LOOP
    SELECT string_agg(format('%1$s = %1$s + interval ''400 years'' + %2$L::interval', x, d::text), ', '),
           string_agg(format('%1$s = %1$s - interval ''400 years''', x), ', ')
      INTO sets1, sets2 FROM unnest(string_to_array(r.cols, ',')) x;
    EXECUTE format('UPDATE %I SET %s', r.table_name, sets1);
    EXECUTE format('UPDATE %I SET %s', r.table_name, sets2);
  END LOOP;
  FOR r IN
    SELECT c.table_name, c.column_name FROM information_schema.columns c
    WHERE c.table_schema = 'public' AND c.data_type = 'jsonb'
      AND (c.table_name, c.column_name) IN (('in_app_notifications', 'payload'), ('audit_log', 'details'))
  LOOP
    EXECUTE format('UPDATE %I SET %I = pg_temp.guide_shift_json(%I, %L::interval)', r.table_name, r.column_name, r.column_name, d::text);
  END LOOP;
  -- reminder keys that end in a date (attendance_notice_digest:<id>:<YYYY-MM-DD>)
  UPDATE reminder_claims SET claim_key = left(claim_key, length(claim_key) - 10)
         || to_char(right(claim_key, 10)::date + d, 'YYYY-MM-DD')
   WHERE claim_key ~ ':\d{4}-\d{2}-\d{2}$';
END $$;
