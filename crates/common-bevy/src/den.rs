//! A den as it is drawn and walked round: which archetype's model, which
//! seed of it, its turn, and whether its pack was killed. The server and
//! every client read its pieces from the model's own declarations
//! (`common::den`), so both stand the same circles.

use bevy::math::Vec2;
use qrz::Qrz;
use serde::{Deserialize, Serialize};

use common::den::{Model, Piece};
use common::{Content, Cover};

use crate::archetype::EnemyArchetype;

/// How far past its origin a piece that stands no circles reaches, in
/// world units: a clump of reeds, a scatter of bones.
pub const REACH: f32 = 1.0;

/// Tiles past a den's furthest piece its ground stays open: from the
/// camera's height and pitch, a tree nearer than this to its edge hides it.
pub const OPEN: u32 = 4;

/// Tiles past the open ground over which the wood thins back to the
/// world's.
pub const THIN: u32 = 3;

/// A den as drawn, about the centre of the tile its pack stands on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DenLook {
    pub archetype: EnemyArchetype,
    /// Which of its model's seeds it is; wraps
    pub seed: u8,
    /// Its turn about the vertical, a rotation about +y
    pub yaw: f32,
    /// Whether its pack was killed
    pub cleared: bool,
}

impl DenLook {
    /// Its model, none where the assets hold none for its archetype.
    pub fn model(&self) -> Option<&'static Model> {
        Model::find(self.archetype.den_model())
    }

    /// Its pieces, none where it has no model.
    pub fn pieces(&self) -> &'static [Piece] {
        self.model().map_or(&[], |model| model.pieces(self.seed as usize, self.cleared))
    }

    /// How many tiles out from its own the den's ground is cleared, active
    /// or cleared alike: as far as its active pieces reach, each out to its
    /// furthest circle, or [`REACH`] past its origin where it has none.
    pub fn clearing(&self) -> u32 {
        let active = DenLook { cleared: false, ..*self };
        let reach = active
            .pieces()
            .iter()
            .map(|piece| {
                let [x, z] = piece.placed(self.yaw);
                let extent = piece.solid.iter().map(|c| c[0].hypot(c[1]) + c[2]).fold(REACH, f32::max);
                x.hypot(z) + extent
            })
            .fold(0.0, f32::max);
        (reach / (common::grid::HEX_RADIUS * 3f32.sqrt())).ceil() as u32
    }

    /// The circles its pieces stand: each centre from the centre of its
    /// tile in world units along the ground, its radius and its height.
    pub fn circles(&self) -> Vec<(Vec2, f32, f32)> {
        self.pieces()
            .iter()
            .flat_map(|piece| piece.circles(self.yaw))
            .map(|(centre, radius, height)| (Vec2::from(centre), radius, height))
            .collect()
    }
}

/// Every tile of the ground the den on `at` clears or thins, each with
/// the ring it lies on round the den's own tile.
pub fn cleared_ground(at: Qrz, look: &DenLook) -> impl Iterator<Item = (Qrz, u32)> {
    let home = Qrz { z: 0, ..at };
    (0..=look.clearing() + OPEN + THIN).flat_map(move |k| home.ring(k).into_iter().map(move |tile| (tile, k)))
}

/// What a den leaves of `stood`, tile `(q, r)`'s cover before it, `ring`
/// tiles out from the den's own where its ground stays open out to
/// `open`: no growth and no boulder there, then each kept by its own
/// roll, the more the further out, all of them past the thinning. What
/// players left on the tile stays.
pub fn cleared_cover(stood: Cover, (q, r): (i32, i32), ring: u32, open: u32) -> Cover {
    let cut = 1.0 - ring.saturating_sub(open) as f64 / (THIN + 1) as f64;
    let cleared = stood.filled().filter(|&(site, _)| common::cover::roll(q, r, site) < cut).fold(stood, |cover, (site, _)| cover.with(site, Content::Empty));
    let sites = common::SITES.len();
    stood.boulders().filter(|&k| common::cover::roll(q, r, sites + k) < cut).fold(cleared, |cover, k| cover.without_boulder(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every archetype's den has a model, solid where it stands.
    #[test]
    fn every_archetype_dens_in_a_model_it_walks_round() {
        for archetype in EnemyArchetype::ALL {
            let look = DenLook { archetype, seed: 0, yaw: 0.0, cleared: false };
            assert!(look.model().is_some(), "{archetype:?}");
            assert!(!look.circles().is_empty(), "{archetype:?}");
        }
    }

    /// Turning a den turns its circles with it, about its own centre.
    #[test]
    fn a_den_turns_its_circles_about_its_centre() {
        let look = DenLook { archetype: EnemyArchetype::Defender, seed: 1, yaw: 0.0, cleared: false };
        let turned = DenLook { yaw: 1.0, ..look };
        for ((a, ra, _), (b, rb, _)) in look.circles().into_iter().zip(turned.circles()) {
            assert!((a.length() - b.length()).abs() < 1e-4);
            assert_eq!(ra, rb);
        }
    }

    /// A den's open ground holds nothing, the wood past its thinning is the
    /// world's own, and between them it thins out the further it lies.
    #[test]
    fn a_dens_ground_opens_then_thins_back_into_the_wood() {
        let wood = common::Cover::NONE.with(0, common::Content::Pine).with(1, common::Content::Deciduous).with(2, common::Content::Brush).with_rock(common::Rock::Limestone);
        let open = 6;
        let kept = |ring: u32| -> usize {
            (0..400).map(|q| cleared_cover(wood, (q, -q / 2), ring, open).filled().count()).sum()
        };
        assert_eq!(cleared_cover(wood, (3, 4), open, open), common::Cover::NONE.with_rock(common::Rock::Limestone));
        assert_eq!(cleared_cover(wood, (3, 4), open + THIN + 1, open), wood);
        let thinning: Vec<usize> = (open..=open + THIN + 1).map(kept).collect();
        assert!(thinning.windows(2).all(|w| w[0] <= w[1]), "{thinning:?}");
    }
}
