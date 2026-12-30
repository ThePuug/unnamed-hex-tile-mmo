-- The bridges players built, each by the cells of the two islands it joins,
-- in the order the world has them: the towers that stand and the spans laid
-- of it, a bit each from the first island's end. Where one stands and what it goes over are
-- the world's: a row whose islands have no crossing any more is no bridge.
CREATE TABLE bridge (
    aq    INTEGER NOT NULL,
    ar    INTEGER NOT NULL,
    bq    INTEGER NOT NULL,
    br    INTEGER NOT NULL,
    towers INTEGER NOT NULL,
    spans INTEGER NOT NULL,
    PRIMARY KEY (aq, ar, bq, br)
);

CREATE TRIGGER journal AFTER INSERT OR UPDATE OR DELETE ON bridge FOR EACH ROW EXECUTE FUNCTION journal();
