-- Whether an account is an admin's: only for those does the server do what
-- changes the world at a word. Marked by hand, and by nothing in the game.
-- The accounts there already were each made on the machine their server
-- runs on, by whoever runs it.
ALTER TABLE account ADD COLUMN admin BOOLEAN NOT NULL DEFAULT FALSE;
UPDATE account SET admin = TRUE;
