pub mod chase;
pub mod hex_assignment;
pub mod perception;
pub mod trail;

use bevy::{ecs::query::QueryData, math::{Vec3, Vec3Swizzles}};
use common::body::{Frame, NOSE};
use qrz::{Convert, Qrz};

use common_bevy::{
    components::{behind::{spacing, Behind}, movement_intent_state::MovementIntentState, entity_type::{actor::ActorIdentity, EntityType}, heading::{Course, Heading, HEADING_SLOTS}, position::Position, status::Status, Air, AirTime, Loc, Turn},
    path::{first_over, stands_on},
    plugins::nntree::NNTree,
    resources::map::Map,
    settings::Settings,
    systems::{bodies::Shut, movement::{self, rise, rise_time, Climb}, physics::{self, Walk}, targeting::{is_in_facing_cone, Ground}},
};

/// The blows an NPC strikes, in this order round and round
/// (`activation::Cycle`): its kind's (`ActorIdentity::cycle`) unless it is
/// given others.
#[derive(bevy::prelude::Component, Clone, Debug)]
pub struct Bar(pub Vec<common_bevy::message::AbilityType>);

impl Bar {
    pub fn of(kind: common_bevy::components::entity_type::actor::ActorIdentity) -> Self {
        Self(kind.cycle().to_vec())
    }
}

/// How far an NPC looks for a target, in tiles, whatever it chases with.
pub const ACQUISITION_RANGE: u32 = 25;

/// What an NPC at `loc` spots within `range`, measured as its swing
/// measures reach (`Loc::distance`, the first level of height between
/// free). The tree counts every level, so never more than one past that:
/// it is searched a tile wider and the reach measure decides.
pub fn spotted(nntree: &NNTree, loc: Loc, range: u32) -> impl Iterator<Item = bevy::prelude::Entity> + '_ {
    let wider = range as i64 + 1;
    nntree.within_tiles(loc, wider)
        .filter(move |nn| nn.loc.distance(&loc) <= range as i32)
        .map(|nn| nn.ent)
}

/// The living hostiles to `side` that `ent` at `loc` spots within `range`
/// ([`spotted`]), itself left out: each other's side and health as
/// `lookup` finds them, None for one with neither.
pub fn hostiles_near<'a>(
    nntree: &'a NNTree,
    ent: bevy::prelude::Entity,
    loc: Loc,
    range: u32,
    side: common_bevy::components::behaviour::Side,
    lookup: impl Fn(bevy::prelude::Entity) -> Option<(common_bevy::components::behaviour::Side, f32)> + 'a,
) -> impl Iterator<Item = bevy::prelude::Entity> + 'a {
    spotted(nntree, loc, range)
        .filter(move |&other| other != ent)
        .filter(move |&other| lookup(other).is_some_and(|(other_side, health)| side.is_hostile_to(other_side) && health > 0.0))
}

/// Whether a living hostile to `side` stands on `ground`, a burst's of
/// `ent`'s: each other's side and health as `lookup` finds them, None for one
/// with neither. A burst is struck at no one, so whoever it is will do.
pub fn catches(
    nntree: &NNTree,
    ent: bevy::prelude::Entity,
    ground: &Ground,
    side: common_bevy::components::behaviour::Side,
    lookup: impl Fn(bevy::prelude::Entity) -> Option<(common_bevy::components::behaviour::Side, f32)>,
) -> bool {
    nntree.tiles_within(ground.from(), ground.within() as i64 + 1)
        .filter(|nn| nn.ent != ent && ground.covers(nn.loc))
        .any(|nn| lookup(nn.ent).is_some_and(|(theirs, health)| side.is_hostile_to(theirs) && health > 0.0))
}

/// How far an NPC follows a target from its den, in tiles, before it gives
/// up and goes home.
pub const LEASH_DISTANCE: i32 = 60;

/// An NPC's body as its behaviour moves it: where it stands, which way it
/// faces, the turn clock that paces its turning as a player's is paced, its
/// airborne state, who it is and what it rides, which say how deep
/// water floats it, the tiles a foe's body shuts to it, what lies behind
/// it where it is longer than a tile, and what its clients are told of it.
#[derive(QueryData)]
#[query_data(mutable)]
pub struct Body {
    pub position: &'static mut Position,
    pub heading: &'static mut Heading,
    pub turn: &'static mut Turn,
    pub airtime: &'static mut AirTime,
    pub typ: Option<&'static EntityType>,
    pub status: Option<&'static Status>,
    pub shut: Option<&'static Shut>,
    pub behind: Option<&'static Behind>,
    pub intent: Option<&'static mut MovementIntentState>,
}

/// How many bearings off the line of its body one longer than a tile turns
/// its head, standing: as far as from one tile to the next.
const NECK: u8 = HEADING_SLOTS / 6;

/// The way one longer than a tile faces that lies on `lies`, its front first,
/// and has turned its head to the tile `to` as far as its [`NECK`] turns. None
/// for one over that very tile, which is before it whichever way it faces.
pub fn looks(lies: &[Loc], to: Qrz) -> Option<Heading> {
    let goal = Heading::between(**lies.first()?, to)?;
    let line = lies.get(1).and_then(|&last| Heading::between(*last, *lies[0]));
    Some(line.map_or(goal, |line| {
        let (way, steps) = line.turn_toward(goal);
        line.turned(way as i32 * steps.min(NECK) as i32)
    }))
}

/// How far along its way a body longer than a tile looks, in world units:
/// past what it runs in the server's tick, or it would be over what it goes by
/// before it looks again, and short of a tile, or it would cut the corner of
/// one.
const AHEAD: f32 = 1.25;

/// Every tile beside one of `over` that is none of them.
fn beside(over: &[Qrz]) -> impl Iterator<Item = Qrz> + '_ {
    let about = over.iter().flat_map(|&tile| qrz::DIRECTIONS.map(|step| tile + step));
    about.filter(|tile| over.iter().all(|of| of.flat_distance(tile) != 0))
}

impl BodyItem<'_, '_> {
    /// The tiles a foe's body shuts to it
    pub fn shut(&self) -> Shut {
        self.shut.copied().unwrap_or_default()
    }

    /// The floor tiles a body longer than a tile may back onto, nearest
    /// first, and the one past them (`Behind::backs_by`); none for any other.
    pub fn came(&self) -> Vec<Qrz> {
        self.behind.map_or(&[][..], Behind::backs_by).iter().map(|&tile| *tile - Qrz::Z).collect()
    }

    /// How it is laid out, on four legs
    fn frame(&self) -> Option<Frame> {
        ActorIdentity::frame_of(self.typ, self.status)
    }

    /// Whether it is longer than a tile and not laid out yet, as it is in the
    /// tick it is put in the world: a way it found then would be one for a
    /// body that turns where it stands.
    pub fn unlaid(&self) -> bool {
        self.behind.is_none() && matches!(self.typ, Some(EntityType::Actor(actor)) if actor.identity.length().is_some())
    }

    /// `climb` as its body, that goes `speed` world units a millisecond, has
    /// it ([`Climb::by`])
    pub fn climb(&self, climb: Climb, speed: f32) -> Climb {
        climb.by(self.frame().as_ref(), speed)
    }

    /// The floor tile it backs onto: the last it came from, or the one before
    /// a gap it was stretched over.
    fn backs_onto(&self, map: &Map) -> Option<Qrz> {
        self.behind?.left().iter().map(|&tile| *tile - Qrz::Z).find(|&tile| stands_on(map, tile))
    }

    /// Whether it stands by its hind legs alone, past an edge that is no
    /// walk ([`movement::hangs`]): on its way down, as one off the ground is.
    pub fn hangs(&self, map: &Map) -> bool {
        self.airtime.state.grounded() && movement::hangs(*self.position, self.turn.trunk, self.frame(), ActorIdentity::draft_of(self.typ, self.status), map)
    }

    /// Carries it `dt` milliseconds toward `goal`, turning on its turn clock
    /// and taking its `walk` once it faces the goal, at its own
    /// `movement_speed` and the `pace` its status leaves it (see
    /// [`physics::steer`]). The `Heading` is written only when it turns,
    /// since every change to it is sent to clients. Which way one that clings
    /// goes is told them with it, for on a face its motion does not say.
    #[allow(clippy::too_many_arguments)]
    pub fn steer(&mut self, goal: Heading, walk: Walk, movement_speed: f32, pace: f32, dt: i16, map: &Map, settings: &Settings) {
        self.steer_within(self.shut(), goal, walk, movement_speed, pace, dt, map, settings);
    }

    /// The same, with `shut` shut to it
    #[allow(clippy::too_many_arguments)]
    fn steer_within(&mut self, shut: Shut, goal: Heading, walk: Walk, movement_speed: f32, pace: f32, dt: i16, map: &Map, settings: &Settings) {
        let (frame, draft) = (self.frame(), ActorIdentity::draft_of(self.typ, self.status));
        let (offset, airtime) = physics::steer(*self.position, &mut self.turn, goal, walk, self.airtime.state, movement_speed, pace, frame, draft, shut, dt, map, settings);
        self.position.offset = offset;
        self.airtime.state = airtime;
        if let Some(intent) = self.intent.as_mut().filter(|_| self.behind.is_some()) {
            intent.course = match walk {
                Walk::Still => None,
                Walk::Forward => Some(Course::AHEAD),
                Walk::Backward => Some(Course::BACK),
            };
        }
        if *self.heading != self.turn.heading {
            *self.heading = self.turn.heading;
        }
    }

    /// Carries it `dt` milliseconds toward `next`: a neighbour of the floor
    /// tile `start` it stands on, one straight over a gap from it, or, further
    /// off, a corner of its way ([`corners`](common_bevy::path::corners)). It
    /// goes at the middle of that, wherever in its own tile it is: what its way
    /// goes past is shut to it ([`Self::on_foot`]), so where straight on leads over
    /// an edge it is carried along that and out by the right side. So any step a
    /// way was found by ([`Climb::takes`]) is one it walks, and none is judged
    /// again here. What it has to jump onto it turns to before it goes, since a
    /// turn taken walking is wider than a tile and may lead round one for good,
    /// and stops at the foot of until it jumps ([`Self::jump`]). A body longer
    /// than a tile goes round by the tiles of its way, `next` and `after` it
    /// ([`Self::rounds`]), and backs onto the one it came from.
    #[allow(clippy::too_many_arguments)]
    pub fn step_toward(&mut self, start: Qrz, next: Qrz, after: Option<Qrz>, movement_speed: f32, pace: f32, dt: i16, map: &Map, settings: &Settings) {
        let Some(along) = Heading::between(start, next) else {
            return;
        };
        let straight = || Heading::toward(self.position.offset, map.convert(next - self.position.tile)).unwrap_or(along);
        let shut = self.on_foot(start, next, map);
        if self.backs_onto(map) == Some(next) {
            // Facing as it came, and onto no foe with its end
            let walk = if self.behind.and_then(Behind::ends_on).is_some_and(|end| self.shut().holds(*end)) { Walk::Still } else { Walk::Backward };
            return self.steer_within(shut, straight().reversed(), walk, movement_speed, pace, dt, map, settings);
        }
        let goal = self.rounds(start, next, after, map).unwrap_or_else(straight);
        let arc = if self.behind.is_some() { physics::ROUND_ARC } else if Climb::rises(map, start, next).is_some() { 1 } else { physics::WALK_ARC };
        let walk = if self.turn.heading.turn_toward(goal).1 <= arc { Walk::Forward } else { Walk::Still };
        self.steer_within(shut, goal, walk, movement_speed, pace, dt, map, settings);
    }

    /// What is shut to it as it walks from the floor tile `start` toward `next`:
    /// what it would fall into past an edge, but `next`, and to one longer than a
    /// tile, which lies on each it goes over, every other tile.
    fn on_foot(&self, start: Qrz, next: Qrz, map: &Map) -> Shut {
        if self.behind.is_some() {
            return self.shut().keeping(start, beside(&[start, next]));
        }
        // What it may be on before it is asked again, and falls from
        let steps = std::iter::once(next).filter(|next| start.flat_distance(next) == 1);
        let ground: Vec<Qrz> = std::iter::once(start).chain(map.steps(start, Climb::WALK)).chain(steps).collect();
        let falls = ground.iter().flat_map(|&from| {
            let under = qrz::DIRECTIONS.into_iter().filter_map(move |step| map.stood(from + step + Qrz::Z));
            under.filter(move |floor| floor.z < from.z && !common::grid::walked(from.z, floor.z))
        });
        let past = falls.filter(|floor| ground.iter().chain([&next]).all(|on| on.flat_distance(floor) != 0));
        self.shut().keeping(start, past)
    }

    /// What is shut to it at `position` on a step off the ground to `onto`: every
    /// tile but those the step is over.
    fn aloft(&self, position: Position, onto: Qrz, map: &Map) -> Shut {
        let from = position.reached(map);
        self.shut().keeping(from, beside(&[from, first_over(from, onto), onto]))
    }

    /// Carries it `dt` milliseconds the way it faces, by its `walk`, off the
    /// ground on a step to `onto`, or over that, or on none.
    #[allow(clippy::too_many_arguments)]
    pub fn fly(&mut self, onto: Option<Qrz>, walk: Walk, movement_speed: f32, pace: f32, dt: i16, map: &Map, settings: &Settings) {
        let shut = onto.map_or(self.shut(), |onto| self.aloft(*self.position, onto, map));
        self.steer_within(shut, *self.heading, walk, movement_speed, pace, dt, map, settings);
    }

    /// The way a body longer than a tile goes from the floor tile `start` over
    /// the walk to `next` and on to the one `after` it: along the line it is to
    /// lie on, by the middle of each side it crosses, looking [`AHEAD`] along
    /// that, so it is coming round already as it comes to a bend. None for any
    /// other body, and where the step is no walk.
    fn rounds(&self, start: Qrz, next: Qrz, after: Option<Qrz>, map: &Map) -> Option<Heading> {
        let walks = |from: Qrz, to: Qrz| from.flat_distance(&to) == 1 && common::grid::walked(from.z, to.z);
        self.behind.filter(|_| walks(start, next))?;
        let (here, at) = (self.position.tile, self.position.offset);
        let middle = |tile: Qrz| -> Vec3 { map.convert(Qrz { z: here.z, ..tile } - here) };
        let over = |from: Qrz, to: Qrz| (middle(from) + middle(to)) / 2.0;
        let first = over(start, next);
        let then = after.filter(|&after| walks(next, after)).map_or(middle(next), |after| over(next, after));
        let past = AHEAD - first.xz().distance(at.xz());
        let aim = if past > 0.0 { first.lerp(then, (past / then.distance(first)).min(1.0)) } else { first };
        Heading::toward(at, aim)
    }

    /// Has it leave the ground of `at`, the floor tile it has come to, for
    /// `next` beside it, a ledge past a walk or a blockade, or over a gap from
    /// it, where the jump
    /// comes down on it, and returns whether it did: a jump that goes ahead
    /// all the way, or, where it `holds`, one that stops over it. It is the next
    /// tick's, so this is a tick's last act: clients are told of a body
    /// about to jump and draw the whole of it, where one that had begun
    /// would be well into it when they heard. One that clings strides over a
    /// gap, ahead or backing, and goes up and down a ledge on foot.
    #[allow(clippy::too_many_arguments)]
    pub fn jump(&mut self, at: Qrz, next: Qrz, holds: bool, movement_speed: f32, pace: f32, dt: i16, map: &Map, settings: &Settings) -> bool {
        // A jump's rise is reckoned from the tile's level: from ground that
        // dips under it, one climbs the dip too
        let dip = ((at.z + 1 - self.position.tile.z) as f32 * map.rise() - self.position.offset.y).max(0.0);
        // Its nose is held at the ledge until its feet are over that, and it
        // has as far to go before they come down: the slower it is, the
        // higher it springs, by less than another level. Over a gap it has
        // that to go too, and what is left before it, and springs as high as
        // it can for it
        let left = map.outline(self.position.tile, at).exit(self.position.offset.xz(), self.turn.heading.to_world_dir()).0;
        let wide = (at.flat_distance(&next) - 1) as f32 * spacing();
        let nose = self.frame().map_or(0.0, |_| NOSE);
        let most = if wide > 0.0 { rise(movement::BOUND_DURATION_MS as f32) } else { 0.9 * map.rise() };
        let across = if wide + nose > 0.0 { Climb::height(map, at, next).max(0.0) + movement::leap_over(if wide > 0.0 { wide + left } else { 0.0 }, nose, movement_speed * pace).min(most) } else { 0.0 };
        let jump = if self.behind.is_some() {
            (wide > 0.0).then(|| self.stride(at, next, map)).flatten()
        } else {
            let rises = if wide > 0.0 { Some(0.0) } else { Climb::rises(map, at, next).map(|rises| rise(rises as f32)) };
            rises.map(|rises| movement::jump(ActorIdentity::crouch_of(self.typ, self.status, settings), rise_time(rises.max(across) + dip).ceil() as i16))
        };
        let jump = jump.filter(|_| self.airtime.state.grounded());
        let jump = jump.filter(|&jump| self.flown(next, jump, holds, movement_speed, pace, dt, map, settings));
        self.airtime.state = jump.unwrap_or(self.airtime.state);
        jump.is_some()
    }

    /// The stride that takes a body that clings from the floor tile `at` over
    /// a gap onto `next` the way it goes: from the height of the ground at the
    /// one edge to that at the other. None where its way comes to no `next`.
    fn stride(&self, at: Qrz, next: Qrz, map: &Map) -> Option<Air> {
        let here = self.position.tile;
        let way = if self.backs_onto(map) == Some(next) { self.turn.heading.reversed() } else { self.turn.heading }.to_world_dir();
        let height = |place, floor| movement::support_y_from(here, place, floor, ActorIdentity::draft_of(self.typ, self.status), map);
        let (mut place, mut tile, mut edge) = (self.position.offset.xz(), at, None);
        for _ in 0..=2 * at.flat_distance(&next) {
            if tile.flat_distance(&next) == 0 {
                let (from, high) = edge?;
                let rises = (height(place, next) - high) / place.distance(from).max(1e-3);
                return Some(Air::Striding { rises: (rises * 1000.0) as i16, over: false });
            }
            let outline = map.outline(here, tile);
            let (far, side) = outline.exit(place, way);
            let (q, r) = outline.side(side).facing;
            place += way * far;
            edge = edge.or(Some((place, height(place, at))));
            tile = tile + Qrz { q, r, z: 0 };
        }
        None
    }

    /// How one in `air` goes on now to come down on `onto` from the tile it
    /// is over, by no other: ahead the whole way, or, where that carries it
    /// past, ahead until it is over that and then straight down. None where
    /// neither does.
    #[allow(clippy::too_many_arguments)]
    pub fn comes_down_on(&self, onto: Qrz, air: Air, movement_speed: f32, pace: f32, dt: i16, map: &Map, settings: &Settings) -> Option<Walk> {
        let flown = |holds: bool| self.flown(onto, air, holds, movement_speed, pace, dt, map, settings);
        if flown(false) {
            return Some(self.toward(onto, air, map));
        }
        let there = self.position.reached(map).flat_distance(&onto) == 0;
        flown(true).then_some(if there { Walk::Still } else { Walk::Forward })
    }

    /// How one in `air` goes on toward `onto`: ahead, or backing where it
    /// strides over a gap it has behind it.
    fn toward(&self, onto: Qrz, air: Air, map: &Map) -> Walk {
        let way = Heading::toward(self.position.offset, map.convert(onto - self.position.tile));
        match way {
            Some(way) if matches!(air, Air::Striding { .. }) && self.turn.heading.turn_toward(way).1 > HEADING_SLOTS / 4 => Walk::Backward,
            _ => Walk::Forward,
        }
    }

    /// Whether one in `air`, going on the way it faces, comes down on
    /// `onto`, holding once it is over it where it `holds`, and over nothing
    /// but the tiles between: the flight
    /// itself, run in the ticks of `dt` milliseconds it would take, so
    /// whatever slows it or bends the ledge counts as it will.
    #[allow(clippy::too_many_arguments)]
    fn flown(&self, onto: Qrz, mut air: Air, holds: bool, movement_speed: f32, pace: f32, dt: i16, map: &Map, settings: &Settings) -> bool {
        let (frame, draft) = (self.frame(), ActorIdentity::draft_of(self.typ, self.status));
        let (mut position, mut turn) = (*self.position, *self.turn);
        let from = position.reached(map);
        let (mut over, ahead) = (from, self.toward(onto, air, map));
        let between = |over: Qrz| from.flat_distance(&over) + over.flat_distance(&onto) == from.flat_distance(&onto);
        while dt > 0 && air.airborne() && between(over) && map.stood(over).is_some() {
            let facing = turn.heading;
            let walk = if holds && over.flat_distance(&onto) == 0 { Walk::Still } else { ahead };
            (position.offset, air) = physics::steer(position, &mut turn, facing, walk, air, movement_speed, pace, frame, draft, self.aloft(position, onto, map), dt, map, settings);
            over = position.reached(map);
        }
        air.grounded() && over.flat_distance(&onto) == 0
    }

    /// Carries it `dt` milliseconds backward toward `next`, a neighbour of
    /// the floor tile `start` it stands on at `loc`: it faces the way it
    /// came while that keeps the tile `watched` in its facing cone, and
    /// faces `watched` itself otherwise, so it gives ground without turning
    /// its back.
    #[allow(clippy::too_many_arguments)]
    pub fn back_toward(&mut self, loc: &Loc, start: Qrz, next: Qrz, watched: Qrz, movement_speed: f32, pace: f32, dt: i16, map: &Map, settings: &Settings) {
        let Some(away) = Heading::between(start, next) else {
            return;
        };
        let goal = match away.reversed() {
            facing if is_in_facing_cone(facing, *loc, Loc::new(watched)) => facing,
            facing => Heading::between(**loc, watched).unwrap_or(facing),
        };
        self.steer_within(self.on_foot(start, next, map), goal, Walk::Backward, movement_speed, pace, dt, map, settings);
    }

    /// Turns it to the tile `to` at once, standing where it is, as one locked
    /// on a foe is turned (`KeyBits::faced`): one that cannot turn at all, its
    /// `pace` none, stays as it is. Its hind legs come round in the `dt`
    /// milliseconds as they can.
    #[allow(clippy::too_many_arguments)]
    pub fn turn_to(&mut self, loc: &Loc, to: Qrz, pace: f32, dt: i16, map: &Map, settings: &Settings) {
        let Some(goal) = Heading::between(**loc, to).filter(|_| pace > 0.0) else { return };
        if self.turn.heading != goal {
            (self.turn.heading, *self.heading) = (goal, goal);
        }
        self.steer(goal, Walk::Still, 0.0, pace, dt, map, settings);
    }

    /// Turns it `dt` milliseconds toward the tile `to` at its `pace`,
    /// standing where it is: one longer than a tile no further off the line
    /// of its body than its [`NECK`] turns.
    #[allow(clippy::too_many_arguments)]
    pub fn face(&mut self, loc: &Loc, to: Qrz, pace: f32, dt: i16, map: &Map, settings: &Settings) {
        let lies: Vec<Loc> = std::iter::once(*loc).chain(self.behind.and_then(|behind| behind.left().first().copied())).collect();
        if let Some(goal) = looks(&lies, to) {
            self.steer(goal, Walk::Still, 0.0, pace, dt, map, settings);
        }
    }
}

#[cfg(test)]
mod spotting_tests {
    use super::*;
    use bevy::prelude::*;
    use common_bevy::plugins::nntree::{NNTreePlugin, NearestNeighbor};

    #[test]
    fn up_a_slope_a_hostile_is_spotted_as_reach_would_reach_it() {
        let mut app = App::new();
        app.add_plugins(NNTreePlugin);
        let here = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let (near, far) = (Entity::from_raw_u32(1).unwrap(), Entity::from_raw_u32(2).unwrap());
        let mut tree = app.world_mut().resource_mut::<NNTree>();
        // 24 out and two levels up: 25 as reach measures, 26 as the tree does
        tree.insert(NearestNeighbor::new(near, Loc::new(Qrz { q: 24, r: 0, z: 2 })));
        tree.insert(NearestNeighbor::new(far, Loc::new(Qrz { q: 25, r: 0, z: 2 })));
        let seen: Vec<Entity> = spotted(&tree, here, ACQUISITION_RANGE).collect();
        assert_eq!(seen, vec![near]);
    }
}
