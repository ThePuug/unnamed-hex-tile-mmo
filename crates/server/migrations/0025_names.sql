-- What each character is called, none where its player has yet to choose,
-- and what its name reads like (`CharacterName::alike`), which no two
-- characters share.
ALTER TABLE player_character
    ADD COLUMN name       TEXT,
    ADD COLUMN name_alike TEXT UNIQUE,
    ADD CHECK ((name IS NULL) = (name_alike IS NULL));
