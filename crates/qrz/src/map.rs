//! The grid's geometry: the affine map between a tile's `Qrz` and the
//! world. The grid is flat-top: a flat edge faces north, vertices point
//! east and west. Where a tile's corners stand is its outline's to say,
//! which a cliff may bend (`common_bevy::outline`). Tiles are kept
//! elsewhere (`common_bevy::resources::map::Map`); this `Map` holds only
//! the grid's `radius` and `rise`.
//!
//! ```rust
//! use qrz::{Map, Qrz, Convert};
//! use glam::Vec3;
//!
//! let map = Map::new(1.0, 0.8);
//! let coord = Qrz { q: 1, r: 2, z: 3 };
//! let world_pos: Vec3 = map.convert(coord);
//! let recovered: Qrz = map.convert(world_pos);
//! assert_eq!(coord, recovered);
//! ```

use std::f64::consts::SQRT_3;

use glam::Vec3;

use crate::qrz::{ self, Qrz };

/// Qrz → (x, z) at unit radius: `x = 3/2·q`, `z = √3/2·q + √3·r`.
const FORWARD: [f64; 4] = [3./2., 0., SQRT_3/2., SQRT_3];
/// (x, z) → (q, r) at unit radius, the inverse of `FORWARD`.
const INVERSE: [f64; 4] = [2./3., 0., -1./3., SQRT_3/3.];

/// Trait for bidirectional coordinate conversion
pub trait Convert<T,U> {
    /// Convert from type T to type U
    fn convert(&self, it: T) -> U;
}

/// The grid's dimensions: `radius`, a tile's centre to its vertex in
/// world units, and `rise`, the world height of one z-level.
#[derive(Clone, Debug, Default)]
pub struct Map {
    radius: f32,
    rise: f32,
}

impl Map {
    pub fn new(radius: f32, rise: f32) -> Self {
        Self { radius, rise }
    }

    pub fn radius(&self) -> f32 { self.radius }
    pub fn rise(&self) -> f32 { self.rise }

    /// The three tiles whose centres stand round the ground point `at`,
    /// each with its share of the point: the shares sum to one, a centre
    /// is wholly its own tile's, and a point on an edge of the triangle
    /// has none of the tile across from it, so whatever is blended by them
    /// is continuous from one triangle to the next. Each tile at `z = 0`.
    pub fn around(&self, at: Vec3) -> [(Qrz, f32); 3] {
        let q = (INVERSE[0] * at.x as f64 + INVERSE[1] * at.z as f64) / self.radius as f64;
        let r = (INVERSE[2] * at.x as f64 + INVERSE[3] * at.z as f64) / self.radius as f64;
        let (q0, r0) = (q.floor(), r.floor());
        let (fq, fr) = ((q - q0) as f32, (r - r0) as f32);
        let tile = |dq: i32, dr: i32| Qrz { q: q0 as i32 + dq, r: r0 as i32 + dr, z: 0 };
        // The cell between four centres is two triangles, parted by the
        // diagonal whose ends are neighbours.
        if fq + fr <= 1.0 {
            [(tile(0, 0), 1.0 - fq - fr), (tile(1, 0), fq), (tile(0, 1), fr)]
        } else {
            [(tile(1, 1), fq + fr - 1.0), (tile(0, 1), 1.0 - fq), (tile(1, 0), 1.0 - fr)]
        }
    }
}

impl Convert<Vec3,Qrz> for Map {
    fn convert(&self, other: Vec3) -> Qrz {
        let q = (INVERSE[0] * other.x as f64 + INVERSE[1] * other.z as f64) / self.radius as f64;
        let r = (INVERSE[2] * other.x as f64 + INVERSE[3] * other.z as f64) / self.radius as f64;
        let z = other.y as f64 / self.rise as f64;
        qrz::round(q, r, z)
    }
}

impl Convert<Qrz,Vec3> for Map {
    fn convert(&self, other: Qrz) -> Vec3 {
        let x = (FORWARD[0] * other.q as f64 + FORWARD[1] * other.r as f64) * self.radius as f64;
        let z = (FORWARD[2] * other.q as f64 + FORWARD[3] * other.r as f64) * self.radius as f64;
        let y = other.z as f64 * self.rise as f64;
        Vec3 { x: x as f32, y: y as f32, z: z as f32 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three tiles round a point are neighbours of one another, their
    /// shares sum to one and place the point between their centres; a
    /// centre is wholly its own; and a hair either side of a triangle's
    /// edge the two tiles on it hold the same shares.
    #[test]
    fn the_tiles_around_a_point_share_it() {
        let map = Map::new(1.3, 0.8);
        for (x, z) in [(0.2, 0.1), (-3.7, 5.2), (10.01, -4.4), (-0.9, -0.3), (7.5, 7.5)] {
            let at = Vec3::new(x, 0.0, z);
            let around = map.around(at);
            let total: f32 = around.iter().map(|(_, share)| share).sum();
            assert!((total - 1.0).abs() < 1e-5 && around.iter().all(|(_, share)| *share >= 0.0), "{around:?}");
            for (a, _) in around {
                for (b, _) in around {
                    assert!(a.flat_distance(&b) <= 1, "{a:?} and {b:?} do not touch");
                }
            }
            let placed = around.iter().fold(Vec3::ZERO, |sum, (tile, share)| sum + Convert::<Qrz, Vec3>::convert(&map, *tile) * *share);
            assert!((placed - at).length() < 1e-4, "{at:?} placed at {placed:?}");
        }
        let centre = Qrz { q: 4, r: -2, z: 0 };
        let around = map.around(map.convert(centre));
        assert!(around.iter().any(|(tile, share)| *tile == centre && (*share - 1.0).abs() < 1e-5), "{around:?}");
        let (a, b): (Vec3, Vec3) = (map.convert(Qrz { q: 1, r: 0, z: 0 }), map.convert(Qrz { q: 0, r: 1, z: 0 }));
        let (on, across) = (a.lerp(b, 0.3), (a + b).normalize() * 1e-3);
        let share_of = |at: Vec3, tile: Qrz| map.around(at).iter().find(|(t, _)| *t == tile).map_or(0.0, |(_, share)| *share);
        for tile in [Qrz { q: 1, r: 0, z: 0 }, Qrz { q: 0, r: 1, z: 0 }] {
            assert!((share_of(on - across, tile) - share_of(on + across, tile)).abs() < 1e-2, "{tile:?} jumps across the edge");
        }
    }

    #[test]
    fn test_conversion_roundtrip() {
        let coords = [
            Qrz { q: 0, r: 0, z: 0 },
            Qrz { q: 1, r: 0, z: 0 },
            Qrz { q: 0, r: 1, z: 0 },
            Qrz { q: -1, r: 1, z: 0 },
            Qrz { q: 5, r: -3, z: 2 },
            Qrz { q: -10, r: 7, z: -5 },
        ];
        let map = Map::new(1.0, 0.8);
        for &original in &coords {
            let world_pos: Vec3 = map.convert(original);
            let recovered: Qrz = map.convert(world_pos);
            assert_eq!(original, recovered, "roundtrip failed for {original:?}");
        }
    }

    #[test]
    fn test_z_coordinate_affects_y() {
        let map = Map::new(1.0, 0.8);
        let pos_flat: Vec3 = map.convert(Qrz { q: 0, r: 0, z: 0 });
        let pos_elevated: Vec3 = map.convert(Qrz { q: 0, r: 0, z: 5 });
        assert!(pos_elevated.y > pos_flat.y, "higher z should give higher y");
        assert!((pos_elevated.y - pos_flat.y - 5.0 * 0.8).abs() < 0.001, "y difference should equal z * rise");
    }

    #[test]
    fn test_flat_top_q1r0_goes_right() {
        let map = Map::new(1.0, 0.8);
        let pos: Vec3 = map.convert(Qrz { q: 1, r: 0, z: 0 });
        assert!(pos.x > 0.0, "q=1 should have positive x");
    }
}
