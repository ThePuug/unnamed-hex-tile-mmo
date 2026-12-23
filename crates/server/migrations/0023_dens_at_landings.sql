-- A den is kept by its site's tile and a colony by the tiles and nests of
-- its sites. The sites are a few of each island's narrowest landings,
-- where they were points of its cloud: every den kept before stands on a
-- tile that is a site no more, or is another of its colony, and none is
-- kept. The change is stamped at the last moment of the calendar the
-- journal holds.
SELECT set_config('mmo.when', (SELECT COALESCE(MAX(wall), 0) FROM history)::TEXT, TRUE);
DELETE FROM den;
DELETE FROM colony;
