-- What an admin asked be changed of a player's character, by the kind's
-- number, one of each kind to an account: a later ask takes the place of the
-- one before it, under a number of its own. The server that has the player
-- in its world makes the change, and its row goes in the write that keeps
-- the character so changed. Told as a setting changed is.
CREATE TABLE adjustment (
    id      BIGINT  GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account BIGINT  NOT NULL REFERENCES account,
    what    INTEGER NOT NULL,
    value   INTEGER NOT NULL,
    UNIQUE (account, what)
);
CREATE TRIGGER told AFTER INSERT OR UPDATE OR DELETE ON adjustment FOR EACH STATEMENT EXECUTE FUNCTION setting_told();

-- Whether a character of the account is in its holder's world, as that
-- server last said: true only while the server still runs.
ALTER TABLE account ADD COLUMN playing BOOLEAN NOT NULL DEFAULT FALSE;
