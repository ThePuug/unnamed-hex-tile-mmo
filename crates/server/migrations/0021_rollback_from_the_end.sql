-- Undoes the journal from its end back to the last change made at or
-- before the moment asked for, on the real clock or on the calendar,
-- whichever is given, newest first. An admin moves the calendar back as
-- well as on, so its moments do not rise as the journal does: the world
-- goes back to when the calendar last read that moment, and no change is
-- undone while a later one stands.
CREATE OR REPLACE FUNCTION roll_back(since_at TIMESTAMPTZ, since_wall BIGINT) RETURNS BIGINT LANGUAGE plpgsql AS $$
DECLARE
    change RECORD;
    same   TEXT;
    whole  TEXT;
    kept   BIGINT;
    undid  BIGINT := 0;
BEGIN
    PERFORM set_config('mmo.rolling', 'on', TRUE);
    SELECT COALESCE(MAX(id), 0) INTO kept FROM history WHERE NOT undone AND (at <= since_at OR wall <= since_wall);
    FOR change IN
        SELECT * FROM history WHERE NOT undone AND id > kept ORDER BY id DESC
    LOOP
        -- The row as it became is taken out and the row as it was put
        -- back, each found by its table's primary key
        IF change.became IS NOT NULL THEN
            SELECT string_agg(format('t.%I = r.%I', a.attname, a.attname), ' AND ') INTO same
            FROM pg_index i JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = ANY (i.indkey)
            WHERE i.indrelid = change.tbl::REGCLASS AND i.indisprimary;
            EXECUTE format('DELETE FROM %I t USING jsonb_populate_record(NULL::%I, $1) r WHERE %s', change.tbl, change.tbl, same) USING change.became;
        END IF;
        IF change.was IS NOT NULL THEN
            -- A JSON null kept in a column comes back from the journal as
            -- no value at all: where the column takes none, it was the null
            SELECT string_agg(
                CASE WHEN a.attnotnull AND a.atttypid = 'jsonb'::REGTYPE THEN format('COALESCE(r.%I, ''null''::JSONB)', a.attname) ELSE format('r.%I', a.attname) END,
                ', ' ORDER BY a.attnum
            ) INTO whole
            FROM pg_attribute a
            WHERE a.attrelid = change.tbl::REGCLASS AND a.attnum > 0 AND NOT a.attisdropped;
            EXECUTE format('INSERT INTO %I OVERRIDING SYSTEM VALUE SELECT %s FROM jsonb_populate_record(NULL::%I, $1) r', change.tbl, whole, change.tbl) USING change.was;
        END IF;
        UPDATE history SET undone = TRUE WHERE id = change.id;
        undid := undid + 1;
    END LOOP;
    PERFORM set_config('mmo.rolling', 'off', TRUE);
    RETURN undid;
END $$;
