//! Nearest-neighbour lookups over every entity with a `Loc`: an R-tree
//! resource kept by component hooks and a `Changed<Loc>` system, measured
//! in Hexhattan — hex distance in the axial plane plus the z gap.

use bevy::{
    ecs::{
        lifecycle::HookContext,
        world::DeferredWorld
    },
    prelude::*
};
use rstar::{DefaultParams, Point, PointDistance, RTree, RTreeObject, AABB};

use crate::components::*;
pub struct NNTreePlugin;

impl Plugin for NNTreePlugin {
    fn build(&self, app: &mut App) {
        let nntree = NNTree(RTree::new());
        app.insert_resource(nntree)
            .add_systems(Update, update)
        ;
    }
}

#[derive(Clone, Component, Copy, Eq, PartialEq)]
#[component(on_add = on_add)]
#[component(on_remove = on_remove)]
pub struct NearestNeighbor {
    pub ent: Entity,
    pub loc: Loc,
}

impl NearestNeighbor {
    pub fn new(ent: Entity, loc: Loc) -> Self {
        NearestNeighbor { ent, loc }
    }

    /// Whether it stands within `tiles` of `loc`, as the tree measures.
    pub fn within_tiles(&self, loc: &Loc, tiles: i64) -> bool {
        self.distance_2(loc) <= tiles * tiles
    }
}

fn on_add(mut world: DeferredWorld, context: HookContext) {
    let Some(&nn) = world.get::<NearestNeighbor>(context.entity) else { unreachable!() };
    world.resource_mut::<NNTree>().insert(nn);
}

fn on_remove(mut world: DeferredWorld, context: HookContext) {
    let Some(&nn) = world.get::<NearestNeighbor>(context.entity) else { unreachable!() };
    world.resource_mut::<NNTree>().remove(&nn);
}

#[derive(Deref, DerefMut, Resource)]
pub struct NNTree(RTree<NearestNeighbor, DefaultParams>);

impl NNTree {
    /// Every entry within `tiles` of `loc` as the tree measures, Hexhattan.
    /// The tree takes its radius squared (`distance_2`), so it is squared
    /// once here and no caller hands it a squared one. It passes over what
    /// lies too far by the straight line between axial coordinates, which
    /// where q and r part ways is up to √2 times the hex distance: so it is
    /// searched that much wider, and what it finds is measured.
    pub fn within_tiles(&self, loc: Loc, tiles: i64) -> impl Iterator<Item = &NearestNeighbor> + '_ {
        self.locate_within_distance(loc, 2 * tiles * tiles).filter(move |nn| nn.within_tiles(&loc, tiles))
    }

    /// Create an empty NNTree for testing purposes
    #[cfg(test)]
    pub fn new_for_test() -> Self {
        NNTree(RTree::new())
    }
}

pub fn update(
    mut query: Query<(&Loc, &mut NearestNeighbor), Changed<Loc>>,
    mut nntree: ResMut<NNTree>,
) {
    for (&loc, mut nn) in &mut query {
        nntree.remove(&nn);
        nn.loc = loc;
        nntree.insert(*nn);
    }
}

impl RTreeObject for NearestNeighbor {
    type Envelope = AABB<Loc>;

    fn envelope(&self) -> Self::Envelope {
        AABB::from_point(self.loc)
    }
}

impl PointDistance for NearestNeighbor {
    fn distance_2(
        &self,
        point: &<Self::Envelope as rstar::Envelope>::Point,
    ) -> <<Self::Envelope as rstar::Envelope>::Point as rstar::Point>::Scalar {
        let sq = self.loc.q as i64;
        let sr = self.loc.r as i64;
        let sz = self.loc.z as i64;
        let pq = point.q as i64;
        let pr = point.r as i64;
        let pz = point.z as i64;
        let self_s = -sq - sr;
        let point_s = -pq - pr;
        let dist = [
            (sq - pq).abs(),
            (sr - pr).abs(),
            (self_s - point_s).abs()
        ].into_iter().max().unwrap() + (sz - pz).abs();
        dist * dist
    }
}

impl Point for Loc {
    // i64 prevents overflow in rstar's internal AABB area/distance calculations
    // (multiplies dimension spans together — overflows i32 when entities span large maps)
    type Scalar = i64;
    const DIMENSIONS: usize = 3;

    fn generate(mut generator: impl FnMut(usize) -> Self::Scalar) -> Self {
        Loc::from_qrz(generator(0) as i32, generator(1) as i32, generator(2) as i32)
    }

    fn nth(&self, index: usize) -> Self::Scalar {
        match index {
            0 => self.q as i64,
            1 => self.r as i64,
            2 => self.z as i64,
            _ => unreachable!(),
        }
    }

    fn nth_mut(&mut self, _index: usize) -> &mut Self::Scalar {
        unimplemented!("nth_mut not supported for Loc - rstar doesn't need it for queries")
    }
}

#[cfg(test)]
mod tests {
    use qrz::Qrz;

    use super::*;

    /// Whatever stands within so many tiles is found, whichever way it lies,
    /// and nothing further off is.
    #[test]
    fn what_is_within_a_radius_is_found_on_every_bearing() {
        let here = Qrz { q: 40, r: -7, z: 3 };
        let mut tree = NNTree::new_for_test();
        let mut stood = Vec::new();
        for radius in 0..=9 {
            for tile in here.ring(radius) {
                for z in [-1, 0, 2] {
                    let loc = Loc::new(Qrz { z: here.z + z, ..tile });
                    tree.insert(NearestNeighbor::new(Entity::from_raw_u32(stood.len() as u32 + 1).unwrap(), loc));
                    stood.push(radius as i64 + z.abs() as i64);
                }
            }
        }
        for tiles in 0..=9 {
            let found = tree.within_tiles(Loc::new(here), tiles).count();
            assert_eq!(found, stood.iter().filter(|&&off| off <= tiles).count(), "within {tiles}");
        }
    }
}
