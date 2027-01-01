-- An item's seed is a byte: the cut in the high two bits, the skin in the
-- three under them, of which there is one yet, and the colouring in the low
-- three. It was two halves, the cut in the high four bits and the colouring
-- in the low four, each read round what there is: three cuts and eight
-- colourings. Each kept seed becomes the cut and the colouring it was drawn
-- as, so nothing anyone owns changes its look. That changes how an item is
-- written and nothing of the world, so it is no change to undo: the journal
-- is not told of it, and what the journal holds is written the same way.
SELECT set_config('mmo.rolling', 'on', TRUE);

-- `kept` with the seed of every item in it so written, however deep it
-- lies: an item is what names both a piece and a seed.
CREATE FUNCTION pg_temp.parted(kept JSONB) RETURNS JSONB LANGUAGE plpgsql AS $$
DECLARE
    seed BIGINT;
BEGIN
    IF jsonb_typeof(kept) = 'array' THEN
        RETURN (SELECT COALESCE(jsonb_agg(pg_temp.parted(e) ORDER BY at), '[]') FROM jsonb_array_elements(kept) WITH ORDINALITY AS t(e, at));
    ELSIF jsonb_typeof(kept) = 'object' AND kept ? 'piece' AND kept ? 'seed' THEN
        seed := (kept ->> 'seed')::BIGINT;
        RETURN kept || jsonb_build_object('seed', (seed / 16 % 3) * 64 + seed % 8);
    ELSIF jsonb_typeof(kept) = 'object' THEN
        RETURN (SELECT COALESCE(jsonb_object_agg(k, pg_temp.parted(v)), '{}') FROM jsonb_each(kept) AS t(k, v));
    END IF;
    RETURN kept;
END $$;

UPDATE player_character SET state = pg_temp.parted(state) WHERE state::TEXT LIKE '%"piece"%';
UPDATE pile SET stacks = pg_temp.parted(stacks) WHERE stacks::TEXT LIKE '%"piece"%';
UPDATE ledger SET item = pg_temp.parted(item) WHERE item ? 'piece';
UPDATE history SET was = pg_temp.parted(was), became = pg_temp.parted(became)
WHERE was::TEXT LIKE '%"piece"%' OR became::TEXT LIKE '%"piece"%';

DROP FUNCTION pg_temp.parted(JSONB);
SELECT set_config('mmo.rolling', 'off', TRUE);
