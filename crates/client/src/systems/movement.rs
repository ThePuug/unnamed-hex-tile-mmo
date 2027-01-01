//! Movement on the client: the local player predicted from its open inputs,
//! every other entity brought to where its last intent has it and on from
//! there, and the tile updates, intents and displacements that re-anchor
//! them. All of it drives `VisualPosition`; `Position` is what physics says
//! and `Transform` is read from the visual alone.

use std::time::Duration;

use bevy::prelude::*;
use qrz::Convert;

use crate::components::{Displacing, Lies, RemoteMotion, Told};
use crate::resources::RenderOrigin;
use common_bevy::{
    components::{
        activation::Activating,
        behind::Behind,
        entity_type::{actor::ActorIdentity, EntityType},
        status::Status,
        heading::Heading,
        keybits::*,
        position::{Position, VisualPosition},
        ActorAttributes, Air, AirTime, Loc, Turn,
    },
    message::{Component, Event, *},
    moment::Moment,
    resources::{map::Map, InputQueues, Piece, Queued},
    settings::Settings,
    systems::bodies::Shut,
    systems::movement::{advance, calculate_movement, dash, press, shaken_off, support_y_from, Afoot, MovementInput, MovementOutput, MOVEMENT_SPEED, SERVER_TICK_MS, SPRINT_LAPSE_MS, TURN_REPEAT_MS},
    tuning::Tuning,
};

/// How far the server moved the local player off its prediction since the
/// metrics last read it: the furthest a `Confirm` put the player from where
/// its client predicted that input to leave it.
#[derive(Resource, Default)]
pub struct Corrections {
    pub furthest: f32,
}

/// What a build gives its player's walk.
#[derive(Clone, Copy, Debug)]
pub struct Gait {
    pub speed: f32,
    /// The share of its speed it keeps through its own blows
    /// (`ActorAttributes::pace_kept`)
    pub kept: f32,
}

impl Default for Gait {
    /// Of no build
    fn default() -> Self {
        Gait { speed: MOVEMENT_SPEED, kept: 0.0 }
    }
}

impl Gait {
    pub fn of(attrs: Option<&ActorAttributes>, tuning: &Tuning) -> Self {
        attrs.map_or(Gait::default(), |attrs| Gait { speed: attrs.movement_speed(), kept: attrs.pace_kept(tuning) })
    }
}

/// Interpolation span in fixed ticks. One tick completes inside a single
/// frame and reintroduces jitter on direction changes as the predicted point
/// shifts; two smooths it.
const VISUAL_TICKS: f32 = 2.0;

/// A simulated remote entity further than this many tile spacings from its
/// authoritative tile is snapped to it: further than the fastest goes in the
/// server's tick, which is how late it comes to the tile.
const DRIFT_LIMIT_TILES: f32 = 3.0;

/// Seconds a remote entity that has drifted off its tile takes to come back
/// to the tile's centre.
const LOC_SETTLE_SECS: f32 = 0.125;

/// Where snow lies about the local player, as its server has it by the same
/// calendar.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Snow<'w> {
    world: Option<(Res<'w, crate::resources::Server>, Res<'w, Time>, Res<'w, crate::systems::far::Solved>)>,
}

impl Snow<'_> {
    /// The level it lies over on the island `at` is on
    /// (`common_bevy::weather::snow_level`); none lies anywhere with no world.
    pub fn level(&self, at: &Position) -> i32 {
        self.world.as_ref().map_or(i32::MAX, |(server, time, solved)| {
            let biome = solved.0.cell_of(at.tile.q, at.tile.r).and_then(|cell| solved.0.biome(cell));
            common_bevy::weather::snow_level(server.wall(server.now(time.elapsed().as_millis())), biome)
        })
    }
}

/// Replays the local player's open inputs from its confirmed position and
/// turn state, and points the visual and `Heading` at the result.
/// `Position` and `Turn` are never written here; they are the confirmed
/// state. A slide under way draws the player itself (`apply_displace`).
pub fn predict_local_player(
    fixed_time: Res<Time<Fixed>>,
    origin: Res<RenderOrigin>,
    mut query: Query<(&Position, &Turn, &mut Heading, &mut Lies, &mut AirTime, &mut VisualPosition, Option<&ActorAttributes>, Option<&EntityType>), Without<Displacing>>,
    map: Res<Map>,
    mut buffers: ResMut<InputQueues>,
    (settings, tuning): (Res<Settings>, Res<Tuning>),
    snow: Snow,
) {
    let tick = fixed_time.timestep().as_secs_f32();

    for (ent, buffer) in buffers.iter_mut() {
        assert!(!buffer.queue.is_empty(), "Queue invariant violation: entity {ent} has empty queue");
        let Ok((position, turn, mut heading, mut lies, mut airtime, mut visual, attrs, typ)) = query.get_mut(ent) else { continue; };
        let (out, _) = replayed(&buffer.queue, *position, *turn, airtime.state, Gait::of(attrs, &tuning), typ, snow.level(position), &map, &settings);
        if *heading != out.heading { *heading = out.heading; }
        lies.0 = Some(out.trunk);
        airtime.step = out.airtime;
        buffer.at = Some(out.position);
        buffer.sprints = out.sprint_ms > 0;
        let predicted = origin.render(&map, &out.position);
        visual.interpolate_toward(predicted, tick * VISUAL_TICKS);
    }
}

/// The local player's state after every input of `queue`, oldest first,
/// and the status they leave it, run from its confirmed `position`, `turn`
/// and `air`, each input on what the one before it left, and on the status
/// it opened under where that had changed ([`Queued::under`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn replayed(
    queue: &std::collections::VecDeque<Queued>,
    position: Position,
    turn: Turn,
    air: Air,
    gait: Gait,
    typ: Option<&EntityType>,
    snow: i32,
    map: &Map,
    settings: &Settings,
) -> (MovementOutput, Status) {
    let mut status = Status::default();
    let start = MovementOutput { position, heading: turn.heading, since_step_ms: turn.since_step_ms, airtime: air, trunk: turn.trunk, sprint_ms: turn.sprint_ms, carry: turn.carry, fell_ms: 0 };
    let end = queue.iter().rev().fold(start, |at, queued| {
        status = queued.under.unwrap_or(status);
        let turn = Turn { heading: at.heading, since_step_ms: at.since_step_ms, trunk: at.trunk, sprint_ms: at.sprint_ms, carry: at.carry };
        replay(queued, at.position, turn, at.airtime, gait, &mut status, typ, snow, map, settings)
    });
    (end, status)
}

/// Where the local player stands with its open inputs played: what it
/// sees, and where the server has it but for the inputs still on the
/// wire. Its confirmed `Position` trails this by every input the server
/// has yet to close.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Predicted<'w, 's> {
    player: Query<'w, 's, (Entity, &'static Position, &'static Turn, &'static AirTime, Option<&'static ActorAttributes>, Option<&'static EntityType>), With<common_bevy::components::Actor>>,
    buffers: Res<'w, InputQueues>,
    map: Res<'w, Map>,
    settings: Res<'w, Settings>,
    tuning: Res<'w, Tuning>,
    snow: Snow<'w>,
}

impl Predicted<'_, '_> {
    /// The local player with its open inputs played, or None where there
    /// is none, or none that has inputs.
    fn played(&self) -> Option<(Entity, MovementOutput, Status)> {
        let (ent, position, turn, airtime, attrs, typ) = self.player.single().ok()?;
        let buffer = self.buffers.get(&ent)?;
        let (end, status) = replayed(&buffer.queue, *position, *turn, airtime.state, Gait::of(attrs, &self.tuning), typ, self.snow.level(position), &self.map, &self.settings);
        Some((ent, end, status))
    }

    /// The position, or None where there is no local player.
    pub fn position(&self) -> Option<Position> {
        let confirmed = || self.player.single().ok().map(|(_, position, ..)| *position);
        self.played().map(|(_, end, _)| end.position).or_else(confirmed)
    }

    /// The local player and what it rides, or None where there is none.
    /// It is off its horse from the press that opens its glider and from the
    /// bouncer that throws it, which the server's word of its status trails.
    pub fn rider(&self) -> Option<(Entity, Option<common::mount::Kind>)> {
        self.played().map(|(ent, _, status)| (ent, status.mounted))
    }
}

/// The local player's state after the input `queued`, run from `position`
/// with `turn`, `air` and `status` as the server runs it, in the pieces it
/// was sent in and what is still to be sent as the next, for the actor `typ`
/// names. `status` is left as the input leaves it.
#[allow(clippy::too_many_arguments)]
pub fn replay(
    queued: &Queued,
    position: Position,
    turn: Turn,
    mut air: Air,
    gait: Gait,
    status: &mut Status,
    typ: Option<&EntityType>,
    snow: i32,
    map: &Map,
    settings: &Settings,
) -> MovementOutput {
    let Event::Input { key_bits, dt: unsent, .. } = &queued.input else { unreachable!() };
    // A held player's keys do nothing, as on the server
    let key_bits = if Status::holds(Some(&*status)) { KeyBits::default() } else { *key_bits };
    let course = key_bits.course();
    let mut carry = turn.carry;
    air = shaken_off(air, status, settings);
    if key_bits.is_pressed(KB_JUMP) { air = press(air, course, typ, status, &mut carry, settings); }
    // Whether its player can pay for a dash is asked as the key is pressed
    if key_bits.is_pressed(KB_DASH) { air = dash(air, course, key_bits.faced(turn.heading, status.turn_pace(settings)), status, settings); }
    let start = MovementOutput { position, heading: turn.heading, since_step_ms: turn.since_step_ms, airtime: air, trunk: turn.trunk, sprint_ms: turn.sprint_ms, carry, fell_ms: 0 };
    let unsent = Piece { dt: *unsent, shut: queued.shut };
    queued.sent.iter().chain([&unsent]).fold(start, |at, &Piece { dt, shut }| {
        let turns = status.turn_pace(settings);
        let out = advance(MovementInput {
            position: at.position,
            heading: key_bits.faced(at.heading, turns),
            course,
            turn: key_bits.turn(),
            since_step_ms: at.since_step_ms,
            airtime: at.airtime,
            movement_speed: gait.speed,
            pace: status.pace(settings),
            turn_pace: turns,
            collides: true,
            frame: ActorIdentity::frame_of(typ, Some(&*status)),
            trunk: at.trunk,
            draft: ActorIdentity::draft_of(typ, Some(&*status)),
            shut,
            sprint_ms: at.sprint_ms,
            keeps: key_bits.keeps(gait.kept),
            halts: key_bits.halts(gait.kept) || status.mounted.is_some(),
            momentum: status.momentum(settings),
            carry: at.carry,
            afoot: Afoot::of(typ, Some(&*status), settings),
            settings: *settings,
        }, dt, map);
        common_bevy::systems::movement::settle(status, &out, snow, map);
        out
    })
}

/// How far `to` lies from `from`.
fn apart(from: &Position, to: &Position, map: &Map) -> Vec3 {
    let tiles: Vec3 = map.convert(to.tile - from.tile);
    tiles + to.offset - from.offset
}

/// Advances every remote entity by the fixed tick with the physics the
/// server runs, and points the visual at the result: to where its last intent
/// has it, over a tick of the server's ([`Told`]), and on from there as that
/// has it go. A displacing entity is driven by its slide instead.
pub fn simulate_remote(
    time: Res<Time>,
    fixed_time: Res<Time<Fixed>>,
    origin: Res<RenderOrigin>,
    mut query: Query<(Entity, &mut RemoteMotion, &Heading, &mut Lies, &mut Position, &mut AirTime, &mut VisualPosition, Option<&ActorAttributes>, Option<&Status>, Option<&EntityType>, Option<&Shut>, Option<&Activating>), Without<Displacing>>,
    buffers: Res<InputQueues>,
    map: Res<Map>,
    (settings, tuning): (Res<Settings>, Res<Tuning>),
) {
    let delta_us = time.delta().as_micros() as u32;
    let tick = fixed_time.timestep().as_secs_f32();

    for (ent, mut motion, heading, mut lies, mut position, mut airtime, mut visual, attrs, status, typ, shut, activating) in &mut query {
        if buffers.get(&ent).is_some() { continue; }
        // Only a player's pill goes round what stands in a tile.
        let identity = match typ {
            Some(common_bevy::components::entity_type::EntityType::Actor(a)) => Some(a.identity),
            _ => None,
        };
        let player = matches!(identity, Some(common_bevy::components::entity_type::actor::ActorIdentity::Player(_)));
        let pace = Status::pace_of(status, &settings);
        let gait = Gait::of(attrs, &tuning);
        // That it goes is the server's to say, and how fast through a blow its
        // build's
        let acts = activating.and_then(|activating| activating.0).is_some_and(|activation| activation.roots(0.0));
        let keeps = if player && acts && gait.kept > 0.0 { gait.kept } else { 1.0 };
        motion.residual_us += delta_us;
        let dt = (motion.residual_us / 1000) as u16;
        motion.residual_us %= 1000;
        let mut left = dt;
        while left > 0 {
            let input = MovementInput {
                position: *position,
                heading: *heading,
                course: motion.course,
                turn: 0,
                since_step_ms: TURN_REPEAT_MS,
                airtime: airtime.state,
                movement_speed: gait.speed,
                pace: identity.map_or(pace, |identity| identity.pace(pace)),
                turn_pace: Status::turn_pace_of(status, &settings),
                collides: player,
                frame: ActorIdentity::frame_of(typ, status),
                trunk: lies.0.unwrap_or(heading.radians()),
                draft: ActorIdentity::draft_of(typ, status),
                shut: shut.copied().unwrap_or_default(),
                sprint_ms: if motion.sprints { SPRINT_LAPSE_MS } else { 0 },
                keeps,
                halts: false,
                momentum: status.and_then(|status| status.momentum(&settings)),
                carry: motion.carry,
                afoot: Afoot::of(typ, status, &settings),
                settings: *settings,
            };
            if let Some(told) = motion.told.as_mut().filter(|told| told.to.is_none()) {
                let itself = calculate_movement(input, told.left_ms as i16, &map).position;
                told.to = Some(apart(&itself, &told.position, &map));
            }
            let ms = motion.told.map_or(left, |told| left.min(told.left_ms));
            let out = calculate_movement(input, ms as i16, &map);
            position.offset = out.position.offset;
            lies.0 = Some(out.trunk);
            airtime.state = out.airtime;
            motion.sprints = out.sprint_ms > 0;
            motion.carry = out.carry;
            left -= ms;
            if let Some(told) = motion.told.as_mut() {
                told.left_ms -= ms;
            }
            if let Some(told) = motion.told.take_if(|told| told.left_ms == 0) {
                (*position, motion.course, motion.sprints, motion.carry, airtime.state) = (told.position, told.course, told.sprints, told.carry, told.airtime);
            }
            airtime.step = airtime.state;
        }
        let off = motion.told.map_or(Vec3::ZERO, |told| told.off());
        visual.interpolate_toward(origin.render(&map, &position) + off, tick * VISUAL_TICKS);
    }
}

/// Runs what is drawn on by the clock its targets are set by: up to each fixed
/// tick before that sets one, and once the frame's ticks are run, on to where
/// between two the frame falls. Run on by whole frames instead, a frame two
/// ticks fall in leaps, which at sixty frames a second is one in fifteen.
/// Nothing reads it before Update, and `current()` holds from there on.
pub struct Interpolation;

impl Plugin for Interpolation {
    fn build(&self, app: &mut App) {
        app.init_resource::<PastTick>()
            .add_systems(FixedFirst, interpolate_to_tick)
            .add_systems(RunFixedMainLoop, interpolate_to_frame.in_set(RunFixedMainLoopSystems::AfterFixedMainLoop));
    }
}

/// How far past the last fixed tick what is drawn has been run, in seconds.
#[derive(Resource, Default)]
struct PastTick(f32);

fn interpolate_to_tick(tick: Res<Time<Fixed>>, mut past: ResMut<PastTick>, mut query: Query<&mut VisualPosition>) {
    let left = tick.timestep().as_secs_f32() - std::mem::take(&mut past.0);
    for mut visual in &mut query {
        visual.advance(left);
    }
}

fn interpolate_to_frame(tick: Res<Time<Fixed>>, mut past: ResMut<PastTick>, mut query: Query<&mut VisualPosition>) {
    let to = tick.overstep().as_secs_f32();
    let left = to - std::mem::replace(&mut past.0, to);
    for mut visual in &mut query {
        visual.advance(left);
    }
}

/// Has each remote entity an intent tells of come to where that has it
/// ([`Told`]), from wherever it is drawn: one told again before it was there
/// is taken as having been. One that slides goes there once its slide is over.
/// The local player is predicted from input and skips its own.
pub fn apply_intent(
    mut reader: MessageReader<Do>,
    mut query: Query<(&mut Position, &mut Heading, &mut AirTime, &mut RemoteMotion, &mut Status)>,
    buffers: Res<InputQueues>,
    map: Res<Map>,
) {
    for message in reader.read() {
        let Do { event: Event::MovementIntent { ent, position, heading, course, airtime, burdened, sprints, carry } } = message else { continue };
        let ent = *ent;
        if buffers.get(&ent).is_some() { continue; }
        let Ok((mut position0, mut heading0, mut airtime0, mut motion, mut status)) = query.get_mut(ent) else { continue; };
        if status.burden != *burdened { status.burden = *burdened; }
        if *heading0 != *heading { *heading0 = *heading; }
        let mut from = Vec3::ZERO;
        if let Some(told) = motion.told.take() {
            from = apart(&told.position, &position0, &map) + told.off();
            (*position0, motion.course, motion.sprints, motion.carry, airtime0.state) = (told.position, told.course, told.sprints, told.carry, told.airtime);
        }
        // On the tile it has reached, as the server has it by then
        let mut position = *position;
        position.rebase(position.reached(&map), &map);
        motion.told = Some(Told { position, course: *course, sprints: *sprints, carry: *carry, airtime: *airtime, left_ms: SERVER_TICK_MS, from, to: None });
    }
}

/// Ends each slide whose time is up, handing what is drawn back to what
/// moves it otherwise, and starts each the server tells of: a
/// terrain-following slide to its destination over its duration, for the
/// local player and remote entities alike, marked `Displacing` for that
/// long.
pub fn apply_displace(
    origin: Res<RenderOrigin>,
    time: Res<Time>,
    mut commands: Commands,
    mut reader: MessageReader<Do>,
    mut query: Query<(&Loc, &Heading, &mut Lies, &mut VisualPosition, Option<&EntityType>, Option<&Status>)>,
    sliding: Query<(Entity, &Displacing)>,
    map: Res<Map>,
) {
    let now = Moment::ZERO + time.elapsed();
    for (ent, _) in sliding.iter().filter(|(_, displacing)| now >= displacing.ends_at) {
        commands.entity(ent).try_remove::<Displacing>();
    }
    for message in reader.read() {
        let Do { event: Event::Displace { ent, destination, duration_ms, around } } = message else { continue };
        let (ent, destination, duration_ms) = (*ent, *destination, *duration_ms);
        let Ok((loc, heading, mut lies, mut visual, typ, status)) = query.get_mut(ent) else { continue; };
        // Flung out along its way, its trunk is straight behind it
        lies.0 = Some(heading.radians());

        // The floors it crosses: round `around` on its ring, or the
        // straightest way over the ground, which is what a tile with no
        // floor loaded leaves a ring too. `Loc` and the destination stand a
        // level up.
        let from = map.stood(**loc).unwrap_or(**loc);
        let to = map.stood(destination).unwrap_or(destination - qrz::Qrz::Z);
        let circle = around.and_then(|centre| centre.circling(**loc, destination).into_iter().map(|tile| map.stood(tile)).collect::<Option<Vec<_>>>()).filter(|floors| floors.len() > 1);
        let floors = circle.unwrap_or_else(|| map.greedy_path(from, to, loc.flat_distance(&destination) as usize));
        let floors = if floors.is_empty() { vec![to] } else { floors };
        let draft = ActorIdentity::draft_of(typ, status);
        visual.interpolate_along_path(&slid_over(from, &floors, draft, &map, &origin), duration_ms as f32 / 1000.0);

        if let Ok(mut e) = commands.get_entity(ent) {
            e.insert(Displacing { destination, ends_at: now + Duration::from_millis(duration_ms as u64), around: *around });
        }
    }
}

/// The way a slide of a body that floats at `draft` is drawn from over
/// `from` across `floors`, rendered: over what holds the body up there, the
/// ground or the water, by each edge it crosses and each centre it comes
/// to, between which the surface runs straight.
fn slid_over(from: qrz::Qrz, floors: &[qrz::Qrz], draft: f32, map: &Map, origin: &RenderOrigin) -> Vec<Vec3> {
    let centre = |floor: qrz::Qrz| origin.render_tile(map, floor).xz();
    let held = |xz: Vec2, floor: qrz::Qrz| Vec3::new(xz.x, support_y_from(origin.tile(), xz, floor, draft, map), xz.y);
    let steps = std::iter::once(&from).chain(floors).zip(floors);
    steps
        .flat_map(|(&from, &to)| {
            let edge = (from.flat_distance(&to) == 1).then(|| held((centre(from) + centre(to)) / 2.0, from));
            edge.into_iter().chain([held(centre(to), to)])
        })
        .collect()
}

/// Applies a `Loc` update to the entity's position and visual. A slide in
/// progress re-anchors the position when its destination arrives, leaving
/// what is drawn to the slide, and ignores tiles short of it; any other
/// remote entity is re-anchored to the tile, keeping its world position
/// unless it has drifted past [`DRIFT_LIMIT_TILES`], when it goes to the
/// tile's centre; and the local player keeps its confirmed position, which
/// carries its own tile. However far it is from the last, a `Loc` is a step: only a
/// `Teleport` jumps ([`do_teleport`]).
pub fn do_loc(
    mut reader: MessageReader<Do>,
    mut query: Query<(&mut Loc, &mut Position, &mut VisualPosition, Option<&Displacing>, Option<&mut Behind>, Option<&mut RemoteMotion>)>,
    buffers: Res<InputQueues>,
    map: Res<Map>,
    origin: Res<RenderOrigin>,
) {
    let drift_limit = DRIFT_LIMIT_TILES * 3f32.sqrt() * map.radius();

    for message in reader.read() {
        let Do { event: Event::Incremental { ent, component: Component::Loc(loc) } } = message else { continue };
        let (ent, loc) = (*ent, *loc);
        let Ok((mut loc0, mut position, mut visual, displacing, behind, motion)) = query.get_mut(ent) else { continue; };
        // The tile's centre as drawn.
        let centre: Vec3 = origin.render_tile(&map, *loc);
        let is_local = buffers.get(&ent).is_some();

        if let Some(displacing) = displacing {
            if loc.flat_distance(&displacing.destination) == 0 {
                *position = Position::at_tile(*loc);
                motion.into_iter().for_each(|mut motion| motion.told = None);
            }
        } else if !is_local {
            let mut rebased = *position;
            rebased.rebase(*loc, &map);
            if rebased.offset.xz().length() > drift_limit {
                *position = Position::at_tile(*loc);
                motion.into_iter().for_each(|mut motion| motion.told = None);
                visual.interpolate_toward(centre, LOC_SETTLE_SECS);
            } else {
                *position = rebased;
            }
        }

        *loc0 = loc;
        // Each step as it is told, as the server took it
        if let Some(mut behind) = behind {
            behind.follow(loc, &map);
        }
    }
}

/// Stands each entity the server teleported at its tile, drawn there at
/// once. A `Loc` comes with it, which [`do_loc`] takes as a step, so the
/// two agree in either order.
pub fn do_teleport(
    mut reader: MessageReader<Do>,
    mut query: Query<(&mut Loc, &mut Position, &mut VisualPosition, Option<&mut RemoteMotion>)>,
    map: Res<Map>,
    origin: Res<RenderOrigin>,
) {
    for message in reader.read() {
        let Do { event: Event::Teleport { ent, qrz } } = message else { continue };
        let Ok((mut loc, mut position, mut visual, motion)) = query.get_mut(*ent) else { continue };
        *loc = Loc::new(*qrz);
        *position = Position::at_tile(*qrz);
        motion.into_iter().for_each(|mut motion| motion.told = None);
        visual.snap_to(origin.render_tile(&map, *qrz));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::grid::{HEX_RADIUS, RISE};
    use common_bevy::components::entity_type::decorator::Decorator;
    use qrz::Qrz;

    fn input(seq: usize, key_bits: u16, dt: u16) -> Event {
        Event::Input { ent: Entity::PLACEHOLDER, key_bits: KeyBits::from(key_bits), dt, seq: seq as u8 }
    }

    /// What lays hold of a player holds it from where it stood: the ground
    /// it covered by the input before is as it covered it.
    #[test]
    fn a_stun_moves_nothing_walked_before_it() {
        let map = Map::new(qrz::Map::new(HEX_RADIUS, RISE));
        for (q, r) in (-20..=20).flat_map(|q| (-20..=20).map(move |r| (q, r))) {
            map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
        }
        let start = Position::at_tile(Qrz { q: 0, r: 0, z: 1 });
        let run = |queue: Vec<Queued>| replayed(&queue.into(), start, Turn::default(), Air::Grounded, Gait::default(), None, i32::MAX, &map, &Settings::default()).0.position;
        let walked = Queued { under: Some(Status::default()), ..Queued::next(input(0, KB_FORWARD, 900)) };
        let mut stunned = Status::default();
        stunned.hold(1.0);
        let held = Queued { under: Some(stunned), ..Queued::next(input(1, KB_FORWARD, 300)) };
        let at = run(vec![walked.clone()]);
        assert_ne!(at, start);
        assert_eq!(run(vec![held, walked]), at);
    }

    /// A slide goes by every edge and every centre at the height of the
    /// ground drawn there, to its end however far that is.
    #[test]
    fn a_slide_keeps_to_the_ground_all_the_way() {
        let map = Map::new(qrz::Map::new(HEX_RADIUS, RISE));
        for (q, r) in (-20..=20).flat_map(|q| (-20..=20).map(move |r| (q, r))) {
            map.insert(Qrz { q, r, z: (q.rem_euclid(6) - 3).abs() }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
        }
        let origin = RenderOrigin::default();
        let floor = |q: i32| map.get_by_qr(q, 0).unwrap().0;
        let floors: Vec<Qrz> = (1..=9).map(floor).collect();
        let way = slid_over(floor(0), &floors, f32::INFINITY, &map, &origin);
        let mut visual = VisualPosition::at(origin.render_tile(&map, floor(0) + Qrz::Z));
        visual.interpolate_along_path(&way, 1.0);
        while !visual.advance(0.01) {
            let at = visual.current();
            let under = map.stood(origin.tile_at(&map, at)).unwrap();
            assert!((at.y - support_y_from(origin.tile(), at.xz(), under, f32::INFINITY, &map)).abs() < 0.05, "off the ground at {at}");
        }
        assert_eq!(visual.current().xz(), origin.render_tile(&map, floor(9)).xz());
    }

    /// A remote entity that sets off, comes round and stops, told of each tick
    /// of the server's as that ends and a frame early or late, is drawn going no
    /// way but its own and at its own pace, and comes to stand where it does.
    #[test]
    fn what_a_remote_entity_is_told_it_comes_to_and_never_leaps_to() {
        use bevy::time::TimeUpdateStrategy;
        const FRAME: Duration = Duration::from_millis(8);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_message::<Do>();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.init_resource::<RenderOrigin>().init_resource::<InputQueues>().init_resource::<Settings>().init_resource::<Tuning>();
        let map = Map::new(qrz::Map::new(HEX_RADIUS, RISE));
        for (q, r) in (-20..=20).flat_map(|q| (-20..=20).map(move |r| (q, r))) {
            map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
        }
        // The server's walk: it stands, runs, comes round a bearing a tick as it
        // runs and stands again; what is told of it, and where it ends
        let start = Position::at_tile(Qrz { q: 0, r: 0, z: 1 });
        let (mut at, mut heading, mut sent) = (start, Heading::NORTH, (Heading::NORTH, None));
        let mut told: std::collections::VecDeque<(Duration, Event)> = default();
        for tick in 1..=30u32 {
            let course = (4..24).contains(&tick).then_some(common_bevy::components::heading::Course::AHEAD);
            heading = heading.turned((10..16).contains(&tick) as i32);
            at = advance(MovementInput { position: at, heading, course, trunk: heading.radians(), ..standing() }, SERVER_TICK_MS, &map).position;
            if sent != (heading, course) {
                let uneven = FRAME * (tick * 7 % 3);
                told.push_back((Duration::from_millis(SERVER_TICK_MS as u64) * tick + uneven, Event::MovementIntent { ent: Entity::PLACEHOLDER, position: at, heading, course, airtime: Air::Grounded, burdened: false, sprints: false, carry: default() }));
                sent = (heading, course);
            }
        }
        let ends = RenderOrigin::default().render(&map, &at);
        let drawn = VisualPosition::at(RenderOrigin::default().render(&map, &start));
        app.insert_resource(map);
        app.add_plugins(Interpolation).add_systems(FixedUpdate, simulate_remote).add_systems(Update, apply_intent);
        let ent = app.world_mut().spawn((start, Heading::NORTH, Lies(None), AirTime::default(), drawn, RemoteMotion::default(), Status::default())).id();
        let whole = MOVEMENT_SPEED * FRAME.as_millis() as f32;
        let mut last = drawn.current();
        for n in 0..600 {
            while told.front().is_some_and(|&(when, _)| when <= FRAME * n) {
                let mut event = told.pop_front().unwrap().1;
                *event.ent_mut().unwrap() = ent;
                app.world_mut().write_message(Do { event });
            }
            app.update();
            let here = app.world().get::<VisualPosition>(ent).unwrap().current();
            let gone = (here - last).xz();
            let ahead = gone.dot(app.world().get::<Heading>(ent).unwrap().to_world_dir());
            assert!(ahead > -0.1 * whole && gone.length() < 1.5 * whole, "at {:?} it goes {gone}, {ahead} of it ahead, and {whole} at its pace", FRAME * n);
            last = here;
        }
        assert!(told.is_empty() && last.distance(ends) < 0.01, "it stands at {last} and the server has it at {ends}");
    }

    /// What goes at one pace is drawn going at one pace, whatever share of the
    /// frames a second the ticks are.
    #[test]
    fn a_steady_pace_is_drawn_steady_at_any_frame_rate() {
        use bevy::time::TimeUpdateStrategy;
        for frames in [30, 60, 64, 75, 144] {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, Interpolation));
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(1) / frames));
            let ent = app.world_mut().spawn(VisualPosition::default()).id();
            app.add_systems(FixedUpdate, |tick: Res<Time<Fixed>>, mut at: Local<f32>, mut visuals: Query<&mut VisualPosition>| {
                *at += 15.0 * tick.timestep().as_secs_f32();
                for mut visual in &mut visuals {
                    visual.interpolate_toward(Vec3::X * *at, tick.timestep().as_secs_f32() * VISUAL_TICKS);
                }
            });
            let whole = 15.0 / frames as f32;
            let mut last = 0.0;
            for n in 0..200 {
                app.update();
                let here = app.world().get::<VisualPosition>(ent).unwrap().current().x;
                assert!(n < 60 || (here - last - whole).abs() < 0.02 * whole, "at {frames} a second a frame goes {} and not {whole}", here - last);
                last = here;
            }
        }
    }

    /// One on two legs that stands at the origin, on open ground
    fn standing() -> MovementInput {
        MovementInput {
            position: Position::default(),
            heading: Heading::NORTH,
            course: None,
            turn: 0,
            since_step_ms: TURN_REPEAT_MS,
            airtime: Air::Grounded,
            movement_speed: MOVEMENT_SPEED,
            pace: 1.0,
            turn_pace: 1.0,
            collides: false,
            frame: None,
            trunk: 0.0,
            draft: f32::INFINITY,
            shut: Shut::NONE,
            sprint_ms: 0,
            momentum: None,
            carry: default(),
            keeps: 1.0,
            halts: false,
            afoot: None,
            settings: Settings::default(),
        }
    }

    /// Each queued input is replayed on what the one before it left: a
    /// rider rides up to the press that opens its glider and is afoot from
    /// it on, through the glide and the fall after, before the server has
    /// said so.
    #[test]
    fn a_rider_is_replayed_afoot_from_the_press_that_opens_its_glider() {
        let map = Map::new(qrz::Map::new(HEX_RADIUS, RISE));
        for (q, r) in (-20..=20).flat_map(|q| (-20..=20).map(move |r| (q, r))) {
            map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
        }
        let mut aloft = Position::at_tile(Qrz { q: 0, r: 0, z: 1 });
        aloft.offset.y = 40.0 * RISE;
        let run = |keys: &[u16], status: Option<&Status>| {
            let mut queue: std::collections::VecDeque<Queued> = keys.iter().enumerate().rev().map(|(seq, &key_bits)| Queued::next(input(seq, key_bits, 120))).collect();
            queue.back_mut().unwrap().under = status.copied();
            replayed(&queue, aloft, Turn::default(), Air::Falling(100), Gait::default(), None, i32::MAX, &map, &Settings::default())
        };
        let riding = Status { mounted: Some(common::mount::Kind::Horse), ..default() };

        let opened = [KB_JUMP | KB_FORWARD, KB_FORWARD | KB_RIGHT, KB_JUMP | KB_FORWARD, KB_FORWARD, KB_FORWARD | KB_RIGHT];
        assert_eq!(run(&opened, Some(&riding)), run(&opened, None), "it glides and falls as one afoot");
        let rode = [KB_FORWARD, KB_JUMP | KB_FORWARD];
        assert_ne!(run(&rode, Some(&riding)), run(&rode, None), "it rode until the press");
    }
}
