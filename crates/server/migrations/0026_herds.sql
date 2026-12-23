-- What the herds of an island have lost, by the number the world gives it:
-- how many of each and when the last, as one JSON. An island whose herds
-- are whole has no row.
CREATE TABLE herd (
    q     INTEGER NOT NULL,
    r     INTEGER NOT NULL,
    state JSONB   NOT NULL,
    PRIMARY KEY (q, r)
);

CREATE TRIGGER journal AFTER INSERT OR UPDATE OR DELETE ON herd FOR EACH ROW EXECUTE FUNCTION journal();
