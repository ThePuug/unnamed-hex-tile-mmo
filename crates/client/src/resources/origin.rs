//! The floating origin the world is drawn about. Positions are exact as a
//! tile and an offset, but a world vector tens of thousands of units out
//! keeps only millimetres, and an actor whose joints move by less than
//! that shakes on screen. So every rendered `Transform` is world minus the
//! origin, a tile near the player, computed from the tile difference so
//! nothing large is ever subtracted from anything large. The physics, the
//! map and the wire stay in world coordinates. The origin lies on the sea's
//! plane, so a rendered height is a world height: the terrain shader reads
//! its elevation and the sea its level from the position as rendered.

use bevy::{math::DVec3, prelude::*};
use qrz::{Convert, Qrz};

use common_bevy::components::position::{Position, VisualPosition};
use common_bevy::resources::map::Map;

/// Tiles the player may stray from the origin before it follows them.
/// Well inside the distance at which a float step beneath the player
/// would show, and far enough that a shift is rare.
pub const REBASE_TILES: i32 = 256;

/// The tile the world is drawn about, at `z = 0`, and its world vector.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct RenderOrigin {
    tile: Qrz,
    world: Vec3,
}

impl Default for RenderOrigin {
    fn default() -> Self {
        Self { tile: Qrz::default(), world: Vec3::ZERO }
    }
}

impl RenderOrigin {
    pub fn tile(&self) -> Qrz {
        self.tile
    }

    /// The origin's world vector: what a rendered position is short of its
    /// world position.
    pub fn world_vec(&self) -> Vec3 {
        self.world
    }

    /// Where `position` is drawn: its tile taken relative to the origin's
    /// before either becomes a vector, so the result is exact however far
    /// out the world is.
    pub fn render(&self, map: &Map, position: &Position) -> Vec3 {
        self.render_tile(map, position.tile) + position.offset
    }

    /// Where the centre of `tile` is drawn.
    pub fn render_tile(&self, map: &Map, tile: Qrz) -> Vec3 {
        map.convert(tile - self.tile)
    }

    /// The tile under a rendered point: the tile it is over relative to the
    /// origin, added to the origin's, so the lookup is exact however far
    /// out the world is.
    pub fn tile_at(&self, map: &Map, render: Vec3) -> Qrz {
        self.tile + map.convert(render)
    }

    /// The world vector of a rendered one, in doubles, whose steps far out
    /// are finer than any seen: for what holds its place in the world and is
    /// laid by where that comes in something that repeats.
    pub fn world_exact(&self, map: &Map, render: Vec3) -> DVec3 {
        let (q, r, radius) = (self.tile.q as f64, self.tile.r as f64, map.radius() as f64);
        DVec3::new(1.5 * radius * q, 0.0, 3f64.sqrt() * radius * (r + q / 2.0)) + render.as_dvec3()
    }

    /// The world vector of a rendered one, for the map.
    pub fn world(&self, render: Vec3) -> Vec3 {
        render + self.world
    }

    /// Moves the origin to the column of `tile`. Returns the vector every
    /// rendered transform and visual must move by, exact as a tile
    /// difference.
    pub fn rebase(&mut self, map: &Map, tile: Qrz) -> Vec3 {
        let tile = Qrz { z: 0, ..tile };
        let shift: Vec3 = map.convert(self.tile - tile);
        self.tile = tile;
        self.world = map.convert(tile);
        shift
    }
}

/// A root that is not of the world: the render origin leaves it where it
/// stands. The closeup's stage is one — the player drawn on a layer of its
/// own, far under the world; shifted with the world it would stand far from
/// the origin, and the figure's joints would step on the float grid there.
#[derive(Component)]
pub struct OffWorld;

/// Keeps the origin near the actor the client sees as (`Viewed`): when its
/// tile is more than `REBASE_TILES` from it, the origin moves there and every rendered
/// root transform, every visual and every number risen from an actor shifts
/// by the difference in one pass, before anything reads them this frame. UI
/// roots, the overlay camera and
/// [`OffWorld`] roots are not of the world and stay.
pub fn rebase_origin(
    mut origin: ResMut<RenderOrigin>,
    map: Res<Map>,
    player: Query<&Position, With<crate::components::Viewed>>,
    mut roots: Query<&mut Transform, (Without<ChildOf>, Without<Node>, Without<Camera2d>, Without<OffWorld>)>,
    mut visuals: Query<&mut VisualPosition>,
    mut risen: Query<&mut crate::components::FloatingText>,
) {
    let Ok(position) = player.single() else { return };
    if position.tile.flat_distance(&origin.tile()) <= REBASE_TILES {
        return;
    }
    let shift = origin.rebase(&map, position.tile);
    for mut transform in &mut roots {
        transform.translation += shift;
    }
    for mut visual in &mut visuals {
        visual.shift(shift);
    }
    for mut text in &mut risen {
        text.at += shift;
    }
    info!("Render origin moved to {:?}", origin.tile());
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::components::behaviour::PlayerControlled;
    use crate::components::Viewed;

    fn map() -> Map {
        Map::new(qrz::Map::new(1.0, 0.8))
    }

    /// Far out, a step smaller than a float of the world holds is still one
    /// step in doubles, and the two vectors are the same place.
    #[test]
    fn a_world_place_in_doubles_moves_with_every_step() {
        let map = map();
        let mut origin = RenderOrigin::default();
        origin.rebase(&map, Qrz { q: 4_000_000, r: -9_000_000, z: 0 });
        let (at, step) = (Vec3::new(3.0, 1.0, -2.0), Vec3::new(1e-3, 0.0, 0.0));
        let moved = origin.world_exact(&map, at + step) - origin.world_exact(&map, at);
        assert!((moved.x - 1e-3).abs() < 1e-6, "moved {moved}");
        assert_eq!(origin.world(at + step), origin.world(at), "a float of the world is past telling it");
        assert!((origin.world_exact(&map, at).as_vec3() - origin.world(at)).length() < 4.0);
    }

    /// The viewed actor far from the origin moves it: the world's roots and visuals
    /// shift so nothing drawn moves, and a root that is not of the world
    /// stays where it stands.
    #[test]
    fn a_rebase_moves_the_world_and_leaves_the_stage() {
        let mut app = App::new();
        app.insert_resource(map());
        app.init_resource::<RenderOrigin>();
        app.add_systems(Update, rebase_origin);
        let tile = Qrz { q: 40_000, r: -9_000, z: 12 };
        let player = app.world_mut().spawn((Viewed, Position::at_tile(tile), Transform::default())).id();
        let ground = app.world_mut().spawn(Transform::from_translation(Vec3::new(3.0, 1.0, -2.0))).id();
        let stage = app.world_mut().spawn((OffWorld, Transform::from_translation(Vec3::new(0.0, -2000.0, 0.0)))).id();
        app.update();
        let origin = *app.world().resource::<RenderOrigin>();
        assert_eq!(origin.tile(), Qrz { z: 0, ..tile });
        let shift: Vec3 = map().convert(Qrz { q: -tile.q, r: -tile.r, z: 0 });
        assert_eq!(app.world().get::<Transform>(player).unwrap().translation, shift);
        assert_eq!(app.world().get::<Transform>(ground).unwrap().translation, Vec3::new(3.0, 1.0, -2.0) + shift);
        assert_eq!(app.world().get::<Transform>(stage).unwrap().translation, Vec3::new(0.0, -2000.0, 0.0));
    }

    /// The origin follows the viewed actor, whoever else plays near it.
    #[test]
    fn the_origin_follows_the_viewed_actor_among_other_players() {
        let mut app = App::new();
        app.insert_resource(map());
        app.init_resource::<RenderOrigin>();
        app.add_systems(Update, rebase_origin);
        let tile = Qrz { q: 40_000, r: -9_000, z: 12 };
        app.world_mut().spawn((Viewed, Position::at_tile(tile), Transform::default()));
        app.world_mut().spawn((PlayerControlled, Position::at_tile(Qrz { q: 40_002, ..tile }), Transform::default()));
        app.world_mut().spawn((PlayerControlled, Position::at_tile(Qrz { q: -5, r: 3, z: 0 }), Transform::default()));
        app.update();
        assert_eq!(app.world().resource::<RenderOrigin>().tile(), Qrz { z: 0, ..tile });
    }

    /// Far from the world's origin a rendered position keeps the offset's
    /// precision: two positions a hair apart render a hair apart, where the
    /// world vectors of both would round to the same float step.
    #[test]
    fn a_rendered_position_keeps_its_precision_far_out() {
        let map = map();
        let tile = Qrz { q: -58244, r: 5068, z: 507 };
        let mut origin = RenderOrigin::default();
        origin.rebase(&map, Qrz { q: tile.q + 3, r: tile.r - 2, z: tile.z });
        let a = Position::new(tile, Vec3::new(0.25, 0.8, -0.4));
        let b = Position { offset: a.offset + Vec3::new(0.0006, 0.0, 0.0), ..a };
        let (ra, rb) = (origin.render(&map, &a), origin.render(&map, &b));
        assert!((rb.x - ra.x - 0.0006).abs() < 1e-6, "rendered {} apart", rb.x - ra.x);
        let world = |position: &Position| map.convert(position.tile) + position.offset;
        assert_eq!(world(&a).x, world(&b).x, "the world vectors cannot tell them apart");
        assert!(ra.xz().length() < 20.0, "drawn near the origin: {ra}");
        assert_eq!(ra.y, world(&a).y, "a rendered height is a world height");
    }

    /// A rebase moves the origin and reports the shift that keeps every
    /// rendered position where it was: render before equals render after
    /// plus the shift, and the origin's world vector is the new tile's.
    #[test]
    fn a_rebase_shifts_everything_by_the_tile_difference() {
        let map = map();
        let mut origin = RenderOrigin::default();
        origin.rebase(&map, Qrz { q: 100, r: 40, z: 3 });
        let position = Position::new(Qrz { q: 130, r: 35, z: 5 }, Vec3::new(-0.3, 0.1, 0.7));
        let before = origin.render(&map, &position);
        let shift = origin.rebase(&map, Qrz { q: 128, r: 36, z: 5 });
        let after = origin.render(&map, &position);
        assert!((before + shift - after).length() < 1e-5, "{before} + {shift} != {after}");
        let world: Vec3 = map.convert(Qrz { q: 128, r: 36, z: 0 });
        assert_eq!(origin.world_vec(), world, "the origin lies on the sea's plane");
        let stood: Vec3 = map.convert(position.tile);
        assert!((origin.world(after) - (stood + position.offset)).length() < 1e-2);
    }
}
