use bevy::prelude::*;
use qrz::Qrz;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use lru::LruCache;
use std::num::NonZeroUsize;

use crate::components::entity_type::*;
use crate::geometry::hex_ball_tiles;

/// Hex chunk radius in tiles. Each chunk is a hex ball of this radius,
/// containing `CHUNK_TILES` tiles (all tiles within hex distance R of center).
pub const CHUNK_RADIUS: i32 = 9;

/// Tile count per hex chunk: the hex ball of `CHUNK_RADIUS`.
pub const CHUNK_TILES: usize = hex_ball_tiles(CHUNK_RADIUS as u32) as usize;

/// Hex distance between adjacent chunk centers in tile coordinates (2R+1).
pub const CHUNK_SPACING: i32 = 2 * CHUNK_RADIUS + 1; // 19

/// How far tiles are streamed and how wide a chunk is: `common` holds
/// them, where the band ladder is anchored to them.
pub use common::grid::{CHUNK_EXTENT_WU, FIXED_STREAM_RADIUS, FIXED_STREAM_RADIUS_WU};

/// Inscribed radius of the streamed-chunk hexagon: the largest circle
/// whose every tile is streamed. The tiles are drawn out to it and no
/// further, for along the six edge directions the chunks end there.
pub const FIXED_STREAM_APOTHEM_WU: f32 = FIXED_STREAM_RADIUS_WU * APOTHEM_FACTOR;

/// √3/2 — hexagon apothem / circumradius ratio.
pub const APOTHEM_FACTOR: f32 = 0.866_025_4;

// ── Lattice constants for hex-ball tiling ──

// Hex balls of radius R tile the plane on the lattice with basis:
//   v1 = (R+1, R),  v2 = (-R, 2R+1)
// The determinant equals CHUNK_TILES, guaranteeing exactly one tile per chunk.
const LATTICE_V1: (i32, i32) = (CHUNK_RADIUS + 1, CHUNK_RADIUS);        // (10, 9)
const LATTICE_V2: (i32, i32) = (-CHUNK_RADIUS, 2 * CHUNK_RADIUS + 1);   // (-9, 19)
const LATTICE_DET: i32 = CHUNK_TILES as i32;                              // 271

/// Chunk identifier in chunk-coordinate space (lattice coordinates).
///
/// `ChunkId(n, m)` maps to a center tile at `n * v1 + m * v2` where
/// v1 and v2 are the hex-ball tiling lattice basis vectors.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, Hash)]
pub struct ChunkId(pub i32, pub i32);

impl ChunkId {
    /// Get the center tile of this chunk.
    pub fn center(&self) -> Qrz {
        let q = self.0 * LATTICE_V1.0 + self.1 * LATTICE_V2.0;
        let r = self.0 * LATTICE_V1.1 + self.1 * LATTICE_V2.1;
        Qrz { q, r, z: 0 }
    }
}

/// A chunk of terrain containing up to CHUNK_TILES tiles (hex ball of radius CHUNK_RADIUS).
/// Each tile is its position, its type, and the water over it, its
/// surface and the way it runs, or None where it is dry.
#[derive(Clone, Debug)]
pub struct TerrainChunk {
    /// Each tile: where it stands, what it is, the water over it and how
    /// far its surface runs from its level (`common::grid::Ground::fine`).
    pub tiles: tinyvec::ArrayVec<[(Qrz, EntityType, Option<common::grid::Water>, i8); 272]>,
    /// The tiles under those, where the ground is hollow: each the place
    /// of its column among `tiles`, how it lies there, and what it is.
    pub under: Vec<(u16, common::grid::Floor, EntityType)>,
    /// The columns a cliff bends out of their hexagons, each by its place
    /// among `tiles`.
    pub bends: Vec<(u16, common::corner::Bends)>,
    /// Where a bridge's deck may lie, by the same places, whether or not
    /// it is laid.
    pub decks: Vec<(u16, world::bridge::Deck)>,
}

impl TerrainChunk {
    pub fn new(tiles: tinyvec::ArrayVec<[(Qrz, EntityType, Option<common::grid::Water>, i8); 272]>, under: Vec<(u16, common::grid::Floor, EntityType)>, bends: Vec<(u16, common::corner::Bends)>, decks: Vec<(u16, world::bridge::Deck)>) -> Self {
        Self {
            tiles,
            under,
            bends,
            decks,
        }
    }
}

/// World-level cache of generated terrain chunks (shared across all players)
#[derive(Resource)]
pub struct WorldDiscoveryCache {
    /// Shared cache of generated chunks (Arc for cheap cloning)
    pub chunks: HashMap<ChunkId, Arc<TerrainChunk>>,

    /// LRU tracker for memory management
    pub access_order: LruCache<ChunkId, ()>,

    /// Memory budget: 100,000 chunks ≈ 2.7 GB (271 tiles × ~100 bytes each)
    pub max_chunks: usize,
}

impl Default for WorldDiscoveryCache {
    fn default() -> Self {
        Self {
            chunks: HashMap::new(),
            access_order: LruCache::new(NonZeroUsize::new(100_000).unwrap()),
            max_chunks: 100_000,
        }
    }
}

/// Hex distance between two chunks in axial coordinates
/// (`qrz::hex_distance`): a regular hexagonal region in world space, where
/// Chebyshev distance would give a skewed parallelogram.
pub fn chunk_hex_distance(a: ChunkId, b: ChunkId) -> i32 {
    qrz::hex_distance((a.0, a.1), (b.0, b.1))
}

/// The chunk that holds a tile.
///
/// Uses the hex-ball tiling lattice: computes fractional lattice coordinates
/// via the inverse basis matrix, then checks the 4 nearest lattice points
/// to find the one whose center is closest in hex distance.
pub fn loc_to_chunk(loc: Qrz) -> ChunkId {
    let q = loc.q;
    let r = loc.r;
    let det = LATTICE_DET as f64;

    // Inverse lattice transform: (n, m) = M^{-1} · (q, r)
    // M = [[R+1, -R], [R, 2R+1]], M^{-1} = (1/det) * [[2R+1, R], [-R, R+1]]
    let nf = ((2 * CHUNK_RADIUS + 1) as f64 * q as f64 + CHUNK_RADIUS as f64 * r as f64) / det;
    let mf = (-(CHUNK_RADIUS as f64) * q as f64 + (CHUNK_RADIUS + 1) as f64 * r as f64) / det;

    // Check 4 nearest lattice points, pick closest center in hex distance
    let n0 = nf.floor() as i32;
    let m0 = mf.floor() as i32;
    let mut best_n = n0;
    let mut best_m = m0;
    let mut best_dist = i32::MAX;

    for dn in 0..=1 {
        for dm in 0..=1 {
            let n = n0 + dn;
            let m = m0 + dm;
            let cq = n * LATTICE_V1.0 + m * LATTICE_V2.0;
            let cr = n * LATTICE_V1.1 + m * LATTICE_V2.1;
            let dist = qrz::hex_distance((q, r), (cq, cr));
            if dist < best_dist || (dist == best_dist && (n, m) < (best_n, best_m)) {
                best_dist = dist;
                best_n = n;
                best_m = m;
            }
        }
    }

    ChunkId(best_n, best_m)
}

/// Iterate all tiles in a hex chunk (hex ball of radius CHUNK_RADIUS around center).
/// Yields exactly CHUNK_TILES `(q, r)` pairs.

/// **Protocol-critical**: ChunkData omits (q, r) on the wire — the receiver
/// reconstructs coordinates by zipping with this iterator. Changing the
/// iteration order is a breaking network protocol change.
pub fn chunk_tiles(chunk_id: ChunkId) -> impl Iterator<Item = (i32, i32)> {
    let center = chunk_id.center();
    let cq = center.q;
    let cr = center.r;
    let r = CHUNK_RADIUS;
    (-r..=r).flat_map(move |dq| {
        let dr_min = (-r).max(-dq - r);
        let dr_max = r.min(-dq + r);
        (dr_min..=dr_max).map(move |dr| (cq + dq, cr + dr))
    })
}

/// Calculate visible chunks based on FOV distance
pub fn calculate_visible_chunks(center: ChunkId, radius: u8) -> Vec<ChunkId> {
    let mut visible = Vec::new();
    let r = radius as i32;

    // Generate a hex-shaped region of chunks around the center.
    // Hex range in axial: dq in [-r, r], dr in [max(-r, -dq-r), min(r, -dq+r)]
    for dq in -r..=r {
        let dr_min = (-r).max(-dq - r);
        let dr_max = r.min(-dq + r);
        for dr in dr_min..=dr_max {
            visible.push(ChunkId(center.0 + dq, center.1 + dr));
        }
    }

    visible
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn chunk_tiles_correct_count() {
        let count = chunk_tiles(ChunkId(0, 0)).count();
        assert_eq!(count, CHUNK_TILES, "hex ball of radius {CHUNK_RADIUS} should have {CHUNK_TILES} tiles");
    }

    #[test]
    fn chunk_center_is_in_chunk() {
        let chunk = ChunkId(3, -2);
        let center = chunk.center();
        assert_eq!(loc_to_chunk(center), chunk);
    }

    #[test]
    fn roundtrip_all_tiles_in_chunk() {
        // Every tile yielded by chunk_tiles should map back to the same chunk
        for &chunk in &[ChunkId(0, 0), ChunkId(1, 0), ChunkId(0, 1), ChunkId(-1, 2), ChunkId(5, -3)] {
            for (q, r) in chunk_tiles(chunk) {
                let recovered = loc_to_chunk(Qrz { q, r, z: 0 });
                assert_eq!(recovered, chunk,
                    "tile ({q},{r}) in chunk {chunk:?} mapped to {recovered:?}");
            }
        }
    }

    #[test]
    fn no_tile_in_two_chunks() {
        // Adjacent chunks should not share any tiles
        let c0 = ChunkId(0, 0);
        let tiles_0: HashSet<_> = chunk_tiles(c0).collect();

        // Check all 6 hex neighbors of c0
        for &(dn, dm) in &[(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)] {
            let c1 = ChunkId(dn, dm);
            for (q, r) in chunk_tiles(c1) {
                assert!(!tiles_0.contains(&(q, r)),
                    "tile ({q},{r}) is in both chunk {c0:?} and {c1:?}");
            }
        }
    }

    #[test]
    fn lattice_determinant_equals_chunk_tiles() {
        let det = LATTICE_V1.0 * LATTICE_V2.1 - LATTICE_V1.1 * LATTICE_V2.0;
        assert_eq!(det, CHUNK_TILES as i32);
    }

    #[test]
    fn adjacent_chunk_centers_at_correct_distance() {
        let c0 = ChunkId(0, 0).center();
        // All 6 chunk neighbors should have centers at hex distance CHUNK_SPACING
        for &(dn, dm) in &[(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)] {
            let c1 = ChunkId(dn, dm).center();
            let dist = c0.flat_distance(&c1);
            assert_eq!(dist, CHUNK_SPACING,
                "chunk ({dn},{dm}) center at hex distance {dist}, expected {CHUNK_SPACING}");
        }
    }

    #[test]
    fn test_calculate_visible_chunks_radius_2() {
        let center = ChunkId(10, -5);
        let visible = calculate_visible_chunks(center, 2);

        // Hex radius 2 = 1 + 6 + 12 = 19 chunks
        assert_eq!(visible.len(), 19);
        assert!(visible.contains(&ChunkId(10, -5)));  // center
        assert!(visible.contains(&ChunkId(10, -7)));  // edge (dr=-2)
        assert!(visible.contains(&ChunkId(12, -5)));  // edge (dq=+2)
        assert!(visible.contains(&ChunkId(12, -7)));  // hex dist 2: max(2,2,0)=2
    }
}
