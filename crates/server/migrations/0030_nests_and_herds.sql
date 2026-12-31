-- A broken nest is raised by itself, a time after it broke: each is kept by
-- its site's tile and that moment of the calendar, where a colony was kept
-- whole. Nothing of a herd is kept.
CREATE TABLE broken_nest (
    q     INTEGER NOT NULL,
    r     INTEGER NOT NULL,
    since BIGINT  NOT NULL,
    PRIMARY KEY (q, r)
);

CREATE TRIGGER journal AFTER INSERT OR UPDATE OR DELETE ON broken_nest FOR EACH ROW EXECUTE FUNCTION journal();

-- The changes are stamped at the last moment of the calendar the journal
-- holds. A colony kept each nest's place among its sites, and when it last
-- changed: what was broken then broke no later.
SELECT set_config('mmo.when', (SELECT COALESCE(MAX(wall), 0) FROM history)::TEXT, TRUE);
INSERT INTO broken_nest (q, r, since)
SELECT (site->>1)::INTEGER, (site->>2)::INTEGER, (state->>'since')::BIGINT
FROM colony, jsonb_array_elements(state->'sites') AS site
WHERE state->'broken' @> (site->0)
ON CONFLICT DO NOTHING;

-- Nothing dens in the open any more, and what did, the wild dog, wanders: its
-- dens go, their nests with them.
DELETE FROM broken_nest n USING den d WHERE d.q = n.q AND d.r = n.r AND (d.state->>'archetype')::INTEGER = 1;
DELETE FROM den WHERE (state->>'archetype')::INTEGER = 1;

-- The journal puts back a row of a table by its name: what it holds of these
-- two is of no table now, and a rollback passes over it.
UPDATE history SET undone = TRUE WHERE tbl IN ('colony', 'herd');
DROP TABLE colony;
DROP TABLE herd;
