//! Movement physics as pure functions: a position, a heading, the held
//! keys and a duration in; a position, heading, turn clock and airborne
//! state out.
//!
//! The result does not depend on how a duration is split across calls.
//! Every sub-step is linear in time and the ground height is a function of
//! position, so a client replaying its inputs and a server applying them as
//! they arrive reach the same place. Anything added here must keep that:
//! no per-call smoothing, no per-step constants that are not scaled by `dt`.

use bevy::prelude::*;
use common::grid::{walked, RISE};
use qrz::{Convert, Qrz};

use crate::{
    components::{
        entity_type::{decorator::*, EntityType},
        heading::Heading,
        position::Position,
        Air, Loc,
    },
    components::status::Status,
    plugins::nntree::NNTree,
    resources::map::Map,
    settings::{Setting, Settings},
};

/// Gravity: how fast a fall gathers speed, in world units per millisecond
/// squared. A fall must outrun a walk down any slope or an entity that
/// leaves the ground on a hillside floats to its foot, and a slope's
/// descent has no bound, so no constant fall speed does. Stated in levels:
/// a slope is so many levels a tile, and a fall through a level takes the
/// same time however tall a level stands.
pub const GRAVITY: f32 = 2.5e-5 * RISE;

/// The fastest a fall drops, in world units per millisecond: gravity
/// gathers speed to it and no further. Stated in levels, as [`GRAVITY`]
/// is, and well past a walk down any slope a tile may be entered from.
pub const TERMINAL_SPEED: f32 = 0.04 * RISE;

/// A jump's ascent: its speed in world units per millisecond, held for
/// `JUMP_DURATION_MS`, then the fall. A jump climbs one level more than a
/// step does: a ledge two levels up, never three.
pub const JUMP_ASCENT: f32 = 0.025;

/// Jump duration in milliseconds
pub const JUMP_DURATION_MS: i16 = 125;

/// How fast a glide sinks, in world units per millisecond
/// (`Setting::GlideSink`).
fn glide_sink(settings: &Settings) -> f32 {
    settings.share(Setting::GlideSink) * RISE / 1000.0
}

/// What a press of the jump key makes of `air`, once, as the input that
/// carries it opens: a jump from the ground, and in the air a glider
/// opened, a jump's ascent ending there, or let go for a fall. The fall
/// begins at the age gravity has gathered the glide's sink by, so the drop
/// carries on from the speed it had. A rider that opens a glider gets off
/// its horse to: `status` is left as the press leaves the actor, for this
/// input and every one after it.
pub fn press(air: Air, status: &mut Status, settings: &Settings) -> Air {
    match air {
        Air::Grounded => Air::Rising(JUMP_DURATION_MS),
        Air::Rising(_) | Air::Falling(_) => {
            status.mounted = false;
            Air::Gliding
        }
        Air::Gliding => Air::Falling((glide_sink(settings) / GRAVITY) as i16),
    }
}

/// Longest sub-step in milliseconds. Bounds how far a step can carry
/// before blocking and landing are checked again.
pub const PHYSICS_TIMESTEP_MS: i16 = 125;

/// Base movement speed in world units per millisecond
pub const MOVEMENT_SPEED: f32 = 0.0075;

/// The share of its speed an entity keeps backing away: less than it runs,
/// so fleeing what it faces costs the turn to run from it.
pub const BACK_PACE: f32 = 0.35;

/// Keeps the burden effect on every entity whose bag weighs past the limit:
/// on the server for every player, on the client for its own, whose bag it
/// holds. A remote entity's comes with its intent.
pub fn update_burden(
    mut commands: Commands,
    settings: Res<Settings>,
    mut bags: Query<(Entity, Ref<crate::components::equipment::Inventory>, Option<&mut Status>)>,
) {
    for (ent, bag, status) in &mut bags {
        if !bag.is_changed() && !settings.is_changed() {
            continue;
        }
        let burden = bag.is_burdened(&settings);
        match status {
            Some(mut status) => { if status.burden != burden { status.burden = burden; } }
            None if burden => { commands.entity(ent).insert(Status { burden, ..default() }); }
            None => {}
        }
    }
}

/// Milliseconds of input time between steps of a held turn key at whole
/// pace, and the least time between any two steps: a tap after a rest turns
/// at once, and a hammered key turns no faster than a held one. A turn pace
/// scales it ([`turn_interval_ms`]). Longer than a tap is held, or a tap
/// turns two steps.
pub const TURN_REPEAT_MS: u16 = 150;

/// Milliseconds between steps of a held turn at `pace`, the share of its
/// turn an actor's status effects leave it ([`Status::turn_pace`]): a slowed
/// actor turns as much slower as it walks. None at no pace, a root or a
/// hold, which leave it no turning. Never longer than [`TURN_RESTED_MS`].
pub fn turn_interval_ms(pace: f32) -> Option<u16> {
    (pace > 0.0).then(|| (TURN_REPEAT_MS as f32 / pace).round().clamp(1.0, TURN_RESTED_MS as f32) as u16)
}

/// The turn clock of an actor long at rest, and the most it counts to: past
/// every interval, so a tap after a rest steps at once at any pace, though
/// the slow landed during the rest. The longest `dt` the physics takes.
pub const TURN_RESTED_MS: u16 = i16::MAX as u16;

/// Maximum entity count per tile before considering it solid
pub const MAX_ENTITIES_PER_TILE: usize = 7;

/// The fullness at which a tile refuses entry: more than half its
/// [`common::TILE_SLOTS`] held by solid things, so two trees close it.
pub const COVER_FULL: u8 = 4;

/// The fullness a walker crosses at full pace: one tree's slots.
pub const COVER_FREE: u8 = 2;

/// A walker's pace through a tile as a share of full, by the tile's
/// fullness: [`COVER_FREE`] costs nothing, and from there the pace eases
/// to `Setting::ThicketPace` one short of full. Full is refused in
/// [`is_tile_blocked`], never slowed to nothing.
pub fn pace(fullness: u8, settings: &Settings) -> f32 {
    let span = COVER_FULL - 1 - COVER_FREE;
    let n = fullness.saturating_sub(COVER_FREE).min(span) as f32;
    1.0 - n / span as f32 * (1.0 - settings.share(Setting::ThicketPace))
}

/// Whether the solid things on the tile at `floor` fill it, so nothing
/// walks in.
pub fn is_full(map: &Map, floor: Qrz) -> bool {
    map.cover_on(floor).fullness() >= COVER_FULL
}

/// How far a fall `fallen_ms` old drops over its next `dt` milliseconds:
/// the integral of the speed gravity has built up to [`TERMINAL_SPEED`], so
/// a fall sliced any way drops the same.
pub fn fall(fallen_ms: f32, dt: f32) -> f32 {
    let gathering = (TERMINAL_SPEED / GRAVITY - fallen_ms).clamp(0.0, dt);
    GRAVITY * (fallen_ms * gathering + gathering * gathering / 2.0) + TERMINAL_SPEED * (dt - gathering)
}

/// How long a fall `fallen_ms` old takes to drop `height` more, in
/// milliseconds.
pub fn fall_time(height: f32, fallen_ms: f32) -> f32 {
    let height = height.max(0.0);
    let gathering = (TERMINAL_SPEED / GRAVITY - fallen_ms).max(0.0);
    let gathered = fall(fallen_ms, gathering);
    if height > gathered {
        return gathering + (height - gathered) / TERMINAL_SPEED;
    }
    let v = GRAVITY * fallen_ms;
    ((v * v + 2.0 * GRAVITY * height).sqrt() - v) / GRAVITY
}

/// World height of the standing level over `floor`: one z-level up.
pub fn standing_y(floor: Qrz, map: &Map) -> f32 {
    let standing: Vec3 = map.convert(Qrz { z: floor.z + 1, ..floor });
    standing.y
}

/// Height of the terrain surface under `world_xz`, standing on `floor` — the
/// same fan surface the mesh draws (`surface::surface_y`), so an entity's
/// feet stay on what is rendered, across tile edges and up to a cliff's
/// face. Whether a tile may be entered is decided on tile z elsewhere; this
/// only says how high the ground is. The point is a world vector, so the
/// sample is as exact as that vector; the walk uses [`surface_y_from`].
pub fn surface_y(world_xz: Vec2, floor: Qrz, map: &Map) -> f32 {
    let floor_centre: Vec3 = map.convert(floor);
    floor_centre.y + surface_y_from(floor, world_xz - floor_centre.xz(), floor, map)
}

/// The surface's height over the level of `tile`, under a point given as
/// `xz` from that tile's centre: the walk's frame. Every height and
/// distance is taken as a difference from `tile`, so the sample is exact
/// however far out, or up, the tile is.
pub fn surface_y_from(tile: Qrz, xz: Vec2, floor: Qrz, map: &Map) -> f32 {
    let floor_centre: Vec3 = map.convert(floor - tile);
    let from = |g: common::grid::Ground| common::grid::Ground { z: g.z - tile.z, ..g };
    let own = map.ground_of(floor);
    // Beside it, each column's tile that one standing on the floor has
    // to do with: the ground it runs on into, or the wall it meets.
    let beside = |q: i32, r: i32| map.stood(Qrz { q, r, z: floor.z + 1 }).map(|tile| from(map.ground_of(tile)));
    crate::surface::surface_y(xz, (floor.q, floor.r), from(own), floor_centre, beside)
}

/// The water's surface at the middle of the tile `floor` as a height over
/// the level of `tile`, where it is drawn (`surface::water_under`); None
/// where it is dry. What is read for the tile: whether it floats a body,
/// how deep it is waded.
fn water_y_from(tile: Qrz, floor: Qrz, map: &Map) -> Option<f32> {
    map.water_over(floor).map(|w| crate::surface::height_y(crate::surface::water_under(w.above(tile.z), -(tile.z as f32))))
}

/// The water's surface under a point given as `xz` from the centre of
/// `tile`, over `floor`, as a height over the level of `tile`: the fan the
/// water's mesh draws, its corners met between the tiles' waters by the
/// corner rule as the ground's are, so a body rides a river's slope where
/// it is drawn. None where `floor` is dry.
pub fn water_y_under(tile: Qrz, xz: Vec2, floor: Qrz, map: &Map) -> Option<f32> {
    let from = |g: common::grid::Ground| common::grid::Ground { z: g.z - tile.z, ..g };
    let own = from(map.water_over(floor)?).above(0);
    let floor_centre: Vec3 = map.convert(floor - tile);
    let y = |z: f32| crate::surface::height_y(crate::surface::water_under(z, -(tile.z as f32)));
    let corners = crate::surface::cell_corner_zs((floor.q, floor.r), |q, r| map.water_through_at(q, r).map(from));
    Some(crate::surface::fan_height(xz, floor_centre.xz(), common::grid::HEX_RADIUS, y(own), corners.map(|z| y(z.unwrap_or(own)))))
}

/// The height an actor whose body floats at `draft` is held at over the
/// level of `tile`, at `xz` from that tile's centre, over `floor`: the
/// surface, or where the water stands more than its draft over it, the
/// water less its draft, its waterline on the water's surface. Water is a
/// floor to a body it floats, and walked through by one it does not.
pub fn support_y_from(tile: Qrz, xz: Vec2, floor: Qrz, draft: f32, map: &Map) -> f32 {
    let ground = surface_y_from(tile, xz, floor, map);
    water_y_under(tile, xz, floor, map).map_or(ground, |water| ground.max(water - draft))
}

/// The height [`support_y_from`] holds an actor at, at the world point
/// `world_xz` over `floor`, as [`surface_y`] is to [`surface_y_from`].
pub fn support_y(world_xz: Vec2, floor: Qrz, draft: f32, map: &Map) -> f32 {
    let floor_centre: Vec3 = map.convert(floor);
    floor_centre.y + support_y_from(floor, world_xz - floor_centre.xz(), floor, draft, map)
}

/// Whether the water over `floor` stands deeper than `draft` over its
/// level, so a body that floats at `draft` swims there.
pub fn floats(floor: Qrz, draft: f32, map: &Map) -> bool {
    water_y_from(floor, floor, map).is_some_and(|water| water - draft > map.rise())
}

/// Whether an actor at `position`, whose body floats at `draft`, is held up
/// by the water there rather than the ground: it swims, and in the air it
/// is over water that will take it back.
pub fn swimming(position: Position, draft: f32, map: &Map) -> bool {
    let here: Qrz = position.tile + map.convert(position.offset);
    map.stood(here).is_some_and(|floor| {
        let xz = position.offset.xz();
        support_y_from(position.tile, xz, floor, draft, map) > surface_y_from(position.tile, xz, floor, map)
    })
}

/// The level an actor whose body floats at `draft` stands at over `floor`,
/// for what it may enter and where it falls: the floor's own, or where the
/// water floats it, the highest level the water's surface covers, so a
/// bank one level above that is walked out onto and one two above is
/// jumped.
fn standing_level(floor: Qrz, draft: f32, map: &Map) -> i32 {
    match map.water_over(floor) {
        Some(w) if floats(floor, draft, map) => floor.z.max(crate::surface::water_z(w.z).floor() as i32),
        _ => floor.z,
    }
}

/// A walker's pace through the water over `floor`, as a share of its pace
/// on land, for a body that floats at `draft`: it eases from whole on dry
/// ground as the water deepens over the tile's level, to
/// `Setting::SwimPace` where the body floats. Read for the tile, as its
/// fullness is.
pub fn wading(floor: Qrz, draft: f32, settings: &Settings, map: &Map) -> f32 {
    let depth = water_y_from(floor, floor, map).map_or(0.0, |water| water - map.rise());
    1.0 - (1.0 - settings.share(Setting::SwimPace)) * (depth / draft).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, Debug)]
pub struct MovementInput {
    pub position: Position,
    /// The facing, and the direction a forward move travels along.
    pub heading: Heading,
    pub moving: bool,
    /// The move travels opposite the heading, at [`BACK_PACE`].
    pub back: bool,
    /// Bearings the heading steps per repeat: -1 counter-clockwise, 0, 1
    /// clockwise.
    pub turn: i8,
    /// Milliseconds since the heading last stepped, at most
    /// [`TURN_RESTED_MS`]: it counts on at any pace, a root's included, so
    /// the first turn after a rest at least the interval at its pace
    /// ([`turn_interval_ms`]) steps at once.
    pub since_step_ms: u16,
    pub airtime: Air,
    /// Its own speed, in world units per millisecond, before its pace
    pub movement_speed: f32,
    /// The share of its speed its status effects leave it
    /// ([`Status::pace_of`]); it scales the walk
    pub pace: f32,
    /// The share of its turn its status effects leave it
    /// ([`Status::turn_pace_of`]); it scales the turn clock
    pub turn_pace: f32,
    /// Whether the walker is a player's pill, which goes round the
    /// footprints of what stands in a tile; anything else walks through
    /// them, and only a tile's own rules stop it.
    pub collides: bool,
    /// How deep water must stand to float it, in world units
    /// ([`ActorIdentity::draft`](crate::components::entity_type::actor::ActorIdentity::draft)):
    /// shallower it wades, deeper it swims on the surface. Infinite for a
    /// body that never floats.
    pub draft: f32,
    /// The settings in force, the same on the server and every client:
    /// the paces an admin may change (`common::settings::Subject::Travel`)
    pub settings: Settings,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovementOutput {
    pub position: Position,
    pub heading: Heading,
    pub since_step_ms: u16,
    pub airtime: Air,
}

/// The levels a step from over `here_floor` onto `next_floor` passes
/// between, for a body that floats at `draft`: each the one it stands at
/// there ([`standing_level`]). None where either has no floor.
fn levels(here_floor: Option<Qrz>, next_floor: Option<Qrz>, draft: f32, map: &Map) -> Option<(i32, i32)> {
    Some((standing_level(here_floor?, draft, map), standing_level(next_floor?, draft, map)))
}

/// Whether what stands in `next` keeps out feet `y` over the level of
/// `tile`: a solid decorator with no floor, a tile at its entity capacity,
/// or a full tile that is [`closed`] to them.
fn barred(tile: Qrz, here_floor: Option<Qrz>, next: Qrz, next_floor: Option<Qrz>, y: f32, map: &Map, nntree: &NNTree) -> bool {
    let solid = match map.get(next) {
        Some(EntityType::Decorator(Decorator { is_solid, .. })) => is_solid,
        _ => nntree.locate_all_at_point(&Loc::new(next)).count() >= MAX_ENTITIES_PER_TILE,
    };
    (solid && next_floor.is_none()) || next_floor.is_some_and(|floor| is_full(map, floor) && closed(tile, here_floor, floor, y, map))
}

/// Whether the full tile at `floor` is closed to feet `y` over the level of
/// `tile`, come from `from`: while anything in it stands higher than they
/// are. What is built closes it at any height. One already in a full tile,
/// come down into it from above, is kept from the next only by what it
/// meets there, or it could never leave.
fn closed(tile: Qrz, from: Option<Qrz>, floor: Qrz, y: f32, map: &Map) -> bool {
    let cover = map.cover_on(floor);
    let within = from.is_some_and(|from| is_full(map, from));
    (0..common::TILE_SLOTS as usize)
        .filter(|&k| cover.content(k).is_solid() && cover.content(k) != common::Content::Spanned)
        .any(|k| Footprint::of(tile, floor, k, map).is_none_or(|stands| !within && stands.top(tile, map) > y + FOOTING))
}

/// Whether a step from the tile over `here_floor` may land in `next`, for an
/// entity whose feet stand `y` over the level of `tile`, the tile its walk
/// is measured from, and whose body floats at `draft`. The edge between the
/// two is judged by [`walked`], each tile's level the one it stands at
/// there ([`standing_level`]): a step up an edge that is no walk is
/// refused from below the height the walker would stand at there, which
/// only one that has left the ground reaches; a step down is never
/// refused, and is a fall. Refused too by what [`barred`] names.
/// Water never refuses a step: it is waded or swum.
pub fn is_tile_blocked(
    tile: Qrz,
    here_floor: Option<Qrz>,
    next: Qrz,
    y: f32,
    draft: f32,
    map: &Map,
    nntree: &NNTree,
) -> bool {
    let next_floor = map.stood(next);
    let cliff = levels(here_floor, next_floor, draft, map).is_some_and(|(here, there)| !walked(here, there) && there > here && y < (there + 1 - tile.z) as f32 * map.rise());
    cliff || barred(tile, here_floor, next, next_floor, y, map, nntree)
}

/// How far short of a refused face a walk stops, in world units: a hair, so
/// the position still converts to its own tile and never the refused one. A
/// distance from the face, not per step, so the stop is the same however
/// the time is sliced.
const FACE_MARGIN: f32 = 0.01;

/// How near a refused face a walk may cross into the tile it bounds: under
/// [`FACE_MARGIN`], which a slide along a wall keeps from it and so from
/// the next tile's face with it at the wall's end, so a walk still rounds
/// the end.
const PINCH: f32 = FACE_MARGIN / 2.0;

/// Faces one walk may meet. A sub-step crosses at most a tile or two,
/// mounted, so a few crossings and slides cover it.
const FACES_PER_WALK: usize = 16;

/// What a walk came to: how far it moved in the ground plane, and where a
/// grounded walk left the ground, as the reach spent getting there and
/// the height it left from.
struct Walked {
    moved: Vec2,
    leaves: Option<(f32, f32)>,
}

/// A walk of `reach` world units along the unit `heading` from `from`, a
/// ground-plane point given from the centre of `tile`, in `here` whose
/// floor is `floor`. The walk crosses the faces [`is_tile_blocked`] allows
/// and slides along the ones it refuses: against a face only the heading's
/// component along it is kept, so a graze keeps most of its speed, a
/// head-on push stands, as does a slide run into the corner of two refused
/// faces, and past the face's end the heading resumes. A face is refused
/// too within a hair of a tile beside it that the far side refuses, so no
/// walk passes through a wall's corner. Each tile is crossed at its own
/// [`pace`] and its water's ([`wading`]), read at the face, so a slow tile
/// spends the reach faster over the part of the walk inside it and the
/// same however the walk is sliced. The faces are read with the tiles
/// taken relative to `tile`, so the geometry is exact however far out the
/// tile is; only the lookups name the tiles themselves. `y` is the feet's
/// height over the level of `tile`.
///
/// A grounded walk leaves the ground where it first passes down an edge
/// that is no walk ([`walked`]), each tile's level the one it stands at
/// there. The walk carries on past it. `about` is what stands about `here`
/// for a walker that `collides`. One standing on top of something
/// leaves the ground where it walks off its edge instead.
#[allow(clippy::too_many_arguments)]
fn walk(
    tile: Qrz,
    from: Vec2,
    heading: Vec2,
    reach: f32,
    mut here: Qrz,
    mut floor: Option<Qrz>,
    y: f32,
    airtime: Air,
    collides: bool,
    mut about: Vec<Footprint>,
    draft: f32,
    settings: &Settings,
    map: &Map,
    nntree: &NNTree,
) -> Walked {
    let footprints = |here: Qrz| if collides { footprints(tile, here, map) } else { Vec::new() };
    let drops = |from: Option<Qrz>, to: Option<Qrz>| match levels(from, to, draft, map) {
        Some((from, to)) => to < from && !walked(from, to),
        None => from.is_some(),
    };
    // A glide passes over what would slow a walk through it.
    let pace_of = |floor: Option<Qrz>| match (airtime, floor) {
        (Air::Gliding, _) | (_, None) => 1.0,
        (_, Some(floor)) => pace(map.cover_on(floor).fullness(), settings) * wading(floor, draft, settings, map),
    };
    // Whether crossing from `here` into `next` at `at` comes out on a face
    // of `next` it is refused at: a point there is either tile's, and the
    // walk would stand on the refused one. Met only through a corner.
    let pinched = |at: Vec2, here: Qrz, next: Qrz, y: f32| {
        let next_floor = map.stood(next);
        qrz::DIRECTIONS.iter().map(|&d| here + d).filter(|beside| beside.flat_distance(&next) == 1).any(|beside| {
            let (normal, mid) = map.face(next - tile, beside - tile);
            (mid - at).dot(normal) < PINCH && is_tile_blocked(tile, next_floor, beside, y, draft, map, nntree)
        })
    };
    let mut leaves: Option<(f32, f32)> = None;
    let mut pos = from;
    let mut left = reach;
    let mut dir = heading;
    // Speed along `dir` as a fraction of full: the cosine of the incidence
    // while sliding, so a slide spends `left` faster than it covers ground.
    let mut rate = 1.0;
    let mut pace_here = pace_of(floor);
    // What it stands on top of, by its circle.
    let mut perch = airtime
        .grounded()
        .then(|| footing(tile, pos, floor, y, draft, &about, map).1)
        .flatten();
    // Where along `dir`, within `s` of `at`, it walks off its perch onto
    // lower ground.
    let off = |perch: Option<(Vec2, f32)>, at: Vec2, dir: Vec2, floor: Option<Qrz>, s: f32| {
        let (centre, radius) = perch?;
        let edge = way_out(at, dir, centre, radius);
        let lower = || floor.is_none_or(|floor| support_y_from(tile, at + dir * edge, floor, draft, map) < y - FOOTING);
        (edge <= s && lower()).then_some(edge)
    };
    // The normal of the refused face the walk slides along.
    let mut slid: Option<Vec2> = None;
    // The footprint a round ended against, and whether it got anywhere.
    let mut against: Option<Footprint> = None;
    let mut stalled = false;
    for _ in 0..FACES_PER_WALK {
        let (to_face, next) = map.exit(pos, dir, here - tile);
        let next = next + tile;
        let speed = rate * pace_here;
        let run = left * speed;

        // The first footprint the run meets before the face: the walker goes
        // round it on its circle while the heading presses into it.
        let bars = |stands: &Footprint| stands.top(tile, map) > y + FOOTING;
        let met = against.take().map(|stands| (0.0, stands)).or_else(|| {
            about
                .iter()
                .filter_map(|stands| contact(pos, dir, stands.centre, stands.radius).map(|s| (s, *stands)))
                .filter(|(s, stands)| *s <= run.min(to_face) && bars(stands))
                .min_by(|a, b| a.0.total_cmp(&b.0))
        });
        if let Some((s, met)) = met {
            if let Some(edge) = off(perch, pos, dir, floor, s) {
                leaves = leaves.or(Some((reach - left + edge / speed, y)));
                perch = None;
            }
            pos += dir * s;
            left -= s / speed;
            // Met while sliding along a refused face, it stands in the corner.
            if slid.is_some() {
                break;
            }
            let (to, spent, clear) = round(pos, met.centre, met.radius, heading, pace_here, left);
            // Another standing in the round's way ends it there.
            let next = about
                .iter()
                .filter(|stands| stands.centre != met.centre)
                .filter_map(|stands| crossed(pos, to, met.centre, met.radius, stands.centre, stands.radius).map(|(swept, at)| (swept, at, *stands)))
                .filter(|(.., stands)| bars(stands))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let (to, spent, clear) = match next {
                Some((_, at, _)) => (at, rounding(pos, at, met.centre, met.radius, heading, pace_here).min(spent), true),
                None => (to, spent, clear),
            };
            // Where the round passes off a perch is not solved for: it leaves
            // as the round ends.
            if perch.is_some_and(|(centre, radius)| to.distance(centre) >= radius) {
                leaves = leaves.or(Some((reach - left + spent, y)));
                perch = None;
            }
            let rel = map.convert(Vec3::new(to.x, 0.0, to.y));
            let at = Qrz { q: tile.q + rel.q, r: tile.r + rel.r, z: here.z };
            if (at.q, at.r) != (here.q, here.r) {
                // Round into a tile it may not enter, it stands at the contact.
                if is_tile_blocked(tile, floor, at, y, draft, map, nntree) {
                    break;
                }
                // Where the round passes the face is not solved for, so a
                // round over a drop leaves the ground at the contact.
                let at_floor = map.stood(at);
                if airtime.grounded() && perch.is_none() && leaves.is_none() && drops(floor, at_floor) {
                    leaves = floor.map(|floor| (reach - left, support_y_from(tile, pos, floor, draft, map)));
                }
                here = at;
                floor = at_floor;
                pace_here = pace_of(floor);
                about = footprints(here);
            }
            pos = to;
            left -= spent;
            if let Some((swept, _, stands)) = next {
                // It goes on round the next while the heading presses into
                // that too, and stands in the corner where neither gives way.
                let corner = stalled && swept <= 0.0;
                if corner || (stands.centre - pos).dot(heading) <= 0.0 {
                    break;
                }
                stalled = swept <= 0.0;
                against = Some(stands);
            } else {
                stalled = false;
            }
            if !clear {
                break;
            }
            dir = heading;
            continue;
        }

        // A refused face is met short of it by the margin square to it,
        // whatever the angle: a graze stands as far off it as a head-on
        // push, and a run that would end there or nearer is held there,
        // so a walk never stands inside the margin however it is sliced,
        // and one of no reach is held where it stands.
        let normal = map.face(here - tile, next - tile).0;
        let short = (to_face - FACE_MARGIN / dir.dot(normal)).max(0.0);
        let held = run >= short - FACE_MARGIN * 1e-2
            && (is_tile_blocked(tile, floor, next, y, draft, map, nntree) || pinched(pos + dir * to_face, here, next, y));
        if let Some(edge) = off(perch, pos, dir, floor, if held { short } else { run.min(to_face) }) {
            leaves = leaves.or(Some((reach - left + edge / speed, y)));
            perch = None;
        }
        if !held && run <= to_face {
            pos += dir * run;
            break;
        }
        if held {
            pos += dir * short;
            left -= short / speed;
            let along = normal.perp();
            let kept = heading.dot(along);
            // With no way along this face, or none but back into the one
            // the walk came along, it stands.
            let slide = (kept.abs() >= 1e-6)
                .then(|| along * kept.signum())
                .filter(|slide| slid.is_none_or(|came| slide.dot(came) <= 1e-6));
            let Some(slide) = slide else { break };
            dir = slide;
            rate = kept.abs();
            slid = Some(normal);
        } else {
            pos += dir * to_face;
            left -= to_face / speed;
            let next_floor = map.stood(next);
            if airtime.grounded() && perch.is_none() && leaves.is_none() && drops(floor, next_floor) {
                leaves = floor.map(|floor| (reach - left, support_y_from(tile, pos, floor, draft, map)));
            }
            here = next;
            floor = next_floor;
            pace_here = pace_of(floor);
            about = footprints(here);
            (dir, rate, slid) = (heading, 1.0, None);
        }
    }
    Walked { moved: pos - from, leaves }
}

/// How far a walker keeps from what it walks round: the half-width of the
/// pill a player's body is, standing.
pub const WALKER_RADIUS: f32 = 0.3;

/// How high a walker's waist stands, in world units: what stands lower is
/// stepped over, and has no footprint and no top.
pub const WAIST: f32 = 0.72;

/// How wide and how tall the solid object in slot `k` of tile `(q, r)`
/// stands, as it is drawn: a tree by its form and growth, a stump by its
/// tree's, a boulder by its size. None for what is not solid, or names no
/// object from its slot: the second slot a tree spans.
pub fn solid_extent(cover: common::Cover, q: i32, r: i32, k: usize) -> Option<(f32, f32)> {
    let content = cover.content(k);
    match content {
        common::Content::Pine | common::Content::Deciduous | common::Content::PineStump | common::Content::DeciduousStump => {
            let site = common::SITE_SLOTS.iter().position(|s| s[0] == k)?;
            let sway = common::sway(q, r, site);
            let form = common::cover::tree_form(content, sway.variation)?;
            let scale = common::cover::tree_scale(form.height, sway.growth as f32);
            let stump = matches!(content, common::Content::PineStump | common::Content::DeciduousStump);
            Some((form.trunk * scale, if stump { form.stump } else { form.height } * scale))
        }
        common::Content::Boulder => {
            let scale = common::cover::boulder_scale(common::cover::boulder_growth(cover, q, r, k));
            Some((common::cover::BOULDER_RADIUS * scale, common::cover::BOULDER_HEIGHT * scale))
        }
        _ => None,
    }
}

/// How far feet may be under a top and still be on it, in world units: more
/// than a height rounds by between one tile's frame and the next's.
const FOOTING: f32 = 0.01;

/// Something solid standing on the ground: a circle, wall from the side to
/// feet under its top and ground to feet that come down on it.
#[derive(Clone, Copy, Debug)]
struct Footprint {
    /// Its centre, from the centre of the tile it was read from.
    centre: Vec2,
    /// How far from the centre a walker keeps: as wide as it is drawn and
    /// the walker's own half-width more.
    radius: f32,
    /// The tile it stands on at its centre.
    floor: Qrz,
    height: f32,
}

impl Footprint {
    /// What stands in slot `k` of the tile at `floor`, read from `tile`:
    /// none where [`solid_extent`] names nothing.
    fn of(tile: Qrz, floor: Qrz, k: usize, map: &Map) -> Option<Footprint> {
        let cover = map.cover_on(floor);
        let (radius, height) = solid_extent(cover, floor.q, floor.r, k)?;
        let (x, z) = crate::geometry::slot_point(cover, (floor.q, floor.r), k, (tile.q, tile.r));
        Some(Footprint { centre: Vec2::new(x, z), radius: radius + WALKER_RADIUS, floor, height })
    }

    /// How high it stands over the level of `tile`, the tile it was read
    /// from.
    fn top(&self, tile: Qrz, map: &Map) -> f32 {
        surface_y_from(tile, self.centre, self.floor, map) + self.height
    }
}

/// How many rings of tiles round a walker's own hold what it may meet: the
/// largest boulder, on the far side of a tile between, still reaches it.
const FOOTPRINT_RINGS: u32 = 2;

/// The footprints a walker in `about` may meet, read from `tile`: each
/// solid object taller than the waist in `about` and [`FOOTPRINT_RINGS`]
/// round it, and each den's circle taller than the waist that reaches it.
/// What stands is on the tile the walker has to do with in each column
/// ([`Map::stood`]), and a den on the open ground.
fn footprints(tile: Qrz, about: Qrz, map: &Map) -> Vec<Footprint> {
    let mut out = Vec::new();
    let open = map.stood(about).is_some_and(|floor| map.open(floor));
    for solid in map.solids_at(about.q, about.r).into_iter().filter(|s| open && s.height > WAIST) {
        let anchor = Qrz { q: solid.anchor.0, r: solid.anchor.1, z: 0 };
        let centre = map.convert(anchor - Qrz { q: tile.q, r: tile.r, z: 0 }).xz() + solid.offset;
        let under: Qrz = map.convert(Vec3::new(centre.x, 0.0, centre.y));
        let Some(floor) = map.stood(Qrz { q: tile.q + under.q, r: tile.r + under.r, z: about.z }) else { continue };
        out.push(Footprint { centre, radius: solid.radius + WALKER_RADIUS, floor, height: solid.height });
    }
    for at in (0..=FOOTPRINT_RINGS).flat_map(|n| about.ring(n)) {
        let Some(floor) = map.stood(at) else { continue };
        if map.cover_on(floor).is_empty() {
            continue;
        }
        out.extend((0..common::TILE_SLOTS as usize).filter_map(|k| Footprint::of(tile, floor, k, map)).filter(|stands| stands.height > WAIST));
    }
    out
}

/// What holds up feet `y` over the level of `tile`, at `xz` from its centre
/// over `floor`: the ground or the water ([`support_y_from`]), or the
/// highest top of `about` they are over, with its circle.
fn footing(tile: Qrz, xz: Vec2, floor: Option<Qrz>, y: f32, draft: f32, about: &[Footprint], map: &Map) -> (Option<f32>, Option<(Vec2, f32)>) {
    let ground = floor.map(|floor| support_y_from(tile, xz, floor, draft, map));
    let top = about
        .iter()
        .filter(|stands| stands.centre.distance(xz) < stands.radius)
        .map(|stands| (stands.top(tile, map), stands))
        .filter(|&(top, _)| top <= y + FOOTING && ground.is_none_or(|ground| top > ground))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    match top {
        Some((top, stands)) => (Some(top), Some((stands.centre, stands.radius))),
        None => (ground, None),
    }
}

/// Where a player at `from`, in the frame of `tile`, turned to `heading`,
/// stands to do `activity` at slot `k` of tile `(q, r)`: on the line
/// through what it works along the heading, as far off as the work
/// reaches past its drawn edge, so the edge, point or fists land on it.
/// None where the spot's tile may not be entered from the player's on
/// foot, as no gather is begun swimming, or a footprint other than what it
/// works stands in the way there.
#[allow(clippy::too_many_arguments)]
pub fn stand_point(
    tile: Qrz,
    from: Vec3,
    heading: Heading,
    (q, r): (i32, i32),
    k: usize,
    activity: common::gathering::Activity,
    map: &Map,
    nntree: &NNTree,
) -> Option<Vec2> {
    let here: Qrz = tile + map.convert(from);
    // What it works stands on the tile it meets in that column.
    let cover = map.stood(Qrz { q, r, z: here.z }).map_or(common::Cover::NONE, |met| map.cover_on(met));
    let (x, z) = crate::geometry::slot_point(cover, (q, r), k, (tile.q, tile.r));
    let target = Vec2::new(x, z);
    let edge = match activity {
        common::gathering::Activity::Pickup | common::gathering::Activity::Sleep | common::gathering::Activity::Haul => 0.0,
        common::gathering::Activity::Work(_) => solid_extent(cover, q, r, k).map_or(0.0, |(radius, _)| radius),
    };
    let stand = target - heading.to_world_dir() * (common::gathering::reach(activity) + edge);

    let rel = map.convert(Vec3::new(stand.x, 0.0, stand.y));
    let at = Qrz { q: tile.q + rel.q, r: tile.r + rel.r, z: here.z };
    if (at.q, at.r) != (here.q, here.r) {
        let floor = map.stood(here);
        if is_tile_blocked(tile, floor, at, from.y, f32::INFINITY, map, nntree) {
            return None;
        }
    }
    let start = from.xz();
    let blocked = footprints(tile, here, map).into_iter().chain(footprints(tile, at, map)).any(|stands| {
        stands.centre.distance(target) > 1e-4 && segment_distance(start, stand, stands.centre) < stands.radius - 1e-4
    });
    (!blocked).then_some(stand)
}

/// `position` moved to `stand`, given in its tile's frame, on the ground
/// there, and held on the tile it reaches.
pub fn stepped(position: Position, stand: Vec2, map: &Map) -> Position {
    let here: Qrz = position.tile + map.convert(Vec3::new(stand.x, 0.0, stand.y));
    let y = map.stood(here).map_or(position.offset.y, |floor| surface_y_from(position.tile, stand, floor, map));
    let mut stepped = Position { tile: position.tile, offset: Vec3::new(stand.x, y, stand.y) };
    stepped.rebase(stepped.reached(map), map);
    stepped
}

/// How near the segment from `a` to `b` comes to `p`.
fn segment_distance(a: Vec2, b: Vec2, p: Vec2) -> f32 {
    let ab = b - a;
    let s = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * s).distance(p)
}

/// How far along the unit `dir` a walker at `pos` meets the circle of
/// `radius` about `centre`: none where it moves off or along it, none where
/// the line misses it, and at once where it already stands on or in it
/// moving inward.
fn contact(pos: Vec2, dir: Vec2, centre: Vec2, radius: f32) -> Option<f32> {
    let m = pos - centre;
    let b = m.dot(dir);
    if b >= -1e-6 {
        return None;
    }
    let c = m.length_squared() - radius * radius;
    if c <= 0.0 {
        return Some(0.0);
    }
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    Some((-b - disc.sqrt()).max(0.0))
}

/// How far along the unit `dir` a walker at `pos`, in the circle of `radius`
/// about `centre`, comes out of it.
fn way_out(pos: Vec2, dir: Vec2, centre: Vec2, radius: f32) -> f32 {
    let m = pos - centre;
    let b = m.dot(dir);
    ((b * b - m.length_squared() + radius * radius).max(0.0).sqrt() - b).max(0.0)
}

/// A walker at `pos` on the circle of `radius` about `centre`, pressed into
/// it along the unit `heading`, goes round it with the heading's part along
/// the circle, at `pace`, for `left` of its reach. Returns where it ends,
/// the reach it spent, and whether it came clear: where the heading turns
/// along the circle it leaves it, and head-on it stands.
///
/// Solved, not stepped: with β the heading's bearing less the walker's
/// about the centre, dβ = −pace·sin β / radius per reach, whose solution
/// tan(β/2) = tan(β₀/2)·e^(−pace·reach/radius) splits into any two walks
/// as it does into one, so the result is the same however the time is
/// sliced. The walker comes clear where |β| falls to a right angle.
fn round(pos: Vec2, centre: Vec2, radius: f32, heading: Vec2, pace: f32, left: f32) -> (Vec2, f32, bool) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let alpha = heading.y.atan2(heading.x);
    let m = pos - centre;
    let at = |theta: f32| centre + Vec2::new(theta.cos(), theta.sin()) * radius;
    let beta0 = (alpha - m.y.atan2(m.x) + PI).rem_euclid(2.0 * PI) - PI;
    if beta0.abs() <= FRAC_PI_2 {
        return (pos, 0.0, true);
    }
    let half = (beta0 / 2.0).tan();
    if half.abs() > 1e6 {
        return (pos, left, false);
    }
    let rate = pace / radius;
    let to_clear = half.abs().ln() / rate;
    if left < to_clear {
        let beta = 2.0 * (half * (-rate * left).exp()).atan();
        return (at(alpha - beta), left, false);
    }
    (at(alpha - FRAC_PI_2 * beta0.signum()), to_clear, true)
}

/// Where a round from `pos` to `to` on the circle of `radius` about
/// `centre` first comes into the circle of `other_radius` about `other`:
/// the angle swept to there and the point. At once where it is in it
/// already and going further in, none where it keeps clear or comes out.
fn crossed(pos: Vec2, to: Vec2, centre: Vec2, radius: f32, other: Vec2, other_radius: f32) -> Option<(f32, Vec2)> {
    let apart = other - centre;
    let d = apart.length();
    if d >= radius + other_radius || d <= (radius - other_radius).abs() {
        return None;
    }
    // Half the arc of this circle that lies in the other.
    let half = ((d * d + radius * radius - other_radius * other_radius) / (2.0 * d * radius)).clamp(-1.0, 1.0).acos();
    let sweep = (pos - centre).angle_to(to - centre);
    // How far round the walker stands past the other's bearing, the way it goes.
    let past = apart.angle_to(pos - centre) * sweep.signum();
    let swept = if past >= 0.0 { std::f32::consts::TAU - half - past } else { (-half - past).max(0.0) };
    (swept < sweep.abs()).then(|| {
        let at = if swept > 0.0 { centre + Vec2::from_angle(swept * sweep.signum()).rotate(pos - centre).normalize() * radius } else { pos };
        (swept, at)
    })
}

/// The reach [`round`] spends from `pos` to `at` on the same circle, by the
/// same solution.
fn rounding(pos: Vec2, at: Vec2, centre: Vec2, radius: f32, heading: Vec2, pace: f32) -> f32 {
    let half = |p: Vec2| ((p - centre).angle_to(heading) / 2.0).tan().abs();
    ((half(pos) / half(at)).ln() * radius / pace).max(0.0)
}

/// Advance `input` by `dt0` milliseconds in sub-steps of at most
/// [`PHYSICS_TIMESTEP_MS`]. The tile stays `input.position.tile`; the offset
/// may leave it, and the caller re-bases when the world position crosses
/// into another tile. A held turn key steps the heading when the turn clock
/// fills, and the walk is split there, so the part before a step runs on
/// the old heading and the part after on the new whatever the partition.
/// Everything runs in the tile's frame — its centre the origin, the offset
/// the position, neighbours and heights as tile differences — so the
/// result is the same however far out the tile is: a world vector would
/// keep only float steps there, and a tick's step is smaller than one.
pub fn calculate_movement(
    input: MovementInput,
    mut dt0: i16,
    map: &Map,
    nntree: &NNTree,
) -> MovementOutput {
    let tile = input.position.tile;
    let mut offset = input.position.offset;
    let mut airtime = input.airtime;
    let mut heading = input.heading;
    let mut since_step_ms = input.since_step_ms;

    while dt0 > 0 {
        let mut dt = dt0.min(PHYSICS_TIMESTEP_MS);
        let gliding = airtime == Air::Gliding;
        let interval = turn_interval_ms(input.turn_pace * if gliding { input.settings.share(Setting::GlideTurn) } else { 1.0 });
        if let (true, Some(interval)) = (input.turn != 0, interval) {
            if since_step_ms >= interval {
                heading = heading.turned(input.turn as i32);
                since_step_ms = 0;
            }
            dt = dt.min((interval - since_step_ms) as i16);
        }
        dt0 -= dt;
        let here: Qrz = tile + map.convert(offset);
        let floor = map.stood(here);

        // Over nothing, or more than a level above what holds it up, a
        // grounded entity starts to fall. The ground is the surface, never
        // the tile's level: on a slope the surface stands well above it in
        // the uphill part of a tile, and a level test read there falls
        // every few ticks.
        let support = |floor: Option<Qrz>, offset: Vec3, about: &dyn Fn() -> Vec<Footprint>| {
            let ground = floor.map(|floor| support_y_from(tile, offset.xz(), floor, input.draft, map));
            // Feet no higher than the ground are on top of nothing.
            if !input.collides || ground.is_some_and(|ground| offset.y <= ground + FOOTING) {
                return ground;
            }
            footing(tile, offset.xz(), floor, offset.y, input.draft, &about(), map).0
        };
        let about = std::cell::LazyCell::new(|| if input.collides { footprints(tile, here, map) } else { Vec::new() });
        if airtime.grounded() {
            match support(floor, offset, &|| about.clone()) {
                None => airtime = Air::Falling(0),
                Some(ground) if offset.y > ground + map.rise() => airtime = Air::Falling(0),
                Some(ground) => offset.y = ground,
            }
        }

        // What a sub-step of the air drops it, and the state it is in
        // after if nothing holds it up.
        let sunk = match airtime {
            Air::Grounded => None,
            Air::Rising(mut left) => {
                // Split the sub-step at the apex so the descent starts on
                // the exact millisecond whatever the partition.
                if left < dt {
                    dt0 += dt - left;
                    dt = left;
                }
                left -= dt;
                airtime = if left > 0 { Air::Rising(left) } else { Air::Falling(0) };
                offset.y += dt as f32 * JUMP_ASCENT;
                None
            }
            Air::Falling(age) => Some((fall(age as f32, dt as f32), Air::Falling(age.saturating_add(dt)))),
            Air::Gliding => Some((glide_sink(&input.settings) * dt as f32, Air::Gliding)),
        };
        if let Some((drop, next)) = sunk {
            match support(floor, offset, &|| about.clone()) {
                Some(ground) if offset.y - drop <= ground => {
                    offset.y = ground;
                    airtime = Air::Grounded;
                }
                _ => {
                    offset.y -= drop;
                    airtime = next;
                }
            }
        }

        // A glide carries its bearer ahead, whatever it holds.
        let (dir, pace) = match (airtime == Air::Gliding, input.back) {
            (true, _) => (heading, input.settings.share(Setting::GlidePace)),
            (false, true) => (heading.reversed(), input.pace * BACK_PACE),
            (false, false) => (heading, input.pace),
        };
        let dir = dir.to_world_dir();
        if input.moving || airtime == Air::Gliding {
            let per_ms = input.movement_speed * pace;
            let step = |dt: i16| walk(tile, offset.xz(), dir, per_ms * dt as f32, here, floor, offset.y, airtime, input.collides, about.clone(), input.draft, &input.settings, map, nntree);
            let mut walked = step(dt);
            if let Some((spent, edge)) = walked.leaves {
                // Split at the first whole millisecond past the edge, so the
                // fall starts on the same one however the time is sliced.
                let ms = ((spent / per_ms).ceil() as i16).max(1);
                if ms < dt {
                    dt0 += dt - ms;
                    dt = ms;
                    walked = step(dt);
                }
                offset.y = edge;
                airtime = Air::Falling(0);
            }
            offset.x += walked.moved.x;
            offset.z += walked.moved.y;
        }

        // After the apex and edge splits, which may have shortened the sub-step.
        since_step_ms = since_step_ms.saturating_add(dt as u16).min(TURN_RESTED_MS);

        let here: Qrz = tile + map.convert(offset);
        let floor = map.stood(here);
        // In the air nothing it is over holds it up until it comes down.
        let ground = match airtime.grounded() {
            true => support(floor, offset, &|| footprints(tile, here, map)),
            false => floor.map(|floor| support_y_from(tile, offset.xz(), floor, input.draft, map)),
        };
        if let Some(ground) = ground {
            offset.y = if airtime.grounded() { ground } else { offset.y.max(ground) };
        }
    }

    MovementOutput {
        position: Position::new(tile, offset),
        heading,
        since_step_ms,
        airtime,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's grid: the surface the feet are held to reads its rise.
    fn create_test_map() -> Map {
        Map::new(qrz::Map::new(common::grid::HEX_RADIUS, RISE))
    }

    fn create_test_nntree() -> NNTree {
        NNTree::new_for_test()
    }

    fn flat_ground(map: &Map, radius: i32) {
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -radius..=radius {
            for r in -radius..=radius {
                map.insert(Qrz { q, r, z: 0 }, ground);
            }
        }
    }

    fn walking(heading: Heading, moving: bool) -> MovementInput {
        MovementInput {
            position: Position::at_tile(Qrz { q: 0, r: 0, z: 1 }),
            heading,
            moving,
            back: false,
            turn: 0,
            since_step_ms: TURN_RESTED_MS,
            airtime: Air::Grounded,
            movement_speed: MOVEMENT_SPEED,
            pace: 1.0,
            turn_pace: 1.0,
            collides: true,
            draft: f32::INFINITY,
            settings: Settings::default(),
        }
    }

    /// Under a roof a walker stays on the cave's floor and walks it, one on
    /// the roof stays on the roof, and the rock where the cave ends is a
    /// wall to the one below and ground to the one above.
    #[test]
    fn a_walker_under_a_roof_walks_the_floor_under_it() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -3..=3 {
            for r in -3..=3 {
                map.insert(Qrz { q, r, z: 20 }, ground);
                map.insert_under(Qrz { q, r, z: 0 }, ground, 17);
            }
        }
        let nntree = create_test_nntree();
        let below = calculate_movement(walking(Heading::NORTH, true), 400, &map, &nntree);
        assert_eq!(below.airtime, Air::Grounded);
        assert!(below.position.offset.y.abs() < 1e-4, "left the floor: {:?}", below.position);
        let above = MovementInput { position: Position::at_tile(Qrz { q: 0, r: 0, z: 21 }), ..walking(Heading::NORTH, true) };
        let above = calculate_movement(above, 400, &map, &nntree);
        assert_eq!(above.airtime, Air::Grounded);
        assert!(above.position.offset.y.abs() < 1e-4, "left the roof: {:?}", above.position);
        assert!((above.position.offset.xz() - below.position.offset.xz()).length() < 1e-4);

        // The cave ends a tile north: nothing there but the rock's top.
        map.remove(Qrz { q: 0, r: -1, z: 0 });
        let stopped = calculate_movement(walking(Heading::NORTH, true), 2000, &map, &nntree);
        let reached: Qrz = map.convert(stopped.position.offset);
        assert_eq!((reached.q, reached.r), (0, 0), "walked into the rock: {:?}", stopped.position);
        let over = MovementInput { position: Position::at_tile(Qrz { q: 0, r: 0, z: 21 }), ..walking(Heading::NORTH, true) };
        let over = calculate_movement(over, 400, &map, &nntree);
        let reached: Qrz = map.convert(over.position.offset);
        assert!(reached.r < 0 && over.airtime.grounded(), "stopped on the roof: {:?}", over.position);
    }

    /// A burden slows a walk and never stops it or turns it.
    #[test]
    fn a_burden_slows_a_walk() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let free = calculate_movement(walking(Heading::NORTH, true), 200, &map, &nntree);
        let slow = MovementInput { pace: Status { burden: true, ..default() }.pace(&Settings::default()), ..walking(Heading::NORTH, true) };
        let slow = calculate_movement(slow, 200, &map, &nntree);
        let (free, slow) = (free.position.offset.xz(), slow.position.offset.xz());
        assert!(slow.length() > 0.0 && slow.length() < free.length());
        assert!(slow.normalize().dot(free.normalize()) > 0.999);
    }

    /// Flat open ground with `cover` on the tile north of the walker's, and
    /// the point in slot `k` of it from the walker's tile.
    fn wood(cover: common::Cover, k: usize) -> (Map, NNTree, Vec2) {
        let map = create_test_map();
        flat_ground(&map, 3);
        let north = Qrz { q: 0, r: -1, z: 0 };
        map.insert(north, EntityType::Decorator(Decorator { cover, is_solid: false }));
        let (x, z) = crate::geometry::slot_point(cover, (north.q, north.r), k, (0, 0));
        (map, create_test_nntree(), Vec2::new(x, z))
    }

    /// A walker heading north from `at`, from the walker's tile's centre.
    fn walking_from(at: Vec2) -> MovementInput {
        let mut input = walking(Heading::NORTH, true);
        input.position.offset = Vec3::new(at.x, input.position.offset.y, at.y);
        input
    }

    /// How far a walker keeps from the trunk in site 0 of the tile north.
    fn trunk_keep(cover: common::Cover) -> f32 {
        let north = (0, -1);
        let sway = common::sway(north.0, north.1, 0);
        let form = common::cover::tree_form(cover.content(common::SITE_SLOTS[0][0]), sway.variation).unwrap();
        form.trunk * common::cover::tree_scale(form.height, sway.growth as f32) + WALKER_RADIUS
    }

    /// Straight into a trunk, a walker stands against it, never in it.
    #[test]
    fn a_trunk_stands_a_walk_into_it() {
        let site = common::SITE_SLOTS[0][0];
        let cover = common::Cover::NONE.with(0, common::Content::Pine);
        let (map, nntree, trunk) = wood(cover, site);
        let out = calculate_movement(walking_from(trunk + Vec2::new(0.0, 2.0)), 800, &map, &nntree);
        let d = out.position.offset.xz().distance(trunk);
        assert!((d - trunk_keep(cover)).abs() < 1e-3, "stood {d} from the trunk's centre");
    }

    /// A chop stands the player on its heading's line through the trunk,
    /// as far from the trunk's drawn edge as the axe reaches.
    #[test]
    fn a_chop_stands_the_player_where_the_axe_meets_the_trunk() {
        let site = common::SITE_SLOTS[0][0];
        let cover = common::Cover::NONE.with(0, common::Content::Pine);
        let (map, nntree, trunk) = wood(cover, site);
        let from = trunk + Vec2::new(0.4, 2.5);
        let facing = Heading::facing(from, trunk).unwrap();
        let chop = common::gathering::Activity::Work(common::gathering::Work::Chop);
        let stand = stand_point(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(from.x, 0.0, from.y), facing, (0, -1), site, chop, &map, &nntree).unwrap();
        let (radius, _) = solid_extent(cover, 0, -1, site).unwrap();
        assert!((stand.distance(trunk) - (common::gathering::CHOP_REACH + radius)).abs() < 1e-4);
        let along = (trunk - stand).normalize();
        assert!(along.dot(facing.to_world_dir()) > 0.9999, "the trunk lies straight ahead of the stand");
    }

    /// A stand in a tile the player may not enter is no stand.
    #[test]
    fn a_stand_in_a_full_tile_is_none() {
        let site = common::SITE_SLOTS[0][0];
        let cover = common::Cover::NONE.with(0, common::Content::Pine);
        let (map, nntree, trunk) = wood(cover, site);
        let from = trunk + Vec2::new(0.0, 3.0);
        let chop = common::gathering::Activity::Work(common::gathering::Work::Chop);
        let stand = stand_point(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(from.x, 0.0, from.y), Heading::NORTH, (0, -1), site, chop, &map, &nntree).unwrap();
        let rel = map.convert(Vec3::new(stand.x, 0.0, stand.y));
        let full = common::Cover::NONE.with(0, common::Content::Pine).with(1, common::Content::Pine);
        map.insert(Qrz { q: rel.q, r: rel.r, z: 0 }, EntityType::Decorator(Decorator { cover: full, is_solid: false }));
        if (rel.q, rel.r) != (0, 0) {
            assert_eq!(stand_point(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(from.x, 0.0, from.y), Heading::NORTH, (0, -1), site, chop, &map, &nntree), None);
        }
    }

    /// Only a player's pill goes round a trunk; anything else walks through.
    #[test]
    fn only_a_pill_goes_round_a_trunk() {
        let site = common::SITE_SLOTS[0][0];
        let (map, nntree, trunk) = wood(common::Cover::NONE.with(0, common::Content::Pine), site);
        let input = MovementInput { collides: false, ..walking_from(trunk + Vec2::new(0.0, 2.0)) };
        let out = calculate_movement(input, 800, &map, &nntree);
        assert!(out.position.offset.z < trunk.y - 0.5, "walked through to {:?}", out.position.offset);
    }

    /// Grazing a trunk, a walker goes round it and on past it, as far out
    /// as it keeps, whatever the slicing.
    #[test]
    fn a_grazing_walk_goes_round_a_trunk() {
        let site = common::SITE_SLOTS[0][0];
        let cover = common::Cover::NONE.with(0, common::Content::Pine);
        let (map, nntree, trunk) = wood(cover, site);
        let keep = trunk_keep(cover);
        let input = walking_from(trunk + Vec2::new(keep * 0.5, 2.0));
        let whole = calculate_movement(input, 800, &map, &nntree);
        let end = whole.position.offset.xz();
        assert!(end.y < trunk.y - 0.3, "the walker got past: {end:?} vs trunk {trunk:?}");
        assert!(end.distance(trunk) >= keep - 1e-3);
        for dt in [7, 50, 125] {
            let (mut sliced, mut out, mut left) = (input, whole, 800);
            while left > 0 {
                let step = dt.min(left);
                out = calculate_movement(sliced, step, &map, &nntree);
                sliced = carried(sliced, &out);
                left -= step;
            }
            assert!(out.position.offset.distance(whole.position.offset) < 1e-3, "slice {dt}: {:?} vs {:?}", out.position.offset, whole.position.offset);
        }
    }

    /// A den's circle taller than the waist stands a walk into it at the
    /// walker's keep, held by another tile's den in that tile's frame; one
    /// lower is stepped over.
    #[test]
    fn a_dens_tall_circle_stands_a_walk_and_a_low_one_is_stepped_over() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let anchor = (1, -2);
        let home = map.convert(Qrz { q: anchor.0, r: anchor.1, z: 0 }).xz();
        let centre = Vec2::new(0.0, -3.0);
        map.set_solids(anchor, &[(centre - home, 0.8, 2.0)]);
        let out = calculate_movement(walking_from(Vec2::ZERO), 2000, &map, &nntree);
        let d = out.position.offset.xz().distance(centre);
        assert!((d - (0.8 + WALKER_RADIUS)).abs() < 1e-3, "stood {d} from the circle's centre");

        map.set_solids(anchor, &[(centre - home, 0.8, WAIST * 0.5)]);
        let out = calculate_movement(walking_from(Vec2::ZERO), 2000, &map, &nntree);
        assert!(out.position.offset.z < centre.y - 0.8, "a low circle stood the walker at {:?}", out.position.offset);
    }

    /// A stump and a boulder lower than the waist are stepped over.
    #[test]
    fn what_stands_below_the_waist_is_stepped_over() {
        let site = common::SITE_SLOTS[0][0];
        let felled = common::gathering::harvest(common::Cover::NONE.with(0, common::Content::Pine), site).unwrap().cover;
        let (map, nntree, stump) = wood(felled, site);
        let out = calculate_movement(walking_from(stump + Vec2::new(0.0, 1.0)), 500, &map, &nntree);
        assert!(out.position.offset.z < stump.y - 0.5, "a stump stood the walker at {:?}", out.position.offset);

        let stone = common::Cover::NONE.with_boulder(0).with_rock(common::Rock::Sandstone);
        assert!(common::cover::BOULDER_HEIGHT * common::cover::boulder_scale(common::cover::boulder_growth(stone, 0, -1, 0)) <= WAIST);
        let (map, nntree, boulder) = wood(stone, 0);
        let out = calculate_movement(walking_from(boulder + Vec2::new(0.0, 1.0)), 500, &map, &nntree);
        assert!(out.position.offset.z < boulder.y - 0.5, "a low boulder stood the walker at {:?}", out.position.offset);
    }

    /// `input` carried on by `out`: position, heading and clock.
    fn carried(input: MovementInput, out: &MovementOutput) -> MovementInput {
        MovementInput { position: out.position, heading: out.heading, since_step_ms: out.since_step_ms, ..input }
    }

    #[test]
    fn a_tap_turns_at_once_and_a_held_key_repeats() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let held = MovementInput { turn: 1, ..walking(Heading::NORTH, false) };
        let tap = calculate_movement(held, 1, &map, &nntree);
        assert_eq!(tap.heading, Heading::NORTH.turned(1), "a rested key steps on the first millisecond");
        let long = calculate_movement(held, TURN_REPEAT_MS as i16 * 2 + 10, &map, &nntree);
        assert_eq!(long.heading, Heading::NORTH.turned(3), "then once per repeat");
        let left = calculate_movement(MovementInput { turn: -1, ..held }, 1, &map, &nntree);
        assert_eq!(left.heading, Heading::NORTH.turned(-1));
    }

    #[test]
    fn a_hammered_key_turns_no_faster_than_a_held_one() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let mut input = MovementInput { turn: 1, ..walking(Heading::NORTH, false) };
        let (mut steps, mut elapsed) = (0, 0);
        while elapsed < 800 {
            for turn in [1, 0] {
                let out = calculate_movement(MovementInput { turn, ..input }, 10, &map, &nntree);
                if out.heading != input.heading { steps += 1; }
                input = carried(input, &out);
                elapsed += 10;
            }
        }
        assert_eq!(steps, 800 / TURN_REPEAT_MS as i32, "one step per repeat of input time");
    }

    /// A turn while walking bends the path at the step, and the bend lands
    /// on the same millisecond however the time is sliced.
    #[test]
    fn turning_while_walking_is_partition_independent() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let input = MovementInput { turn: -1, since_step_ms: 30, ..walking(Heading::from_slot(6), true) };
        let whole = calculate_movement(input, 300, &map, &nntree);
        assert_ne!(whole.heading, input.heading);
        assert!(whole.position.offset.xz().length() > 0.0);
        for dt in [7, 50, 125] {
            let mut sliced = input;
            let mut out = whole;
            let mut left = 300;
            while left > 0 {
                let step = dt.min(left);
                out = calculate_movement(sliced, step, &map, &nntree);
                sliced = carried(sliced, &out);
                left -= step;
            }
            assert_eq!(out.heading, whole.heading, "slice {dt}");
            assert_eq!(out.since_step_ms, whole.since_step_ms, "slice {dt}");
            assert!(out.position.offset.distance(whole.position.offset) < 1e-3, "slice {dt}: {:?} vs {:?}", out.position.offset, whole.position.offset);
        }
    }

    /// A slowed actor turns as much slower as it walks: a held key steps
    /// once per repeat at its pace, the first step still at once.
    #[test]
    fn a_slowed_turn_steps_at_its_pace() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let pace = 0.5;
        let interval = turn_interval_ms(pace).unwrap();
        assert!(interval > TURN_REPEAT_MS, "slower than at whole pace");
        let held = MovementInput { turn: 1, turn_pace: pace, ..walking(Heading::NORTH, false) };
        let short = calculate_movement(held, interval as i16, &map, &nntree);
        assert_eq!(short.heading, Heading::NORTH.turned(1), "one step, the rested one, before a whole interval passes");
        let long = calculate_movement(held, interval as i16 * 2 + 1, &map, &nntree);
        assert_eq!(long.heading, Heading::NORTH.turned(3), "then once per interval at its pace");
        let whole = calculate_movement(MovementInput { turn_pace: 1.0, ..held }, interval as i16 * 2 + 1, &map, &nntree);
        assert!(whole.heading.turn_toward(Heading::NORTH).1 > long.heading.turn_toward(Heading::NORTH).1, "at whole pace it turns further");
    }

    /// A root holds the heading as it holds the walk, and the clock keeps
    /// counting, so the first turn once it lifts steps at once.
    #[test]
    fn a_rooted_actor_does_not_turn() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let rooted = Status { root: Some(crate::components::status::Timed { pace: 0.0, remaining: 1.0 }), ..default() }.pace(&Settings::default());
        assert_eq!(turn_interval_ms(rooted), None);
        let input = MovementInput { turn: 1, since_step_ms: 0, pace: rooted, turn_pace: rooted, ..walking(Heading::NORTH, true) };
        let out = calculate_movement(input, 500, &map, &nntree);
        assert_eq!(out.heading, Heading::NORTH);
        assert_eq!(out.position.offset.xz(), Vec2::ZERO);
        let freed = calculate_movement(MovementInput { pace: 1.0, turn_pace: 1.0, ..carried(input, &out) }, 1, &map, &nntree);
        assert_eq!(freed.heading, Heading::NORTH.turned(1));
    }

    /// Under a slow the bend still lands on the same millisecond however
    /// the time is sliced.
    #[test]
    fn a_slowed_turn_is_partition_independent() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let input = MovementInput { turn: 1, since_step_ms: 30, pace: 0.7, turn_pace: 0.7, ..walking(Heading::from_slot(6), true) };
        let whole = calculate_movement(input, 500, &map, &nntree);
        assert_ne!(whole.heading, input.heading);
        for dt in [7, 50, 125] {
            let (mut sliced, mut out, mut left) = (input, whole, 500);
            while left > 0 {
                let step = dt.min(left);
                out = calculate_movement(sliced, step, &map, &nntree);
                sliced = carried(sliced, &out);
                left -= step;
            }
            assert_eq!(out.heading, whole.heading, "slice {dt}");
            assert_eq!(out.since_step_ms, whole.since_step_ms, "slice {dt}");
            assert!(out.position.offset.distance(whole.position.offset) < 1e-3, "slice {dt}: {:?} vs {:?}", out.position.offset, whole.position.offset);
        }
    }

    #[test]
    fn walking_back_travels_opposite_the_heading_slower_and_keeps_it() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let east = Heading::from_degrees(90.0);
        let forward = calculate_movement(walking(east, true), 100, &map, &nntree);
        let back = calculate_movement(MovementInput { back: true, ..walking(east, true) }, 100, &map, &nntree);
        assert!(forward.position.offset.xz().dot(back.position.offset.xz()) < 0.0, "{:?} vs {:?}", forward.position.offset, back.position.offset);
        assert!(back.position.offset.xz().length() < forward.position.offset.xz().length(), "backing away is slower than running");
        assert_eq!(back.heading, east);
    }

    #[test]
    fn a_move_travels_along_its_heading() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        for slot in 0..crate::components::heading::HEADING_SLOTS {
            let heading = Heading::from_slot(slot);
            let out = calculate_movement(walking(heading, true), 100, &map, &nntree);
            let travelled = out.position.offset.xz();
            let expected = heading.to_world_dir() * MOVEMENT_SPEED * 100.0;
            assert!(travelled.abs_diff_eq(expected, 1e-4), "slot {slot}: {travelled} vs {expected}");
        }
    }

    #[test]
    fn standing_still_stays_put() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let start = Position::new(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(0.4, 0.0, -0.3));
        let input = MovementInput { position: start, ..walking(Heading::from_slot(5), false) };
        let out = calculate_movement(input, 500, &map, &nntree);
        assert_eq!(out.position.offset.xz(), start.offset.xz(), "nothing pulls an idle entity anywhere");
    }

    /// The pace never rises with fullness, costs nothing to one tree, and
    /// never falls to nothing: full refuses, it does not stall.
    #[test]
    fn pace_falls_with_fullness_and_never_to_nothing() {
        assert_eq!(pace(0, &Settings::default()), 1.0);
        assert_eq!(pace(COVER_FREE, &Settings::default()), 1.0);
        let mut last = 1.0;
        for n in 0..=COVER_FULL {
            let p = pace(n, &Settings::default());
            assert!(p <= last && p >= Settings::default().share(Setting::ThicketPace) - 1e-6, "pace {p} at {n}");
            last = p;
        }
        assert!((pace(COVER_FULL - 1, &Settings::default()) - Settings::default().share(Setting::ThicketPace)).abs() < 1e-6);
    }

    /// A tile of `n` trees at (q, r), on the flat ground.
    fn wooded(map: &Map, q: i32, r: i32, n: usize) {
        use common::{Cover, Content};
        let mut cover = Cover::NONE;
        for k in 0..n {
            cover = cover.with(k, Content::Pine);
        }
        map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover, is_solid: false }));
    }

    /// A walk through a wood of one tree a tile covers what its pace gives,
    /// the same however the time is sliced; two trees make a wall.
    #[test]
    fn a_wood_short_of_full_is_walked_and_two_trees_stop_it() {
        let nntree = create_test_nntree();
        let heading = Heading::from_slot(0);
        let input = walking(heading, true);
        let open = {
            let map = create_test_map();
            flat_ground(&map, 6);
            calculate_movement(input, 1000, &map, &nntree).position.offset.xz().length()
        };
        let map = create_test_map();
        flat_ground(&map, 6);
        for q in -6..=6 {
            for r in -6..=6 {
                wooded(&map, q, r, 1);
            }
        }
        let whole = calculate_movement(input, 1000, &map, &nntree);
        let mut sliced = input;
        for _ in 0..40 {
            sliced = carried(sliced, &calculate_movement(sliced, 25, &map, &nntree));
        }
        assert!(whole.position.offset.abs_diff_eq(sliced.position.offset, 1e-3), "whole {:?} vs sliced {:?}", whole.position.offset, sliced.position.offset);
        let went = whole.position.offset.xz().length();
        let fullness = map.cover_at(0, 0).fullness();
        assert!(fullness < COVER_FULL);
        // The pace sets how far the walk goes; going round a trunk on
        // the way can only shorten it.
        let paced = open * pace(fullness, &Settings::default());
        assert!(went <= paced + 1e-3 && went > 0.8 * paced, "{went} against the pace's share {paced} of {open}");

        let map = create_test_map();
        flat_ground(&map, 6);
        let out = calculate_movement(input, 2000, &map, &nntree);
        let far: Qrz = Qrz { q: 0, r: 0, z: 1 } + map.convert(out.position.offset);
        let first: Qrz = Qrz { q: 0, r: 0, z: 1 } + map.convert(out.position.offset / 20.0 * 3.0);
        assert!((first.q, first.r) != (0, 0) && (first.q, first.r) != (far.q, far.r), "the walk should cross more than one tile");
        wooded(&map, first.q, first.r, 2);
        let out = calculate_movement(input, 2000, &map, &nntree);
        let here: Qrz = Qrz { q: 0, r: 0, z: 1 } + map.convert(out.position.offset);
        assert_eq!((here.q, here.r), (0, 0), "walked into a full tile");
        assert!(out.position.offset.xz().length() > 0.5, "stopped short of the face");
    }

    /// The same duration, split into 16 ms and 250 ms slices, reaches the
    /// same place: what lets the client and the server reproduce each other.
    #[test]
    fn result_is_independent_of_partition() {
        let map = create_test_map();
        flat_ground(&map, 6);
        let nntree = create_test_nntree();
        let input = walking(Heading::from_slot(7), true);

        let whole = calculate_movement(input, 1000, &map, &nntree);

        let mut sliced = input;
        let mut left = 1000;
        while left > 0 {
            let dt = left.min(16);
            let out = calculate_movement(sliced, dt, &map, &nntree);
            sliced.position = out.position;
            sliced.airtime = out.airtime;
            left -= dt;
        }

        assert!(whole.position.offset.abs_diff_eq(sliced.position.offset, 1e-3),
            "whole {:?} vs sliced {:?}", whole.position.offset, sliced.position.offset);
        assert_eq!(whole.airtime, sliced.airtime);
    }

    /// A jump reaches the same apex and lands on the same millisecond
    /// however the time is sliced.
    #[test]
    fn jump_is_independent_of_partition() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let input = MovementInput { airtime: Air::Rising(JUMP_DURATION_MS), ..walking(Heading::NORTH, false) };

        let whole = calculate_movement(input, 500, &map, &nntree);
        let mut sliced = input;
        for _ in 0..50 {
            let out = calculate_movement(sliced, 10, &map, &nntree);
            sliced.position = out.position;
            sliced.airtime = out.airtime;
        }
        assert!((whole.position.offset.y - sliced.position.offset.y).abs() < 1e-3);
        assert_eq!(whole.airtime, sliced.airtime);
    }

    /// A walk down a hillside two levels a tile drops faster than any
    /// constant fall; gravity gathers speed, so a jump off the top still
    /// lands on the way down rather than floating to the foot.
    #[test]
    fn a_fall_catches_a_slope() {
        let map = create_test_map();
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -2..=40 {
            for r in -3..=3 {
                map.insert(Qrz { q, r, z: -2 * q.max(0) }, ground);
            }
        }
        let nntree = create_test_nntree();
        let mut input = MovementInput { airtime: Air::Rising(JUMP_DURATION_MS), ..walking(Heading::from_degrees(90.0), true) };
        let mut landed_at = None;
        for step in 1..=40 {
            let out = calculate_movement(input, 50, &map, &nntree);
            input.position = out.position;
            input.airtime = out.airtime;
            if out.airtime.grounded() {
                landed_at = Some(step * 50);
                break;
            }
        }
        let landed_at = landed_at.expect("still airborne after two seconds down the slope");
        assert!(landed_at < 1500, "landed after {landed_at} ms");
        let where_: Qrz = map.convert(input.position.to_world(&map));
        assert!(where_.q >= 2, "landed on tile {where_:?}, not down the slope");
    }

    /// A walk off a ledge four levels high falls: the feet leave the
    /// ground at the edge and reach the foot only after the fall's time,
    /// never at the step that crosses the face.
    #[test]
    fn a_walk_off_a_ledge_falls() {
        let (map, nntree, input) = ledge();
        let mut input = input;
        let (mut airborne, mut y) = (0, input.position.offset.y);
        for tick in 0..80 {
            let out = calculate_movement(input, 16, &map, &nntree);
            if out.airtime.airborne() {
                airborne += 1;
            }
            assert!(y - out.position.offset.y < RISE, "dropped more than a level in one tick at tick {tick}");
            y = out.position.offset.y;
            input.position = out.position;
            input.airtime = out.airtime;
        }
        assert!(airborne > 10, "stepped down four levels in {airborne} ticks of air");
        assert_eq!(input.airtime, Air::Grounded, "still falling: {:?}", input.position);
        assert!((input.position.offset.y + 4.0 * RISE).abs() < 1e-3, "never reached the foot: {:?}", input.position);
    }

    /// The walk leaves the ledge, and the fall drops, at the same moments
    /// however the time is sliced.
    #[test]
    fn a_fall_off_a_ledge_is_independent_of_partition() {
        let (map, nntree, start) = ledge();
        let at = |slice: i16| {
            let mut input = start;
            for _ in 0..400 / slice {
                let out = calculate_movement(input, slice, &map, &nntree);
                input.position = out.position;
                input.airtime = out.airtime;
            }
            (input.position.offset, input.airtime)
        };
        let whole = at(400);
        assert!(matches!(whole.1, Air::Falling(age) if age > 0), "mid-fall at 400 ms: {whole:?}");
        for slice in [8, 16, 25, 50, 100] {
            let sliced = at(slice);
            assert!((whole.0 - sliced.0).length() < 1e-3, "{slice} ms slices: {sliced:?}, whole: {whole:?}");
            assert_eq!(whole.1, sliced.1, "{slice} ms slices");
        }
    }

    /// Ground four levels high to the west of q = 1 and low past it, and a
    /// walk east from the high ground's centre.
    fn ledge() -> (Map, NNTree, MovementInput) {
        let map = create_test_map();
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -3..=6 {
            for r in -3..=3 {
                map.insert(Qrz { q, r, z: if q <= 0 { 4 } else { 0 } }, ground);
            }
        }
        let east = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 });
        let input = MovementInput { position: Position::at_tile(Qrz { q: 0, r: 0, z: 5 }), ..walking(east, true) };
        (map, create_test_nntree(), input)
    }

    /// A fall gathers speed and then holds it: each equal slice drops more
    /// than the last until the speed is reached, then the same; however it
    /// is sliced it drops the same; and `fall_time` answers `fall`.
    #[test]
    fn a_fall_gathers_speed_to_its_terminal() {
        let slices: Vec<f32> = (0..60).map(|k| fall(k as f32 * 50.0, 50.0)).collect();
        let reached = slices.iter().position(|&d| (d - TERMINAL_SPEED * 50.0).abs() < 1e-5).expect("never reached its terminal speed");
        assert!(reached > 0 && slices[..reached].windows(2).all(|w| w[1] > w[0]), "gathered: {slices:?}");
        assert!(slices[reached..].iter().all(|&d| (d - TERMINAL_SPEED * 50.0).abs() < 1e-5), "held: {slices:?}");
        for (age, t) in [(0.0, 3000.0), (500.0, 2000.0), (1000.0, 100.0), (5000.0, 700.0)] {
            let split = fall(age, t / 3.0) + fall(age + t / 3.0, 2.0 * t / 3.0);
            assert!((fall(age, t) - split).abs() < 1e-3, "age {age}, {t} ms: {} whole, {split} split", fall(age, t));
            assert!((fall_time(fall(age, t), age) - t).abs() < 1e-2, "age {age}, {t} ms: fall_time {}", fall_time(fall(age, t), age));
        }
    }

    /// Standing still on a slope a level a tile, near the corner where two
    /// uphill neighbours meet and the surface stands two thirds of a level
    /// above the tile's own, the entity stays on the ground: no fall
    /// starts, and its height holds. Stepped as the client replays its
    /// inputs, at a fraction of the server's tick: a fall short enough to
    /// land inside one server tick shows on the client as several airborne.
    #[test]
    fn standing_on_a_slope_stays_grounded() {
        const CLIENT_TICK_MS: i16 = 16;
        let map = create_test_map();
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -4..=4 {
            for r in -4..=4 {
                map.insert(Qrz { q, r, z: q }, ground);
            }
        }
        let nntree = create_test_nntree();
        // The corner is the centroid of the three cells meeting there.
        let centre: Vec3 = map.convert(Qrz { q: 0, r: 0, z: 0 });
        let corner = (centre + map.convert(Qrz { q: 1, r: 0, z: 0 }) + map.convert(Qrz { q: 1, r: -1, z: 0 })) / 3.0;
        let toward = (corner - centre) * 0.85;
        let start = Position::new(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(toward.x, 0.0, toward.z));
        let mut input = MovementInput { position: start, ..walking(Heading::NORTH, false) };
        let settled = calculate_movement(input, CLIENT_TICK_MS, &map, &nntree);
        input.position = settled.position;
        input.airtime = settled.airtime;
        assert_eq!(settled.airtime, Air::Grounded, "on the ground once the feet find the surface");
        for tick in 0..60 {
            let out = calculate_movement(input, CLIENT_TICK_MS, &map, &nntree);
            assert_eq!(out.airtime, Air::Grounded, "fell at tick {tick}");
            assert!((out.position.offset.y - settled.position.offset.y).abs() < 1e-5, "moved at tick {tick}: {} from {}", out.position.offset.y, settled.position.offset.y);
            input.position = out.position;
            input.airtime = out.airtime;
        }
    }

    /// The physics reads nothing of where its tile is: the same ground
    /// laid around a tile at the origin and around one millions of units
    /// out, walked with the same inputs — across faces, along a refused
    /// face, off a ledge and down to a landing — gives the same offsets,
    /// bit for bit. A world vector that far out keeps only quarter-unit
    /// steps, less than a tick's walk; the tile stands five levels up, so
    /// the heights are tested the same way.
    #[test]
    fn the_walk_is_the_same_however_far_out_the_tile_is() {
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        let lay = |map: &Map, at: Qrz| {
            for q in -4..=4 {
                for r in -4..=4 {
                    // A slope to the east, a wall of two levels along r = 2.
                    let z = if r == 2 { 3 } else { q.max(0) };
                    map.insert(Qrz { q: at.q + q, r: at.r + r, z: at.z + z }, ground);
                }
            }
        };
        let run = |at: Qrz| {
            let map = create_test_map();
            lay(&map, at);
            let nntree = create_test_nntree();
            let mut input = MovementInput {
                position: Position::new(Qrz { z: at.z + 1, ..at }, Vec3::new(0.3, 0.0, -0.2)),
                turn: 1,
                since_step_ms: 0,
                ..walking(Heading::from_degrees(150.0), true)
            };
            let mut trace = Vec::new();
            for tick in 0..120 {
                if tick == 60 { input.airtime = Air::Rising(JUMP_DURATION_MS); }
                let out = calculate_movement(input, 16, &map, &nntree);
                input.position = out.position;
                input.heading = out.heading;
                input.since_step_ms = out.since_step_ms;
                input.airtime = out.airtime;
                trace.push((out.position.offset, out.airtime, out.heading));
            }
            trace
        };
        let near = run(Qrz { q: 0, r: 0, z: 0 });
        let far = run(Qrz { q: -1_600_000, r: 2_400_000, z: 5 });
        assert!(near.iter().any(|(o, _, _)| o.xz().length() > 2.0), "the walk crossed faces: {:?}", near.last());
        assert!(near.iter().any(|(_, air, _)| air.airborne()) && near.last().unwrap().1.grounded(), "it jumped and landed");
        for (tick, (n, f)) in near.iter().zip(&far).enumerate() {
            assert_eq!(n, f, "tick {tick}: near {n:?}, far {f:?}");
        }
    }

    /// A jump's top clears a ledge two levels up and falls short of one
    /// three levels up: one level past what a step climbs.
    #[test]
    fn a_jump_climbs_one_level_past_a_step() {
        let top = JUMP_ASCENT * JUMP_DURATION_MS as f32;
        assert!(top > 2.0 * RISE, "a jump of {top} misses a two-level ledge");
        assert!(top < 3.0 * RISE, "a jump of {top} clears a three-level ledge");
    }

    /// On foot a level up is walked and two are refused; feet a jump over
    /// the ground they left top two and no more.
    #[test]
    fn a_level_is_walked_and_two_are_jumped() {
        let map = create_test_map();
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for (q, z) in [(0, 0), (1, 1), (-1, 2), (2, 3)] {
            map.insert(Qrz { q, r: 0, z }, ground);
        }
        let nntree = create_test_nntree();
        let (tile, floor) = (Qrz { q: 0, r: 0, z: 1 }, Some(Qrz { q: 0, r: 0, z: 0 }));
        let refused = |q: i32, y: f32| is_tile_blocked(tile, floor, Qrz { q, r: 0, z: 1 }, y, f32::INFINITY, &map, &nntree);
        assert!(!refused(1, 0.0), "a level up is refused on foot");
        assert!(refused(-1, 0.0), "two levels up are walked");
        assert!(!refused(-1, common::grid::JUMP as f32 * RISE), "a jump's height does not top two levels");
        // From a tile it shares no edge with the check is the levels' alone.
        assert!(refused(2, common::grid::JUMP as f32 * RISE), "a jump's height tops three levels");
    }

    /// Over broken ground, walkers sent every way, jumping as they go,
    /// never come to stand further over the ground they last stood on
    /// than a jump carries them from it. That ground is the surface,
    /// which climbs toward a tile a level up, so a jump from the top of a
    /// slope tops a level more than one from its tile's own.
    #[test]
    fn a_rise_is_topped_only_within_a_jump_of_the_ground_left() {
        let map = create_test_map();
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        const R: i32 = 14;
        // Broken ground: every kind of edge, walls among them, in reach of
        // every tile.
        let level = |q: i32, r: i32| {
            let h = (q.wrapping_mul(73_856_093) ^ r.wrapping_mul(19_349_663)).rem_euclid(97);
            match h % 8 {
                0 => 9 + h % 5,
                1 | 2 => 3 + h % 4,
                _ => h % 3,
            }
        };
        for q in -R..=R {
            for r in -R..=R {
                map.insert(Qrz { q, r, z: level(q, r) }, ground);
            }
        }
        let nntree = create_test_nntree();
        let (mut crossed, mut jumped) = (0, 0);
        for start in [(0, 0), (3, -2), (-4, 1), (2, 5), (-1, -6)] {
            for slot in 0..24 {
                let at = Qrz { q: start.0, r: start.1, z: level(start.0, start.1) + 1 };
                let mut input = MovementInput { position: Position::at_tile(at), turn: 1, ..walking(Heading::from_slot(slot), true) };
                let mut stood = (at, level(at.q, at.r));
                for tick in 0..1500 {
                    if tick % 40 == 0 && input.airtime.grounded() {
                        input.airtime = Air::Rising(JUMP_DURATION_MS);
                    }
                    let out = calculate_movement(input, 8, &map, &nntree);
                    let now: Qrz = out.position.tile + map.convert(out.position.offset);
                    if now.flat_distance(&Qrz { q: 0, r: 0, z: 0 }) >= R {
                        break;
                    }
                    if out.airtime.grounded() && (now.q, now.r) != (stood.0.q, stood.0.r) {
                        let up = level(now.q, now.r) - stood.1;
                        assert!(up <= common::grid::JUMP as i32 + 1, "went up {up} levels from {:?} to {now:?}", stood.0);
                        crossed += 1;
                        jumped += (up >= common::grid::JUMP as i32) as i32;
                        stood = (now, level(now.q, now.r));
                    }
                    let mut position = out.position;
                    position.rebase(position.reached(&map), &map);
                    input = MovementInput { position, heading: out.heading, since_step_ms: out.since_step_ms, airtime: out.airtime, ..input };
                }
            }
        }
        assert!(crossed > 500 && jumped > 5, "the walkers went nowhere: {crossed} tiles, {jumped} jumps");
    }

    #[test]
    fn feet_stay_on_the_surface() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let nntree = create_test_nntree();
        let out = calculate_movement(walking(Heading::from_slot(9), true), 300, &map, &nntree);
        let centre: Vec3 = map.convert(Qrz { q: 0, r: 0, z: 1 });
        let world = centre + out.position.offset;
        let here: Qrz = map.convert(world);
        let (floor, _) = map.get_by_qr(here.q, here.r).unwrap();
        assert!((world.y - surface_y(world.xz(), floor, &map)).abs() < 1e-5);
    }

    /// How deep the bodies in the water tests float: a little under a level.
    const DRAFT: f32 = 1.0;

    /// Flat ground at z = 0 out to `radius`, water standing at the z-level
    /// `w` over every tile with `q` at or below `shore`, and a walker of
    /// [`DRAFT`] standing on the ground at the centre.
    fn lake(w: i32, shore: i32) -> (Map, NNTree, MovementInput) {
        let map = create_test_map();
        flat_ground(&map, 6);
        for q in -6..=shore {
            for r in -6..=6 {
                map.set_water(q, r, Some(w));
            }
        }
        (map, create_test_nntree(), MovementInput { draft: DRAFT, ..walking(Heading::NORTH, false) })
    }

    /// Runs `input` `ms` milliseconds in `slice` millisecond steps.
    fn run(mut input: MovementInput, ms: i16, slice: i16, map: &Map, nntree: &NNTree) -> MovementInput {
        for _ in 0..ms / slice {
            let out = calculate_movement(input, slice, map, nntree);
            input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
        }
        input
    }

    /// Water deeper than its draft holds a body with its waterline on the
    /// surface, and the water is its floor; water shallower is waded, the
    /// feet on the bed.
    #[test]
    fn deep_water_floats_a_body_and_shallow_water_is_waded() {
        let (map, nntree, input) = lake(3, 6);
        let out = calculate_movement(input, 16, &map, &nntree);
        let water = water_y_from(input.position.tile, map.get_by_qr(0, 0).unwrap().0, &map).unwrap();
        assert!((out.position.offset.y - (water - DRAFT)).abs() < 1e-5, "held at {}, the water at {water}", out.position.offset.y);
        assert_eq!(out.airtime, Air::Grounded, "the water holds it up");
        assert!(swimming(out.position, DRAFT, &map));

        let (map, nntree, input) = lake(1, 6);
        let out = calculate_movement(input, 16, &map, &nntree);
        assert!(out.position.offset.y.abs() < 1e-5, "wading stands on the bed: {}", out.position.offset.y);
        assert!(!swimming(out.position, DRAFT, &map));
    }

    /// A river's surface slopes from one tile's water to the next where
    /// they stand in reach, and a body rides it: on the edge the two tiles
    /// share it is held at one height from either, between their middles'.
    #[test]
    fn a_body_rides_a_rivers_slope() {
        let map = create_test_map();
        flat_ground(&map, 6);
        map.set_water(0, 0, Some(common::grid::Ground::through(4.3)));
        map.set_water(1, 0, Some(common::grid::Ground::through(3.6)));
        let tile = Qrz { q: 0, r: 0, z: 0 };
        let across: Vec3 = map.convert(Qrz { q: 1, r: 0, z: 0 });
        let edge = across.xz() / 2.0;
        let (high, low) = (water_y_from(tile, map.get_by_qr(0, 0).unwrap().0, &map).unwrap(), water_y_from(tile, map.get_by_qr(1, 0).unwrap().0, &map).unwrap());
        let from_high = water_y_under(tile, edge, tile, &map).unwrap();
        let from_low = water_y_under(tile, edge, Qrz { q: 1, r: 0, z: 0 }, &map).unwrap();
        assert!((from_high - from_low).abs() < 1e-4, "the edge from either tile: {from_high} and {from_low}");
        assert!(from_high < high - 1e-3 && from_high > low + 1e-3, "{from_high} between {low} and {high}");
        assert!((water_y_under(tile, Vec2::ZERO, tile, &map).unwrap() - high).abs() < 1e-5, "its middle is the tile's own");
        assert!((support_y_from(tile, edge, tile, DRAFT, &map) - (from_high - DRAFT)).abs() < 1e-5, "a body floats on the slope");
    }

    /// A body that declares no draft walks the bed at any depth.
    #[test]
    fn a_body_that_never_floats_walks_the_bed() {
        let (map, nntree, input) = lake(6, 6);
        let input = MovementInput { draft: f32::INFINITY, ..input };
        let out = calculate_movement(input, 16, &map, &nntree);
        assert!(out.position.offset.y.abs() < 1e-5, "{}", out.position.offset.y);
        assert!(!swimming(out.position, f32::INFINITY, &map));
    }

    /// Dry ground is walked fastest, wading slower, and swimming slowest of
    /// all, however deep the water past its draft.
    #[test]
    fn the_deeper_the_water_the_slower_until_it_swims() {
        let reach = |w: Option<i32>| {
            let (map, nntree, input) = lake(w.unwrap_or(0), if w.is_some() { 6 } else { -7 });
            calculate_movement(MovementInput { moving: true, ..input }, 400, &map, &nntree).position.offset.xz().length()
        };
        let (dry, wading, swum, deeper) = (reach(None), reach(Some(1)), reach(Some(3)), reach(Some(6)));
        assert!(dry > wading && wading > swum, "dry {dry}, wading {wading}, swimming {swum}");
        assert!((swum - deeper).abs() < 1e-5, "swimming deeper went {deeper}, not {swum}");
    }

    /// A swimmer jumps from the water and comes back down onto it.
    #[test]
    fn a_jump_from_the_water_lands_back_on_it() {
        let (map, nntree, input) = lake(3, 6);
        let floating = calculate_movement(input, 16, &map, &nntree);
        let input = MovementInput { airtime: Air::Rising(JUMP_DURATION_MS), ..carried(input, &floating) };
        let up = calculate_movement(input, JUMP_DURATION_MS, &map, &nntree);
        assert!(up.position.offset.y > floating.position.offset.y + 1.0, "rose to {}", up.position.offset.y);
        let down = run(MovementInput { airtime: up.airtime, ..carried(input, &up) }, 2000, 16, &map, &nntree);
        assert_eq!(down.airtime, Air::Grounded, "still in the air");
        assert!((down.position.offset.y - floating.position.offset.y).abs() < 1e-5, "came down to {}", down.position.offset.y);
    }

    /// A walk off a ledge into deep water falls onto its surface, not the
    /// bed under it.
    #[test]
    fn a_fall_into_deep_water_lands_on_it() {
        let (map, nntree, input) = ledge();
        for q in 1..=6 {
            for r in -3..=3 {
                map.set_water(q, r, Some(2));
            }
        }
        let input = MovementInput { draft: DRAFT, ..input };
        let out = run(input, 2000, 16, &map, &nntree);
        let here: Qrz = out.position.tile + map.convert(out.position.offset);
        let water = water_y_from(out.position.tile, map.get_by_qr(here.q, here.r).unwrap().0, &map).expect("in the water");
        assert_eq!(out.airtime, Air::Grounded);
        assert!((out.position.offset.y - (water - DRAFT)).abs() < 1e-5, "landed at {}, the water at {water}", out.position.offset.y);
    }

    /// A swimmer walks out onto a bank one level above the water's, and
    /// jumps one two above.
    #[test]
    fn a_swimmer_walks_one_level_out_and_jumps_two() {
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        let east = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 });
        let out_onto = |bank: i32, jump: bool| {
            let (map, nntree, input) = lake(3, 0);
            for q in 1..=6 {
                for r in -6..=6 {
                    map.insert(Qrz { q, r, z: bank }, ground);
                }
            }
            // Floating near the bank, so a jump meets it high.
            let near = east.to_world_dir() * 0.55;
            let input = MovementInput { position: Position::new(input.position.tile, Vec3::new(near.x, 0.0, near.y)), ..input };
            let input = MovementInput { airtime: Air::Grounded, ..carried(input, &calculate_movement(input, 16, &map, &nntree)) };
            let input = MovementInput { heading: east, moving: true, airtime: if jump { Air::Rising(JUMP_DURATION_MS) } else { Air::Grounded }, ..input };
            let out = run(input, 400, 16, &map, &nntree);
            let here: Qrz = out.position.tile + map.convert(out.position.offset);
            here.q
        };
        // The water at 3 covers the level 2 and stands under 3.
        assert!(out_onto(3, false) > 0, "never walked out onto a bank one level up");
        assert_eq!(out_onto(4, false), 0, "walked up a bank two levels up");
        assert!(out_onto(4, true) > 0, "never jumped a bank two levels up");
    }

    /// Wading into deep water and swimming on reaches the same place however
    /// the time is sliced.
    #[test]
    fn swimming_is_independent_of_partition() {
        let (map, nntree, input) = lake(2, -1);
        for q in 0..=6 {
            for r in -6..=6 {
                map.set_water(q, r, Some(1));
            }
        }
        let west = Heading::from_hex(Qrz { q: -1, r: 0, z: 0 });
        let input = MovementInput { heading: west, moving: true, position: Position::at_tile(Qrz { q: 2, r: 0, z: 1 }), ..input };
        let whole = run(input, 1000, 1000, &map, &nntree);
        assert!(swimming(whole.position, DRAFT, &map), "never swam: {:?}", whole.position);
        for slice in [8, 10, 20, 25, 40, 50, 125] {
            let sliced = run(input, 1000, slice, &map, &nntree);
            assert!((whole.position.offset - sliced.position.offset).length() < 1e-3, "{slice} ms slices: {:?}, whole: {:?}", sliced.position, whole.position);
        }
    }

    /// A wall over the flat ground at `(q, r)`: too tall to jump.
    fn cliff(map: &Map, q: i32, r: i32) {
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        map.insert(Qrz { q, r, z: common::grid::JUMP as i32 + 1 }, ground);
    }

    /// A wall met at an angle is slid along: the heading's component along
    /// the face is kept and the rest is lost, so the run along the wall grows
    /// with the angle of incidence from nothing head-on, and the wall is
    /// never entered.
    #[test]
    fn a_wall_is_slid_along_by_the_angle_of_incidence() {
        let map = create_test_map();
        flat_ground(&map, 3);
        cliff(&map, 1, 0);
        let nntree = create_test_nntree();
        let here = Qrz { q: 0, r: 0, z: 1 };
        let wall = Qrz { q: 1, r: 0, z: 1 };
        let (normal, mid) = map.face(here, wall);
        let along = normal.perp();
        let centre: Vec3 = map.convert(here);
        let start = mid - normal * 0.1 - centre.xz();

        let run = |slot: u8| {
            let position = Position::new(here, Vec3::new(start.x, 0.0, start.y));
            let input = MovementInput { position, ..walking(Heading::from_slot(slot), true) };
            let out = calculate_movement(input, 50, &map, &nntree);
            let ended: Qrz = map.convert(centre + out.position.offset);
            assert_ne!((ended.q, ended.r), (wall.q, wall.r), "slot {slot} entered the wall");
            let moved = out.position.offset.xz() - start;
            assert!(moved.dot(normal) <= 0.1 + 1e-5, "slot {slot} passed the face");
            moved.dot(along)
        };

        // The face's normal is the slot-8 bearing; slots 3 to 13 press toward it.
        let runs: Vec<f32> = (3..=13).map(run).collect();
        assert!(runs[5].abs() < 1e-4, "head-on stands: {}", runs[5]);
        for pair in runs.windows(2) {
            assert!(pair[0] < pair[1], "the run along the face grows with the incidence: {runs:?}");
        }
    }

    /// A walk into a wall at an angle, along it and round its end reaches
    /// the same place in 16 ms and 125 ms slices, and walks on past it.
    #[test]
    fn a_slide_is_independent_of_partition() {
        let map = create_test_map();
        flat_ground(&map, 6);
        cliff(&map, 1, 0);
        let nntree = create_test_nntree();
        let input = walking(Heading::from_slot(9), true);

        let whole = calculate_movement(input, 1000, &map, &nntree);
        let mut sliced = input;
        let mut left = 1000;
        while left > 0 {
            let dt = left.min(16);
            let out = calculate_movement(sliced, dt, &map, &nntree);
            sliced.position = out.position;
            sliced.airtime = out.airtime;
            left -= dt;
        }
        assert!(whole.position.offset.abs_diff_eq(sliced.position.offset, 1e-3),
            "whole {:?} vs sliced {:?}", whole.position.offset, sliced.position.offset);

        let centre: Vec3 = map.convert(input.position.tile);
        let ended: Qrz = map.convert(centre + whole.position.offset);
        assert!(ended.q >= 1 && (ended.q, ended.r) != (1, 0), "walked on past the wall: {ended:?}");
    }

    /// Two walls meeting at a corner hold an entity pushed into it: each
    /// face's slide runs into the other, and the walk ends without progress.
    #[test]
    fn a_concave_corner_holds() {
        let map = create_test_map();
        flat_ground(&map, 3);
        cliff(&map, 1, 0);
        cliff(&map, 0, 1);
        let nntree = create_test_nntree();
        let into_corner = Heading::from_slot(10);
        let centre: Vec3 = map.convert(Qrz { q: 0, r: 0, z: 1 });

        let first = calculate_movement(walking(into_corner, true), 250, &map, &nntree);
        let input = MovementInput { position: first.position, ..walking(into_corner, true) };
        let more = calculate_movement(input, 250, &map, &nntree);

        let ended: Qrz = map.convert(centre + more.position.offset);
        assert_eq!((ended.q, ended.r), (0, 0), "held in the corner: {:?}", more.position.offset);
        assert!(more.position.offset.xz().abs_diff_eq(first.position.offset.xz(), 1e-4), "no progress once held");
    }

    /// High over flat ground, facing north.
    fn aloft(air: Air) -> MovementInput {
        let mut input = walking(Heading::NORTH, false);
        input.position.offset.y = 40.0 * RISE;
        MovementInput { airtime: air, ..input }
    }

    /// A press jumps from the ground, opens a glider in the air and lets
    /// it go again. A rider's jump is its horse's, and the glider it opens
    /// gets it off the horse, and nothing else.
    #[test]
    fn a_press_jumps_then_opens_a_glider_then_lets_it_go() {
        let settings = Settings::default();
        for afoot in [Status::default(), Status { burden: true, ..default() }] {
            let riding = Status { mounted: true, ..afoot };
            for before in [afoot, riding] {
                let mut status = before;
                let jumped = press(Air::Grounded, &mut status, &settings);
                assert!(matches!(jumped, Air::Rising(_)));
                assert_eq!(status, before, "a rider jumps on its horse");
                for air in [jumped, Air::Falling(300)] {
                    let mut status = before;
                    assert_eq!(press(air, &mut status, &settings), Air::Gliding, "from {air:?}");
                    assert_eq!(status, afoot, "it glides afoot");
                    assert!(matches!(press(Air::Gliding, &mut status, &settings), Air::Falling(_)));
                    assert_eq!(status, afoot, "and falls so");
                }
            }
        }
    }

    /// A glide sinks slower than a fall, carries its bearer ahead with no
    /// key held, and comes out the same however the time is sliced, at
    /// whatever an admin may set it to.
    #[test]
    fn a_glide_sinks_slowly_and_carries_ahead_whatever_the_partition() {
        let map = create_test_map();
        flat_ground(&map, 26);
        let nntree = create_test_nntree();
        for end in [|setting: Setting| setting.default(), |setting: Setting| setting.range().0, |setting: Setting| setting.range().1] {
            let mut settings = Settings::default();
            for setting in [Setting::GlidePace, Setting::GlideSink, Setting::GlideTurn] {
                settings.set(setting, end(setting));
            }
            let at = |air: Air, slice: i16| {
                let mut input = MovementInput { settings, ..aloft(air) };
                for _ in 0..1000 / slice {
                    let out = calculate_movement(input, slice, &map, &nntree);
                    input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
                }
                input
            };
            let (glided, fell) = (at(Air::Gliding, 1000), at(Air::Falling(0), 1000));
            assert_eq!(glided.airtime, Air::Gliding);
            assert!(glided.position.offset.y > fell.position.offset.y, "it sank no slower than it falls");
            assert!(glided.position.offset.y < aloft(Air::Gliding).position.offset.y, "it never sank");
            assert!(glided.position.offset.z < -1.0, "it was not carried north: {:?}", glided.position.offset);
            assert_eq!(fell.position.offset.xz(), Vec2::ZERO, "a fall with no key held goes nowhere");
            for slice in [8, 25, 40, 50, 125] {
                let sliced = at(Air::Gliding, slice);
                assert!((glided.position.offset - sliced.position.offset).length() < 1e-3, "{slice} ms slices: {:?} against {:?}", sliced.position, glided.position);
            }
        }
    }

    /// The ground ends a glide, and a glider let go falls on from the
    /// glide's own speed.
    #[test]
    fn landing_ends_a_glide_and_letting_go_falls_on_at_its_speed() {
        let map = create_test_map();
        flat_ground(&map, 40);
        let nntree = create_test_nntree();
        let mut input = aloft(Air::Gliding);
        input.position.offset.y = 2.0 * RISE;
        let landed = run(input, 4000, 16, &map, &nntree);
        assert_eq!(landed.airtime, Air::Grounded);
        let still = run(landed, 500, 16, &map, &nntree);
        assert_eq!(still.position.offset.xz(), landed.position.offset.xz(), "it glided on along the ground");

        let let_go = MovementInput { airtime: press(Air::Gliding, &mut Status::default(), &Settings::default()), ..aloft(Air::Gliding) };
        let (before, after) = (calculate_movement(aloft(Air::Gliding), 16, &map, &nntree), calculate_movement(let_go, 16, &map, &nntree));
        let (glide, fall) = (aloft(Air::Gliding).position.offset.y - before.position.offset.y, let_go.position.offset.y - after.position.offset.y);
        assert!(fall >= glide && fall < glide * 1.5, "the first tick of the fall drops {fall} against the glide's {glide}");
    }
    /// Ground with one tall circle standing in the way north, its centre
    /// and its top over the level a walker there is measured from.
    fn pillar() -> (Map, NNTree, Vec2, f32) {
        let map = create_test_map();
        flat_ground(&map, 12);
        let centre = Vec2::new(0.0, -3.0);
        map.set_solids((0, 0), &[(centre, 0.8, 2.0)]);
        (map, create_test_nntree(), centre, 2.0)
    }

    /// Nothing past the rings read reaches a walker, or it would stand
    /// inside what it had not met the moment it changed tiles.
    #[test]
    fn nothing_past_the_rings_read_reaches_a_walker() {
        let spacing = 3f32.sqrt() * common::grid::HEX_RADIUS;
        let share = common::SLOT_SHARE as f32 + common::SLOT_JITTER as f32;
        let out = Vec2::new(share, common::SLOT_JITTER as f32).length() * spacing;
        let trunks = common::cover::PINE_FORMS.iter().chain(&common::cover::DECIDUOUS_FORMS).map(|form| form.trunk * common::cover::tree_scale(form.height, 1.0));
        let widest = trunks.fold(common::cover::BOULDER_RADIUS * common::cover::BOULDER_LARGE, f32::max);
        let map = create_test_map();
        let nearest = Qrz::default().ring(FOOTPRINT_RINGS + 1).into_iter().map(|at| map.convert(at).xz().length()).fold(f32::INFINITY, f32::min);
        assert!(out + widest + WALKER_RADIUS + common::grid::HEX_RADIUS < nearest);
    }

    /// What stands is gone round by feet under its top and passed over by
    /// feet above it.
    #[test]
    fn a_glide_passes_over_what_it_is_above_and_goes_round_what_it_is_not() {
        let site = common::SITE_SLOTS[0][0];
        let cover = common::Cover::NONE.with(0, common::Content::Pine);
        let (map, nntree, trunk) = wood(cover, site);
        let height = solid_extent(cover, 0, -1, site).unwrap().1;
        let past = |y: f32| {
            let mut input = MovementInput { airtime: Air::Gliding, ..walking_from(trunk + Vec2::new(0.1, 1.5)) };
            input.position.offset.y = y;
            run(input, 320, 16, &map, &nntree).position.offset.xz()
        };
        let over = past(height + 2.0);
        assert!((over.x - trunk.x - 0.1).abs() < 1e-4 && over.y < trunk.y, "turned aside over the tree: {over:?} against {trunk:?}");
        let under = past(height * 0.5);
        assert!(under.distance(trunk) >= trunk_keep(cover) - 1e-3, "through the trunk: {under:?} against {trunk:?}");
    }

    /// A full tile keeps out feet under what stands in it, lets over feet
    /// above it, and one that is built on is closed at any height.
    #[test]
    fn a_full_tile_is_passed_over_from_above_unless_it_is_built_on() {
        let nntree = create_test_nntree();
        let map = create_test_map();
        flat_ground(&map, 3);
        let (floor, next) = (Some(Qrz { q: 0, r: 0, z: 0 }), Qrz { q: 1, r: 0, z: 1 });
        let refused = |y: f32| is_tile_blocked(Qrz { q: 0, r: 0, z: 1 }, floor, next, y, f32::INFINITY, &map, &nntree);
        wooded(&map, 1, 0, 2);
        assert!(refused(0.0) && refused(1.0) && !refused(100.0));
        let built = common::building::annexed_to(common::Cover::NONE, (1, 0), (2, 0)).and_then(common::building::annexed).unwrap();
        map.insert(Qrz { q: 1, r: 0, z: 0 }, EntityType::Decorator(Decorator { cover: built, is_solid: false }));
        assert!(refused(0.0) && refused(100.0), "over a building");
        // Come down in a wood, one walks out of it
        wooded(&map, 0, 0, 2);
        assert!(refused(0.0));
        wooded(&map, 1, 0, 2);
        assert!(!refused(0.0), "shut in the wood");
    }

    /// A glide that comes down on something lands on its top and stands
    /// there; walking off its edge is a fall to the ground, on the same
    /// moment however the time is sliced.
    #[test]
    fn coming_down_on_something_lands_on_its_top_and_walking_off_falls() {
        let (map, nntree, centre, top) = pillar();
        let mut input = MovementInput { airtime: Air::Falling(0), ..walking_from(centre) };
        input.moving = false;
        input.position.offset.y = top + 2.0;
        let stood = run(input, 2000, 16, &map, &nntree);
        assert_eq!(stood.airtime, Air::Grounded);
        assert!((stood.position.offset.y - top).abs() < 1e-3, "stood at {} on a top at {top}", stood.position.offset.y);
        assert_eq!(stood.position.offset.xz(), centre, "it was put aside");

        let off = MovementInput { moving: true, ..stood };
        let whole = run(off, 400, 400, &map, &nntree);
        assert!(matches!(whole.airtime, Air::Falling(_)), "never left the top: {:?}", whole.airtime);
        for slice in [8, 10, 16, 25, 40, 50, 80] {
            let sliced = run(off, 400, slice, &map, &nntree);
            assert_eq!(sliced.airtime, whole.airtime, "{slice} ms slices");
            assert!(sliced.position.offset.distance(whole.position.offset) < 1e-3, "{slice} ms slices: {:?} against {:?}", sliced.position.offset, whole.position.offset);
        }
        let down = run(whole, 1008, 16, &map, &nntree);
        assert_eq!((down.airtime, down.position.offset.y), (Air::Grounded, 0.0));
    }

    /// Over a crag, every tile of it full: a glide comes down on the rock
    /// wherever it meets it, and nothing there throws the body aside, sinks
    /// it in the rock or shuts it in.
    #[test]
    fn a_crag_is_come_down_on_and_walked_off() {
        let nntree = create_test_nntree();
        let map = create_test_map();
        flat_ground(&map, 16);
        let rock = (0..common::TILE_SLOTS as usize).fold(common::Cover::NONE, |cover, k| cover.with_boulder(k)).with_rock(common::Rock::Shale);
        for q in -3i32..=3 {
            for r in -3i32..=3 {
                if (q + r).abs() <= 3 {
                    map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover: rock, is_solid: false }));
                }
            }
        }
        for n in 0..96 {
            let heading = Heading::from_slot(n % 24);
            let mut input = MovementInput { heading, airtime: Air::Gliding, ..walking(heading, true) };
            input.position.offset = Vec3::new((n % 7) as f32 * 0.5 - 1.5, 2.0 + (n % 5) as f32 * 0.4, (n % 11) as f32 * 0.3 - 1.5);
            let farthest = MOVEMENT_SPEED * input.settings.share(Setting::GlidePace) * 16.0 + 1e-3;
            for tick in 0..500 {
                // Now and again it jumps, as one held against a taller rock does
                if tick % 60 == 59 && input.airtime == Air::Grounded {
                    input.airtime = press(input.airtime, &mut Status::default(), &input.settings);
                }
                let next = run(input, 16, 16, &map, &nntree);
                let moved = next.position.offset.xz().distance(input.position.offset.xz());
                assert!(moved <= farthest, "start {n}, tick {tick}: thrown {moved} from {:?} to {:?}", input.position.offset, next.position.offset);
                input = next;
                if input.position.offset.xz().length() > 10.0 {
                    break;
                }
            }
            assert!(input.position.offset.xz().length() > 10.0, "start {n} never left the crag: {:?}", input.position.offset);
            let stood = run(MovementInput { moving: false, airtime: Air::Falling(0), ..input }, 1600, 16, &map, &nntree);
            assert_eq!((stood.airtime, stood.position.offset.y), (Air::Grounded, 0.0), "start {n}");
        }
    }
    /// Pressed in between two circles that overlap, a walker stands in the
    /// corner between them or goes round the one it is not held by, never
    /// into either, the same however the time is sliced.
    #[test]
    fn a_walk_between_two_circles_is_never_carried_into_one() {
        let map = create_test_map();
        flat_ground(&map, 8);
        let nntree = create_test_nntree();
        let keeps = [(Vec2::new(-0.7, -3.0), 0.8 + WALKER_RADIUS), (Vec2::new(0.6, -3.3), 0.6 + WALKER_RADIUS)];
        map.set_solids((0, 0), &keeps.map(|(centre, keep)| (centre, keep - WALKER_RADIUS, 2.0)));
        for slot in [21, 22, 23, 0, 1, 2, 3] {
            for x in -8..=8 {
                let mut input = MovementInput { heading: Heading::from_slot(slot), ..walking_from(Vec2::new(x as f32 * 0.25, 0.0)) };
                let whole = run(input, 1600, 1600, &map, &nntree);
                for tick in 0..100 {
                    let next = run(input, 16, 16, &map, &nntree);
                    let (from, to) = (input.position.offset.xz(), next.position.offset.xz());
                    assert!(from.distance(to) <= MOVEMENT_SPEED * 16.0 + 1e-3, "slot {slot}, x {x}, tick {tick}: thrown from {from:?} to {to:?}");
                    assert!(keeps.iter().all(|(centre, keep)| to.distance(*centre) >= keep - 1e-3), "slot {slot}, x {x}, tick {tick}: in it at {to:?}");
                    input = next;
                }
                assert!(input.position.offset.distance(whole.position.offset) < 5e-3, "slot {slot}, x {x}: {:?} sliced against {:?}", input.position.offset, whole.position.offset);
            }
        }
    }
}
