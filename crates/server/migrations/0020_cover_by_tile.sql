-- A tile is a point, `(q, r, z)`, and a column may hold several, one
-- under another: what stands on a tile and the piles lying on it are
-- kept by the tile, so what lies under a roof is never the ground's over
-- it. Rows kept before this stand at level nought, and are laid on a
-- tile only where their column has one there.
ALTER TABLE tile_cover ADD COLUMN z INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tile_cover ALTER COLUMN z DROP DEFAULT;
ALTER TABLE tile_cover DROP CONSTRAINT tile_cover_pkey;
ALTER TABLE tile_cover ADD PRIMARY KEY (chunk, q, r, z);

ALTER TABLE pile ADD COLUMN z INTEGER NOT NULL DEFAULT 0;
ALTER TABLE pile ALTER COLUMN z DROP DEFAULT;
ALTER TABLE pile DROP CONSTRAINT pile_pkey;
ALTER TABLE pile ADD PRIMARY KEY (chunk, q, r, z, slot);

-- The journal finds a row by its table's primary key and puts one back
-- whole, so every change journaled before this names the level too.
UPDATE history SET was = was || '{"z": 0}'
WHERE tbl IN ('tile_cover', 'pile') AND was IS NOT NULL AND NOT was ? 'z';
UPDATE history SET became = became || '{"z": 0}'
WHERE tbl IN ('tile_cover', 'pile') AND became IS NOT NULL AND NOT became ? 'z';
