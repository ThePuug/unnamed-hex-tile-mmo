-- A character's build is kept by its attributes' names, and its bar a
-- skill to a slot. The attributes are six others and a bar holds what its
-- load fits, an empty key among them, so no character kept before reads:
-- each is as one never made, and its player makes it anew as it next
-- enters. Its account, and what the world holds for it, are kept. The
-- change is stamped at the last moment of the calendar the journal holds.
SELECT set_config('mmo.when', (SELECT COALESCE(MAX(wall), 0) FROM history)::TEXT, TRUE);
UPDATE player_character SET state = 'null';
