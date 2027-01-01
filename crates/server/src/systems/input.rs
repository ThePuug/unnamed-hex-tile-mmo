//! Player input: the clock guard on client-timed inputs, their application
//! to physics with confirmation, and the movement intents other clients
//! simulate from.

use common_bevy::weather::snow_level;
use std::collections::HashMap;
use std::time::Duration;
use common_bevy::Moment;

use bevy::prelude::*;
use qrz::Convert;
use common_bevy::{
    components::{
        activation::{Activating, SETTLE}, heading::{Course, Heading}, keybits::*, movement_intent_state::MovementIntentState,
        position::Position, resources::{Endurance, Health, RespawnTimer}, status::Status, *,
    },
    message::{Event, *},
    resources::{map::Map, InputQueues},
    settings::Setting,
    systems::{bodies::{Held, Shut}, movement::{advance, dash, hurt, press, shaken_off, Afoot, MovementInput, MOVEMENT_SPEED}},
};
use common::network::Identity;
use crate::{network::ServerNet, *};
use common_bevy::tuning::Tuning;

/// Longest slice of time one input message may carry. Legitimate messages
/// carry a few ticks; this also keeps the i16 cast in physics unreachable.
pub const MAX_INPUT_DT_MS: u16 = 250;

/// Time a connection may have accepted ahead of real time. Above realistic
/// network bunching, so a stalled link never clamps; small enough that idle
/// or dead time banks less than a second of movement.
pub const CREDIT_CAP_MS: f32 = 1000.0;

/// Input messages accepted per second. A client sends about twenty; the
/// margin covers retransmit bunching.
pub const MAX_INPUTS_PER_SECOND: u16 = 256;

/// Time one input may accumulate before further extensions are dropped. The
/// client opens a new input every second, so only a misbehaving one gets here.
pub const MAX_OPEN_INPUT_MS: u16 = 2000;

/// Violations inside `VIOLATION_WINDOW` that disconnect the client.
pub const MAX_VIOLATIONS: u8 = 10;
pub const VIOLATION_WINDOW: Duration = Duration::from_secs(10);

/// Input time a client may still have applied, as it was `at` a moment of
/// `Time<Real>`: it refills as real time passes, up to `CREDIT_CAP_MS`.
#[derive(Clone, Copy, Debug)]
struct Credit {
    ms: f32,
    at: Moment,
}

impl Credit {
    /// The credit there is by `now`.
    fn by(&self, now: Moment) -> f32 {
        (self.ms + now.since(self.at).as_secs_f32() * 1000.0).min(CREDIT_CAP_MS)
    }
}

/// The clock guard for one character in the world (INV-007): every millisecond physics
/// applies for a player was drawn from this credit, which refills at real
/// time. Refilled from `Time<Real>`: the default clock is virtual and clamps
/// a long frame, which would refill less than clients legitimately sent.
/// Its moments are `Moment`s of that clock, so a refill is a span's float
/// and never an uptime's (anti-pattern 11).
#[derive(Debug)]
pub struct InputGuard {
    credit: Credit,
    messages: u16,
    window_start: Moment,
    violations: u8,
    violation_start: Moment,
    open_seq: u8,
    open_key_bits: KeyBits,
    open_dt: u16,
}

enum Verdict {
    Apply(u16),
    Drop,
    Violation(&'static str),
}

impl InputGuard {
    fn new(credit: Credit, now: Moment) -> Self {
        Self {
            credit,
            messages: 0,
            window_start: now,
            violations: 0,
            violation_start: now,
            open_seq: 1,
            open_key_bits: KeyBits::default(),
            open_dt: 0,
        }
    }

    fn accept(&mut self, now: Moment, key_bits: KeyBits, dt: u16, seq: u8) -> Verdict {
        self.credit = Credit { ms: self.credit.by(now), at: now };

        if now.since(self.window_start) >= Duration::from_secs(1) {
            self.messages = 0;
            self.window_start = now;
        }
        self.messages = self.messages.saturating_add(1);
        if self.messages > MAX_INPUTS_PER_SECOND {
            return Verdict::Violation("input rate");
        }
        if dt > MAX_INPUT_DT_MS {
            return Verdict::Violation("input dt");
        }

        if seq == self.open_seq.wrapping_add(1) {
            self.open_seq = seq;
            self.open_key_bits = key_bits;
            self.open_dt = 0;
        } else if seq == self.open_seq {
            if !key_bits.same_input(&self.open_key_bits) {
                return Verdict::Violation("input changed under its seq");
            }
            if dt == 0 || self.open_dt.saturating_add(dt) > MAX_OPEN_INPUT_MS {
                return Verdict::Drop;
            }
        } else {
            return Verdict::Violation("input seq");
        }

        let applied = dt.min(self.credit.ms as u16);
        self.credit.ms -= applied as f32;
        self.open_dt += applied;
        if applied < dt {
            debug!("input clamped: {dt} ms requested, {applied} ms of credit");
        }
        Verdict::Apply(applied)
    }

    /// Records a violation; true when the client has earned a disconnect.
    fn violate(&mut self, now: Moment) -> bool {
        if now.since(self.violation_start) >= VIOLATION_WINDOW {
            self.violations = 0;
            self.violation_start = now;
        }
        self.violations = self.violations.saturating_add(1);
        self.violations >= MAX_VIOLATIONS
    }
}

/// A guard to each character in the world, and what credit each player
/// who left still lacked: entering again gives back none of it but what
/// time has.
#[derive(Default, Resource)]
pub struct InputGuards {
    guards: HashMap<Entity, InputGuard>,
    left: HashMap<Identity, Credit>,
}

impl InputGuards {
    /// `identity`'s character enters the world as `ent`.
    pub fn enter(&mut self, ent: Entity, identity: Identity, now: Moment) {
        let credit = self.left.remove(&identity).unwrap_or(Credit { ms: CREDIT_CAP_MS, at: now });
        self.guards.insert(ent, InputGuard::new(credit, now));
    }

    /// `ent`, `identity`'s character, left the world.
    pub fn leave(&mut self, ent: Entity, identity: Identity, now: Moment) {
        self.left.retain(|_, credit| credit.by(now) < CREDIT_CAP_MS);
        if let Some(guard) = self.guards.remove(&ent) {
            self.left.insert(identity, guard.credit);
        }
    }
}

/// Passes each player input through its guard and forwards what may apply.
/// A new sequence is forwarded even with nothing to apply, since opening it
/// is what closes and confirms the previous one.
pub fn try_input(
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut guards: ResMut<InputGuards>,
    mut net: ResMut<ServerNet>,
    lobby: Res<Lobby>,
    time: Res<Time<Real>>,
    metrics: Res<crate::plugins::metrics::Metrics>,
) {
    let now = Moment::ZERO + time.elapsed();
    let (mut clamped_ms, mut drops, mut violations, mut disconnects) = (0.0, 0.0, 0.0, 0.0);
    for message in reader.read() {
        let Try { event: Event::Input { ent, key_bits, dt, seq } } = message else { continue };
        let (ent, key_bits, dt, seq) = (*ent, *key_bits, *dt, *seq);
        // One whose character left as it came is no one's
        let Some(guard) = guards.guards.get_mut(&ent) else { continue };
        let opened = seq == guard.open_seq.wrapping_add(1);
        match guard.accept(now, key_bits, dt, seq) {
            Verdict::Apply(applied) => {
                clamped_ms += (dt - applied) as f32;
                if applied > 0 || opened {
                    writer.write(Do { event: Event::Input { ent, key_bits, dt: applied, seq } });
                }
            }
            Verdict::Drop => drops += 1.0,
            Verdict::Violation(what) => {
                violations += 1.0;
                warn!("input violation from {ent}: {what}");
                if guard.violate(now) {
                    disconnects += 1.0;
                    if let Some(&client_id) = lobby.get_by_right(&ent) {
                        warn!("disconnecting {client_id}: repeated input violations");
                        net.disconnect(client_id);
                    }
                }
            }
        }
    }

    // The tightest connection's remaining credit: what is left before a
    // client's own timing starts being clamped.
    let lowest = guards.guards.values().map(|guard| guard.credit.by(now)).fold(f32::INFINITY, f32::min);
    use common::metrics::server as m;
    metrics.record(&m::INPUT_CREDIT, if lowest.is_finite() { lowest / CREDIT_CAP_MS * 100.0 } else { 100.0 });
    metrics.record(&m::INPUT_CLAMPED, clamped_ms);
    metrics.record(&m::INPUT_DROPS, drops);
    metrics.record(&m::INPUT_VIOLATIONS, violations);
    metrics.record(&m::INPUT_DISCONNECTS, disconnects);
}

/// Applies accepted inputs to physics in arrival order. The queue holds one
/// entry, the open input (INV-002); a message with the next sequence closes
/// it, confirming the position and turn state it left the entity at, and
/// replaces it in place. A dead player's keys do nothing, and its body still
/// comes down. A press that gets
/// a rider off its horse, or a bouncer that throws it off, is sent as the
/// whole of its status, behind the input before it, so its client replays
/// each on what it rode or walked. A press that dashes is paid for as it is taken, and is nothing where its
/// player has not the endurance for it, or has a parry under way. A fall it
/// comes down from takes its part of the player's health
/// (`movement::hurt`), which no build and no block spares. One that has a blow
/// or a skill under way goes nowhere but by a dash (`Activation::roots`).
pub fn apply(
    mut reader: MessageReader<Do>,
    mut commands: Commands,
    mut buffers: ResMut<InputQueues>,
    mut query: Query<(&mut Heading, &mut Turn, &mut Position, &mut AirTime, Option<&ActorAttributes>, Has<RespawnTimer>, Option<&mut Status>, Option<&common_bevy::components::entity_type::EntityType>, Option<&mut Endurance>, Option<&common_bevy::components::behaviour::Side>, Option<&mut MovementIntentState>, Option<&Activating>, Option<&mut Health>)>,
    map: Res<Map>,
    held: Res<Held>,
    (settings, tuning): (Res<common_bevy::settings::Settings>, Res<common_bevy::tuning::Tuning>),
    (clock, islands): (Option<(Res<combat::RunTime>, Res<Time>)>, Option<Res<crate::resources::islands::Islands>>),
) {
    for message in reader.read() {
        let Do { event: Event::Input { ent, key_bits, dt, seq } } = message else { continue };
        let (ent, key_bits, dt, seq) = (*ent, *key_bits, *dt, *seq);
        let Some(buffer) = buffers.get_mut(&ent) else { continue };
        let Ok((mut heading, mut turn, mut position, mut airtime, attrs, dead, kept, typ, endurance, side, intent, activating, health)) = query.get_mut(ent) else { continue };
        let Some(common_bevy::resources::Queued { input: front, .. }) = buffer.queue.front_mut() else {
            panic!("Queue invariant violation: entity {ent} has empty queue");
        };
        let Event::Input { seq: seq0, dt: dt0, .. } = front else { panic!("not input") };

        let opens = seq == seq0.wrapping_add(1);
        if opens {
            // Through commands: a reader and a writer of `Do` in one system is a
            // conflicting access (B0002).
            commands.write_message(Do { event: Event::Confirm { ent, seq: *seq0, position: *position, airtime: airtime.state, turn: *turn } });
            *front = Event::Input { ent, key_bits, dt, seq };
        } else if seq == *seq0 {
            *dt0 = dt0.saturating_add(dt);
        } else {
            continue;
        }

        let mut status = kept.as_deref().copied().unwrap_or_default();
        // A held or a dead player's keys do nothing; the client predicts it the same way
        let key_bits = if dead || Status::holds(Some(&status)) { KeyBits::default() } else { key_bits };
        // A blow or a skill under way keeps its player where it stands, whose
        // client sends no way to go meanwhile. As it begins and as it ends the two
        // sides have it a little apart, and nothing is made of a step there
        let now = clock.as_ref().map(|(runtime, time)| runtime.now(time));
        let skill = activating.and_then(|activating| activating.0).filter(|skill| skill.roots(kept_of(attrs, &tuning)));
        let rooted = skill.zip(now).is_some_and(|(skill, now)| skill.settled(now) && skill.left(now) > SETTLE);
        let goes = key_bits.course();
        let course = goes.filter(|_| !rooted);
        airtime.state = shaken_off(airtime.state, &status, &settings);
        // A press acts once, as its input opens: the messages that add
        // to an input carry the bit again.
        if opens && key_bits.is_pressed(KB_JUMP) && !rooted {
            airtime.state = press(airtime.state, course, typ, &mut status, &mut turn.carry, &settings);
        }
        let faced = key_bits.faced(turn.heading, status.turn_pace(&settings));
        if opens && key_bits.is_pressed(KB_DASH) {
            let cost = settings.get(Setting::DashCost) as f32;
            let dashed = dash(airtime.state, goes, faced, &status, &settings);
            let open = activating.is_some_and(Activating::parries);
            if let Some(mut endurance) = endurance.filter(|endurance| !open && dashed != airtime.state && endurance.state >= cost) {
                endurance.state -= cost;
                commands.write_message(Do { event: Event::Incremental { ent, component: common_bevy::message::Component::Endurance(*endurance) } });
                airtime.state = dashed;
                commands.trigger(combat::Dashed { ent });
            }
        }
        // A dash breaks it off
        let course = if matches!(airtime.state, common_bevy::components::Air::Dashing { .. }) { goes } else { course };
        if let Some(mut intent) = intent {
            intent.course = course;
        }
        let out = advance(MovementInput {
            position: *position,
            heading: faced,
            course,
            turn: key_bits.turn(),
            since_step_ms: turn.since_step_ms,
            airtime: airtime.state,
            movement_speed: attrs.map_or(MOVEMENT_SPEED, |a| a.movement_speed()),
            pace: status.pace(&settings),
            turn_pace: status.turn_pace(&settings),
            collides: true,
            frame: common_bevy::components::entity_type::actor::ActorIdentity::frame_of(typ, Some(&status)),
            trunk: turn.trunk,
            draft: common_bevy::components::entity_type::actor::ActorIdentity::draft_of(typ, Some(&status)),
            shut: side.map_or(Shut::NONE, |&side| held.about(position.tile, side, &map)),
            sprint_ms: turn.sprint_ms,
            keeps: key_bits.keeps(kept_of(attrs, &tuning)),
            halts: key_bits.halts(kept_of(attrs, &tuning)) || status.mounted.is_some(),
            momentum: status.momentum(&settings),
            carry: turn.carry,
            afoot: Afoot::of(typ, Some(&status), &settings),
            settings: *settings,
        }, dt, &map);
        let snow = clock.as_ref().zip(islands.as_ref()).map_or(i32::MAX, |((runtime, time), islands)| {
            let biome = islands.cell_of(out.position.tile.q, out.position.tile.r).and_then(|cell| islands.biome(cell));
            snow_level(runtime.calendar.at(runtime.now(time)), biome)
        });
        common_bevy::systems::movement::settle(&mut status, &out, snow, &map);
        if let Some(mut kept) = kept.filter(|kept| **kept != status) {
            *kept = status;
            commands.write_message(Do { event: Event::Incremental { ent, component: common_bevy::message::Component::Status(status) } });
        }
        let hurts = hurt(out.fell_ms, &settings);
        if let Some(mut health) = health.filter(|health| hurts > 0.0 && health.state > 0.0) {
            let damage = hurts * health.max;
            health.state = (health.state - damage).max(0.0);
            commands.write_message(Do { event: Event::Fell { ent, damage } });
            commands.write_message(Do { event: Event::Incremental { ent, component: common_bevy::message::Component::Health(*health) } });
        }
        *position = out.position;
        airtime.state = out.airtime;
        turn.since_step_ms = out.since_step_ms;
        turn.trunk = out.trunk;
        turn.sprint_ms = out.sprint_ms;
        turn.carry = out.carry;
        if turn.heading != out.heading {
            turn.heading = out.heading;
            *heading = out.heading;
        }
    }
}

/// The share of its pace one of `attrs` keeps through its own blows
/// (`ActorAttributes::pace_kept`)
fn kept_of(attrs: Option<&ActorAttributes>, tuning: &common_bevy::tuning::Tuning) -> f32 {
    attrs.map_or(0.0, |attrs| attrs.pace_kept(tuning))
}

/// Ends the sprint of a player a blow lands on, and of one whose blow lands but
/// for a build that moves through its own, whose client ends it as the blow
/// begins (`KB_EASE`).
pub fn break_sprint(mut reader: MessageReader<Do>, mut turns: Query<(&mut Turn, Option<&ActorAttributes>)>, tuning: Res<common_bevy::tuning::Tuning>) {
    for message in reader.read() {
        let Do { event: Event::Resolved { ent, target: Some(target), outcome: Outcome::Landed, dot: false, .. } } = message else { continue };
        for one in [*ent, *target] {
            let Ok((mut turn, attrs)) = turns.get_mut(one) else { continue };
            if turn.sprint_ms > 0 && (one == *target || kept_of(attrs, &tuning) <= 0.0) {
                turn.sprint_ms = 0;
            }
        }
    }
}

/// Tells every client that has an entity loaded what to simulate it from:
/// sent when its heading, motion or airborne state changes and at every tile
/// crossing while it moves, which puts right how far the two have drifted.
/// Motion is what physics produced this tick, so an input that moved nothing
/// reports a stopped entity, but for a creature about to jump
/// (`Trail::takes_off`), which goes ahead from where it stood. A body longer
/// than a tile moves by its height too, on a face it clings to.
pub fn broadcast_movement_intent(
    mut commands: Commands,
    mut writer: MessageWriter<Do>,
    mut query: Query<(Entity, &Loc, &Position, &Heading, &AirTime, Option<&common_bevy::components::status::Status>, Option<&combat::behaviour::trail::Trail>, Option<&mut MovementIntentState>, Has<common_bevy::components::behind::Behind>, Option<&Turn>)>,
    map: Res<Map>,
) {
    for (ent, loc, position, heading, airtime, status, trail, state, long, turn) in &mut query {
        let burdened = status.is_some_and(|status| status.burden);
        let sprints = turn.is_some_and(|turn| turn.sprint_ms > 0);
        let Some(mut state) = state else {
            commands.entity(ent).insert(MovementIntentState {
                last_tick: *position,
                sent_heading: *heading,
                sent_tile: **loc,
                ..default()
            });
            continue;
        };

        let crossed: Vec3 = map.convert(position.tile - state.last_tick.tile);
        let gone = crossed + position.offset - state.last_tick.offset;
        let step = gone.xz();
        let moving = step.length_squared() > 1e-8 || long && gone.y.abs() > 1e-4 || trail.is_some_and(|trail| trail.takes_off(airtime.state));
        // A player goes the way its keys have it, and one that clings as it
        // is steered. Any other NPC goes ahead or back, and a walk keeps a non-negative component along its direction, a
        // slide included, so the sign against the heading says which.
        let ahead = if step.dot(heading.to_world_dir()) < 0.0 { Course::BACK } else { Course::AHEAD };
        let course = moving.then(|| state.course.unwrap_or(ahead));
        state.last_tick = *position;

        let changed = course != state.sent_course
            || *heading != state.sent_heading
            || !airtime.state.same_kind(state.sent_air)
            || burdened != state.sent_burdened
            || sprints != state.sent_sprints
            || (moving && **loc != state.sent_tile);
        if !changed {
            continue;
        }
        state.sent_course = course;
        state.sent_heading = *heading;
        state.sent_air = airtime.state;
        state.sent_burdened = burdened;
        state.sent_sprints = sprints;
        state.sent_tile = **loc;

        writer.write(Do { event: Event::MovementIntent {
            ent,
            position: *position,
            heading: *heading,
            course,
            airtime: airtime.state,
            burdened,
            sprints,
            carry: turn.map(|turn| turn.carry).unwrap_or_default(),
        }});
    }
}

/// Takes the respec a client asks for out of combat where it places every
/// step the actor holds (`ActorAttributes::is_complete`), and tells every
/// client that sees it the build it holds now, since a build sets what its
/// skills do to others. The pools the attributes set, health and
/// endurance, are resized with it at once, each as full as it was, so a
/// respec neither heals nor wounds; a bar heavier than the new build
/// carries lets go its last skills (`Loadout::carried`). Unbuilt: a
/// respec at a haven only, with a shift alone taken anywhere out of combat.
pub fn try_respec_attributes(
    tuning: Res<Tuning>,
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut attrs_query: Query<(&mut ActorAttributes, &mut Health, Option<&mut Endurance>, Option<&common_bevy::components::resources::CombatState>, Option<&mut common_bevy::components::loadout::Loadout>)>,
) {
    for message in reader.read() {
        let Try { event: Event::RespecAttributes { ent, pairs } } = message else { continue };
        let Ok((mut attrs, mut health, endurance, combat, loadout)) = attrs_query.get_mut(*ent) else { continue };
        if combat.is_some_and(|combat| combat.in_combat) || !ActorAttributes::is_complete(pairs, attrs.total_level()) {
            continue;
        }
        attrs.apply_respec(*pairs);
        writer.write(Do { event: Event::RespecAttributes { ent: *ent, pairs: attrs.pairs() } });
        if let Some(mut loadout) = loadout {
            let carried = loadout.carried(&tuning, &attrs);
            if carried != *loadout {
                *loadout = carried;
                writer.write(Do { event: Event::SetLoadout { ent: *ent, loadout: carried } });
            }
        }

        health.resize(attrs.max_health(&tuning));
        writer.write(Do { event: Event::Incremental { ent: *ent, component: common_bevy::message::Component::Health(*health) } });
        if let Some(mut endurance) = endurance {
            endurance.resize(attrs.max_endurance(&tuning));
            writer.write(Do { event: Event::Incremental { ent: *ent, component: common_bevy::message::Component::Endurance(*endurance) } });
        }
    }
}

/// Takes a player's choice of bar (`Event::SetLoadout`) where it holds no
/// skill twice, nothing off the pool and no more load than its build's
/// Repertoire carries (`Loadout::fits`), out of combat, and says so to its
/// client. Unbuilt: a bar chosen at a haven only.
pub fn try_set_loadout(
    tuning: Res<Tuning>,
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut loadouts: Query<(&mut common_bevy::components::loadout::Loadout, &ActorAttributes, Option<&common_bevy::components::resources::CombatState>)>,
) {
    for message in reader.read() {
        let Try { event: Event::SetLoadout { ent, loadout } } = message else { continue };
        let Ok((mut held, attrs, combat)) = loadouts.get_mut(*ent) else { continue };
        if combat.is_some_and(|combat| combat.in_combat) || !loadout.fits(&tuning, attrs) {
            continue;
        }
        *held = *loadout;
        writer.write(Do { event: message.event.clone() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_respec_resizes_the_pools_at_once_and_neither_heals_nor_wounds() {
        let tuning = Tuning::DEFAULT;
        use bevy::ecs::system::RunSystemOnce;
        use common_bevy::components::Pair;
        let mut world = World::new();
        world.init_resource::<Messages<Try>>();
        world.init_resource::<Messages<Do>>();
        world.init_resource::<Tuning>();
        let mighty = ActorAttributes::new(0, 0, 0, -10, 0, 0, 0, 0, 0);
        let ent = world.spawn((
            mighty,
            Health { state: mighty.max_health(&tuning) / 2.0, max: mighty.max_health(&tuning) },
            Endurance { state: mighty.max_endurance(&tuning) / 4.0, max: mighty.max_endurance(&tuning) },
        )).id();

        // Every level moved out of Power, half to Vitality and half to Talent
        let pairs = [Pair::new(-5, 0, 0), Pair::new(0, 0, 0), Pair::new(-5, 0, 0)];
        world.write_message(Try { event: Event::RespecAttributes { ent, pairs } });
        world.run_system_once(try_respec_attributes).unwrap();

        let (health, endurance) = (*world.get::<Health>(ent).unwrap(), *world.get::<Endurance>(ent).unwrap());
        assert!(health.max > mighty.max_health(&tuning), "Vitality deepens health at once");
        assert!((health.state / health.max - 0.5).abs() < 1e-4, "and it is as full as it was");
        assert!(endurance.max > mighty.max_endurance(&tuning), "Talent deepens endurance at once");
        assert!((endurance.state / endurance.max - 0.25).abs() < 1e-4, "as full as it was");
    }

    #[test]
    fn a_respec_waits_for_the_fight_to_end() {
        use bevy::ecs::system::RunSystemOnce;
        use common_bevy::components::Pair;
        let tuning = Tuning::DEFAULT;
        let mut world = World::new();
        world.init_resource::<Messages<Try>>();
        world.init_resource::<Messages<Do>>();
        world.init_resource::<Tuning>();
        let mighty = ActorAttributes::new(-10, 0, 0, 0, 0, 0, 0, 0, 0);
        let fighting = common_bevy::components::resources::CombatState { in_combat: true, last_action: common_bevy::moment::Moment::ZERO };
        let ent = world.spawn((mighty, Health::full(mighty.max_health(&tuning)), fighting)).id();
        let pairs = [Pair::new(0, 0, 0), Pair::new(-10, 0, 0), Pair::new(0, 0, 0)];
        world.write_message(Try { event: Event::RespecAttributes { ent, pairs } });
        world.run_system_once(try_respec_attributes).unwrap();
        assert_eq!(world.get::<ActorAttributes>(ent).unwrap().pairs(), mighty.pairs(), "refused in a fight");
    }

    /// A player with a blow or a skill under way goes nowhere by its keys until
    /// that has landed, but for a build of Flow's; one that parries goes on.
    #[test]
    fn a_blow_or_a_skill_under_way_keeps_its_player_where_it_stands() {
        use common_bevy::{components::{activation::Activation, entity_type::{decorator::Decorator, EntityType}, Attribute}, message::AbilityType};
        let walks = |ability: AbilityType, talent: i8, dashes: bool| {
            let mut app = App::new();
            app.add_plugins(common_bevy::plugins::nntree::NNTreePlugin);
            app.add_message::<Do>();
            app.init_resource::<InputQueues>().init_resource::<Held>().init_resource::<common_bevy::settings::Settings>().init_resource::<common_bevy::tuning::Tuning>();
            app.init_resource::<combat::RunTime>().init_resource::<Time>();
            let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
            for (q, r) in (-9..=9).flat_map(|q| (-9..=9).map(move |r| (q, r))) {
                map.insert(qrz::Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator::default()));
            }
            app.insert_resource(map);
            app.add_systems(Update, apply);
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs(1));
            let began = Moment::from_millis(600);
            let activation = Activation { ability, target: None, began, length: Duration::from_secs(1) };
            let at = Position::at_tile(qrz::Qrz::Z);
            let ent = app.world_mut().spawn((
                Heading::default(), Turn::default(), at, AirTime::default(), Activating(Some(activation)),
                Endurance { state: 100.0, max: 100.0 }, ActorAttributes::in_one(Attribute::Talent, talent),
            )).id();
            app.world_mut().resource_mut::<InputQueues>().extend_one((ent, common_bevy::resources::InputQueue {
                queue: [common_bevy::resources::Queued::next(Event::Input { ent, key_bits: KeyBits::default(), dt: 0, seq: 1 })].into(), ..default() }));
            let keys = KeyBits::from(KB_FORWARD | if dashes { KB_DASH } else { 0 });
            for dt in [0, 100] {
                app.world_mut().write_message(Do { event: Event::Input { ent, key_bits: keys, dt, seq: 2 } });
                app.update();
            }
            let to = app.world().get::<Position>(ent).unwrap();
            (to.tile, to.offset) != (at.tile, at.offset)
        };
        assert!(!walks(AbilityType::Overpower, 0, false));
        assert!(walks(AbilityType::Overpower, 4, false), "but of a build that moves through one");
        assert!(!walks(AbilityType::Cleave, 0, false) && walks(AbilityType::Cleave, 4, false));
        assert!(walks(AbilityType::Parry, 0, false));
        assert!(walks(AbilityType::Overpower, 0, true), "a dash breaks out");
    }

    /// The dead walk, turn and jump nowhere, whatever they press, and one
    /// struck down in the air comes down.
    #[test]
    fn a_dead_players_keys_do_nothing_and_its_body_still_falls() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let ends = |dead: bool, aloft: f32, state: Air| {
            let mut app = App::new();
            app.add_plugins(common_bevy::plugins::nntree::NNTreePlugin);
            app.add_message::<Do>();
            app.init_resource::<InputQueues>().init_resource::<Held>().init_resource::<common_bevy::settings::Settings>().init_resource::<common_bevy::tuning::Tuning>();
            let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
            for (q, r) in (-9..=9).flat_map(|q| (-9..=9).map(move |r| (q, r))) {
                map.insert(qrz::Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
            }
            app.insert_resource(map);
            app.add_systems(Update, apply);
            let mut position = Position::at_tile(qrz::Qrz { q: 0, r: 0, z: 1 });
            position.offset.y += aloft;
            let ent = app.world_mut().spawn((Heading::default(), Turn::default(), position, AirTime { state, step: state })).id();
            if dead {
                app.world_mut().entity_mut(ent).insert(RespawnTimer::new(common_bevy::moment::Moment::ZERO));
            }
            let input = |bits: u16, dt: u16, seq: u8| Event::Input { ent, key_bits: KeyBits::from(bits), dt, seq };
            app.world_mut().resource_mut::<InputQueues>().extend_one((ent, common_bevy::resources::InputQueue {
                queue: [common_bevy::resources::Queued::next(input(0, 0, 1))].into(), ..default() }));
            app.world_mut().write_message(Do { event: input(KB_FORWARD | KB_RIGHT | KB_JUMP, 1000, 2) });
            app.update();
            let (at, turn, air) = app.world_mut().query::<(&Position, &Turn, &AirTime)>().get(app.world(), ent).map(|(at, turn, air)| (*at, *turn, air.state)).unwrap();
            (at.offset.y - Position::at_tile(at.tile).offset.y, at.offset.xz().length() > 0.01 || at.tile.q != 0 || at.tile.r != 0, turn.heading != Heading::default(), air)
        };
        let (_, walked, turned, _) = ends(false, 0.0, Air::Grounded);
        assert!(walked && turned, "alive, it goes where it is told");
        let (_, walked, turned, air) = ends(true, 0.0, Air::Grounded);
        assert!(!walked && !turned && air == Air::Grounded, "dead, nowhere, and it leaves no ground");
        let (over, walked, _, air) = ends(true, 2.0, Air::Falling(0));
        assert!(over.abs() < 0.05 && !walked && air == Air::Grounded, "and out of the air it comes down: {over} over the ground, {air:?}");
    }

    /// A press acts as its input opens and never again, however many
    /// messages add time to that input with the bit still on them: the
    /// glider a rider opens gets it off its horse, and its clients are told
    /// once.
    /// A dash is paid for once, by the press that opens its input, and one
    /// its player cannot pay for, or pressed with a parry under way, moves it
    /// nowhere.
    #[test]
    fn a_dash_is_paid_for_or_it_is_none() {
        let settings = common_bevy::settings::Settings::default();
        let cost = settings.get(Setting::DashCost) as f32;
        let parry = common_bevy::components::activation::Activation {
            ability: common_bevy::message::AbilityType::Parry, target: None, began: common_bevy::moment::Moment::ZERO, length: Duration::from_secs(1),
        };
        let dashes = |pool: f32, activating: Activating| {
            let mut app = App::new();
            app.add_plugins(common_bevy::plugins::nntree::NNTreePlugin);
            app.add_message::<Do>();
            app.init_resource::<InputQueues>();
            app.insert_resource(settings).init_resource::<common_bevy::tuning::Tuning>();
            app.init_resource::<Held>();
            let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
            for (q, r) in (-8..=8).flat_map(|q| (-8..=8).map(move |r| (q, r))) {
                map.insert(qrz::Qrz { q, r, z: 0 }, common_bevy::components::entity_type::EntityType::Decorator(default()));
            }
            app.insert_resource(map);
            app.add_systems(Update, apply);
            let ent = app.world_mut().spawn((Heading::default(), Turn::default(), Position::at_tile(qrz::Qrz::Z), AirTime::default(), Endurance { state: pool, max: 100.0 }, activating)).id();
            app.world_mut().resource_mut::<InputQueues>().extend_one((ent, common_bevy::resources::InputQueue {
                queue: [common_bevy::resources::Queued::next(Event::Input { ent, key_bits: KeyBits::default(), dt: 0, seq: 1 })].into(), ..default() }));
            for dt in [0, 50, 50] {
                app.world_mut().write_message(Do { event: Event::Input { ent, key_bits: KeyBits::from(KB_DASH), dt, seq: 2 } });
                app.update();
            }
            (app.world().get::<Endurance>(ent).unwrap().state, app.world().get::<Position>(ent).unwrap().offset != Vec3::ZERO || app.world().get::<Position>(ent).unwrap().tile != qrz::Qrz::Z)
        };
        assert_eq!(dashes(cost, Activating::default()), (0.0, true));
        assert_eq!(dashes(cost - 1.0, Activating::default()), (cost - 1.0, false));
        assert_eq!(dashes(100.0, Activating(Some(parry))), (100.0, false));
    }

    /// A player falls unhurt as far as is safe, loses half its health halfway
    /// from there to the fall that kills it, whatever its health, and is told of
    /// it; one struck lately opens no glider, and is let go by the one it has.
    #[test]
    fn a_fall_hurts_and_a_hit_keeps_a_glider_shut() {
        use common_bevy::components::{entity_type::{decorator::Decorator, EntityType}, Air};
        let settings = common_bevy::settings::Settings::default();
        let (safe, deadly) = (settings.get(Setting::SafeFall), settings.get(Setting::DeadlyFall));
        let falls = |levels: i32, max: f32, state: Air, status: Status| {
            let mut app = App::new();
            app.add_plugins(common_bevy::plugins::nntree::NNTreePlugin);
            app.add_message::<Do>();
            app.init_resource::<InputQueues>();
            app.insert_resource(settings).init_resource::<common_bevy::tuning::Tuning>();
            app.init_resource::<Held>();
            let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
            map.insert(qrz::Qrz::default(), EntityType::Decorator(Decorator::default()));
            app.insert_resource(map);
            app.add_systems(Update, apply);
            let at = Position::new(qrz::Qrz::Z, Vec3::Y * levels as f32 * common::grid::RISE);
            let ent = app.world_mut().spawn((Heading::default(), Turn::default(), at, AirTime { state, ..default() }, status, Health::full(max))).id();
            app.world_mut().resource_mut::<InputQueues>().extend_one((ent, common_bevy::resources::InputQueue {
                queue: [common_bevy::resources::Queued::next(Event::Input { ent, key_bits: KeyBits::default(), dt: 0, seq: 1 })].into(), ..default() }));
            let mut told = 0.0;
            for dt in std::iter::once(0).chain([50; 60]) {
                app.world_mut().write_message(Do { event: Event::Input { ent, key_bits: KeyBits::from(KB_JUMP), dt, seq: 2 } });
                app.update();
                told += app.world_mut().resource_mut::<Messages<Do>>().drain().map(|message| if let Event::Fell { damage, .. } = message.event { damage } else { 0.0 }).sum::<f32>();
            }
            let world = app.world();
            (1.0 - world.get::<Health>(ent).unwrap().state / max, told / max, world.get::<AirTime>(ent).unwrap().state)
        };
        let shaken = Status { shaken: Some(common_bevy::components::status::Timed { pace: 1.0, remaining: 1.0 }), ..default() };
        for max in [1000.0, 1400.0] {
            assert_eq!(falls(safe, max, Air::Falling(0), shaken), (0.0, 0.0, Air::Grounded));
            let (lost, told, air) = falls((safe + deadly) / 2, max, Air::Falling(0), shaken);
            assert!((lost - 0.5).abs() < 0.01 && lost == told && air == Air::Grounded, "halfway took {lost} of {max}");
            assert_eq!(falls(deadly + 1, max, Air::Falling(0), shaken).0, 1.0);
        }
        assert_eq!(falls((safe + deadly) / 2, 1000.0, Air::Falling(0), Status::default()).2, Air::Gliding, "unstruck it opens its glider");
        assert!(falls((safe + deadly) / 2, 1000.0, Air::Gliding, shaken).0 > 0.5, "struck under it, it falls");
    }

    /// A blow that lands ends the sprint of whoever it lands on and of who
    /// struck it, but for a build that sprints through its own; one a dash
    /// broke off, or a wound's tick, ends none.
    #[test]
    fn a_blow_that_lands_ends_a_sprint() {
        let sprints = |outcome: Outcome, dot: bool, steps: i8| {
            let mut app = App::new();
            app.add_message::<Do>();
            app.init_resource::<common_bevy::tuning::Tuning>();
            app.add_systems(Update, break_sprint);
            let [ent, target, other] = std::array::from_fn(|_| app.world_mut().spawn((Turn { sprint_ms: 100, ..default() }, ActorAttributes::in_one(common_bevy::components::Attribute::Talent, steps))).id());
            app.world_mut().write_message(Do { event: Event::Resolved { ent, ability: common_bevy::message::AbilityType::Cut, target: Some(target), damage: 1.0, outcome, dot } });
            app.update();
            [ent, target, other].map(|ent| app.world().get::<Turn>(ent).unwrap().sprint_ms > 0)
        };
        assert_eq!(sprints(Outcome::Landed, false, 0), [false, false, true]);
        assert_eq!(sprints(Outcome::Landed, false, 4), [true, false, true]);
        assert_eq!(sprints(Outcome::Cancelled, false, 0), [true; 3]);
        assert_eq!(sprints(Outcome::Landed, true, 0), [true; 3]);
    }

    #[test]
    fn a_press_acts_once_for_its_input() {
        let mut app = App::new();
        app.add_plugins(common_bevy::plugins::nntree::NNTreePlugin);
        app.add_message::<Do>();
        app.init_resource::<InputQueues>();
        app.init_resource::<combat::RunTime>();
        app.init_resource::<common_bevy::settings::Settings>().init_resource::<common_bevy::tuning::Tuning>();
        app.init_resource::<Held>();
        app.init_resource::<Time>();
        app.insert_resource(Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE)));
        app.add_systems(Update, apply);

        // Falling, over nothing
        let falling = AirTime { state: common_bevy::components::Air::Falling(0), ..default() };
        let ent = app.world_mut().spawn((Heading::default(), Turn::default(), Position::default(), falling, Status { mounted: Some(common::mount::Kind::Horse), burden: true, ..default() })).id();
        app.world_mut().resource_mut::<InputQueues>().extend_one((ent, common_bevy::resources::InputQueue {
            queue: [common_bevy::resources::Queued::next(Event::Input { ent, key_bits: KeyBits::default(), dt: 0, seq: 1 })].into(), ..default() }));
        let pressed = KeyBits::from(KB_JUMP);
        for dt in [0, 50, 50] {
            app.world_mut().write_message(Do { event: Event::Input { ent, key_bits: pressed, dt, seq: 2 } });
            app.update();
            assert_eq!(app.world().get::<AirTime>(ent).unwrap().state, common_bevy::components::Air::Gliding, "after {dt} ms more");
            assert_eq!(app.world().get::<Status>(ent), Some(&Status { burden: true, ..default() }), "it is off its horse and nothing else");
            let told = app.world_mut().resource_mut::<Messages<Do>>().drain()
                .filter(|message| matches!(message.event, Event::Incremental { component: common_bevy::message::Component::Status(status), .. } if status.mounted.is_none())).count();
            assert_eq!(told, (dt == 0) as usize, "told as it opens, and no more");
        }
        app.world_mut().write_message(Do { event: Event::Input { ent, key_bits: pressed, dt: 0, seq: 3 } });
        app.update();
        assert!(matches!(app.world().get::<AirTime>(ent).unwrap().state, common_bevy::components::Air::Falling(_)), "a second press lets it go");
    }

    /// A rider that rides onto a bouncer is off its horse as it is thrown, and
    /// everyone is told of it the once.
    #[test]
    fn a_bouncer_puts_a_rider_on_its_feet() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let mut app = App::new();
        app.add_plugins(common_bevy::plugins::nntree::NNTreePlugin);
        app.add_message::<Do>();
        app.init_resource::<InputQueues>();
        app.init_resource::<combat::RunTime>();
        app.init_resource::<common_bevy::settings::Settings>().init_resource::<common_bevy::tuning::Tuning>();
        app.init_resource::<Held>();
        app.init_resource::<Time>();
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        for (q, r) in (-8..=8).flat_map(|q: i32| (-8..=8).map(move |r: i32| (q, r))) {
            let cover = if (q, r) == (0, -1) { common::Cover::NONE.with_bouncer(20) } else { common::Cover::NONE };
            map.insert(qrz::Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover, is_solid: false }));
        }
        app.insert_resource(map);
        app.add_systems(Update, apply);

        let ent = app.world_mut().spawn((Heading::NORTH, Turn { heading: Heading::NORTH, ..default() }, Position::at_tile(qrz::Qrz::Z), AirTime::default(), Status { mounted: Some(common::mount::Kind::Horse), burden: true, ..default() })).id();
        app.world_mut().resource_mut::<InputQueues>().extend_one((ent, common_bevy::resources::InputQueue {
            queue: [common_bevy::resources::Queued::next(Event::Input { ent, key_bits: KeyBits::default(), dt: 0, seq: 1 })].into(), ..default() }));
        let mut told = 0;
        for dt in std::iter::once(0).chain([50; 12]) {
            app.world_mut().write_message(Do { event: Event::Input { ent, key_bits: moving(), dt, seq: 2 } });
            app.update();
            let thrown = app.world().get::<AirTime>(ent).unwrap().state.thrown();
            assert_eq!(app.world().get::<Status>(ent), Some(&Status { mounted: (!thrown).then_some(common::mount::Kind::Horse), burden: true, ..default() }), "it rides until it is thrown, and is off its horse and nothing else");
            told += app.world_mut().resource_mut::<Messages<Do>>().drain()
                .filter(|message| matches!(message.event, Event::Incremental { component: common_bevy::message::Component::Status(status), .. } if status.mounted.is_none())).count();
            assert_eq!(told, thrown as usize, "told as it is thrown, and no more");
        }
        assert_eq!(told, 1, "it came onto the bouncer");
    }

    fn moving() -> KeyBits {
        KeyBits::from(KB_FORWARD)
    }

    /// `secs` into the real clock.
    fn at(secs: f32) -> Moment {
        Moment::ZERO + Duration::from_secs_f32(secs)
    }

    #[test]
    fn a_new_seq_opens_and_the_same_seq_extends() {
        let mut guard = InputGuard::new(Credit { ms: CREDIT_CAP_MS, at: at(0.0) }, at(0.0));
        assert!(matches!(guard.accept(at(0.0), moving(), 0, 2), Verdict::Apply(0)));
        assert!(matches!(guard.accept(at(0.01), moving(), 16, 2), Verdict::Apply(16)));
        assert!(matches!(guard.accept(at(0.02), moving(), 0, 2), Verdict::Drop), "nothing to apply");
        assert!(matches!(guard.accept(at(0.03), moving(), 16, 4), Verdict::Violation(_)), "skipped seq");
        assert!(matches!(guard.accept(at(0.04), KeyBits::default(), 16, 2), Verdict::Violation(_)), "keys changed under the seq");
    }

    /// Time is drawn from real time: a burst spends the bank, then the
    /// guard admits only what has elapsed.
    #[test]
    fn credit_bounds_accepted_time() {
        let mut guard = InputGuard::new(Credit { ms: CREDIT_CAP_MS, at: at(0.0) }, at(0.0));
        let mut accepted = 0u32;
        for i in 0..20 {
            let seq = 2u8.wrapping_add(i as u8);
            if let Verdict::Apply(dt) = guard.accept(at(0.0), moving(), MAX_INPUT_DT_MS, seq) {
                accepted += dt as u32;
            }
        }
        assert_eq!(accepted, CREDIT_CAP_MS as u32, "an instant burst gets the cap and no more");
        assert!(matches!(guard.accept(at(0.0), moving(), 16, 22), Verdict::Apply(0)));
        assert!(matches!(guard.accept(at(0.5), moving(), 16, 23), Verdict::Apply(16)), "real time refills");
    }

    #[test]
    fn leaving_and_entering_again_gives_back_no_credit() {
        let (who, [first, second, third]) = (Identity::Key([7; 16]), [1, 2, 3].map(|id| Entity::from_raw_u32(id).unwrap()));
        let mut guards = InputGuards::default();
        let left = |guards: &InputGuards, ent: Entity, secs: f32| guards.guards[&ent].credit.by(at(secs));
        guards.enter(first, who, at(0.0));
        for seq in 2..6 {
            guards.guards.get_mut(&first).unwrap().accept(at(0.0), moving(), MAX_INPUT_DT_MS, seq);
        }
        guards.leave(first, who, at(0.0));
        guards.enter(second, who, at(0.1));
        assert!((left(&guards, second, 0.1) - 100.0).abs() < 1.0, "what real time refilled and no more");
        guards.leave(second, who, at(0.1));
        guards.enter(third, who, at(60.0));
        assert_eq!(left(&guards, third, 60.0), CREDIT_CAP_MS);
        assert_eq!((guards.guards.len(), guards.left.len()), (1, 0), "and nothing is kept of the entries before");
    }

    #[test]
    fn oversized_and_flooded_inputs_are_violations() {
        let mut guard = InputGuard::new(Credit { ms: CREDIT_CAP_MS, at: at(0.0) }, at(0.0));
        assert!(matches!(guard.accept(at(0.0), moving(), MAX_INPUT_DT_MS + 1, 2), Verdict::Violation(_)));
        let mut guard = InputGuard::new(Credit { ms: CREDIT_CAP_MS, at: at(0.0) }, at(0.0));
        let mut violations = 0;
        for _ in 0..=MAX_INPUTS_PER_SECOND {
            if let Verdict::Violation(_) = guard.accept(at(0.0), moving(), 1, 2) { violations += 1; }
        }
        assert_eq!(violations, 1, "the message past the rate is refused");
        assert!(!guard.violate(at(0.0)));
        for _ in 1..MAX_VIOLATIONS - 1 { guard.violate(at(0.0)); }
        assert!(guard.violate(at(0.0)), "repeated violations disconnect");
    }
}
