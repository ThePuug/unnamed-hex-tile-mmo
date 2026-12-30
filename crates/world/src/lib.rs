//! The world: islands gathered in continents ([`continent`]), each solved from a
//! cloud of points drawn from the world's seed ([`island`]), and read as
//! tiles ([`World`]).

pub mod biome;
pub mod bridge;
pub mod compose;
pub mod continent;
pub(crate) mod noise;
pub mod island;
mod world;

pub use common::{ArrayVec, Content, Cover};
pub use common::{hex_to_world, world_to_hex};
pub use world::{Tile, World};

/// A cell of the lattice the islands are seated on.
pub type CellId = (i32, i32);

/// Height of one z-level in this crate's horizontal unit, the tile
/// spacing: the renderer stands a z-level `common::grid::RISE` of its
/// units tall and spaces neighbouring tiles √3 of its units apart, while
/// this crate spaces them one apart ([`TILE_SPACING`]).
pub const RISE: f64 = 0.674_508_516_842_426_5;

/// Distance between neighbouring tiles in this crate's horizontal unit,
/// held by `hex_to_world` for all six directions: a tile is the unit.
pub const TILE_SPACING: f64 = 1.0;

/// The seed the served world is built from. The server's world and every
/// view of the served world draw from this one, or they draw different
/// worlds.
pub const WORLD_SEED: u64 = 0x9E3779B97F4A7C15;

/// The smooth step from 0 at `u ≤ 0` to 1 at `u ≥ 1`, level at both.
pub fn smoothstep(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A z-level here is the renderer's over its tile spacing.
    #[test]
    fn a_level_is_the_renderers_over_its_spacing() {
        let renderer = common::grid::RISE as f64 / (common::grid::HEX_RADIUS as f64 * 3f64.sqrt());
        assert!((renderer - RISE).abs() < 1e-6, "the renderer's z-level is {renderer} tiles, this crate's {RISE}");
    }

    /// TILE_SPACING is a claim about `hex_to_world`, so it is checked
    /// against it: all six neighbours sit exactly that far away.
    #[test]
    fn neighbours_sit_one_tile_spacing_apart() {
        let (ox, oy) = hex_to_world(0, 0);
        for (q, r) in island::DIRECTIONS {
            let (wx, wy) = hex_to_world(q, r);
            let d = ((wx - ox) * (wx - ox) + (wy - oy) * (wy - oy)).sqrt();
            assert!((d - TILE_SPACING).abs() < 1e-12, "neighbour ({q}, {r}) sits {d} away, not {TILE_SPACING}");
        }
    }
}
