-- A catkin's ears and the stripes of its head, and an owlkin's tufts and
-- the dark of its brow, were parts of their bodies; they are pieces of a
-- look now, as hair is, and a catkin may have a tail. Each one kept has
-- what it was drawn with, and a catkin the ringed tail. The change is
-- stamped at the last moment of the calendar the journal holds.
SELECT set_config('mmo.when', (SELECT COALESCE(MAX(wall), 0) FROM history)::TEXT, TRUE);
UPDATE player_character SET state = jsonb_set(state, '{look}', state -> 'look' || '{"hair": 93, "tail": 103, "marking": 110}')
WHERE state -> 'look' ->> 'people' = '2';
UPDATE player_character SET state = jsonb_set(state, '{look}', state -> 'look' || '{"hair": 99, "marking": 116}')
WHERE state -> 'look' ->> 'people' = '3';
