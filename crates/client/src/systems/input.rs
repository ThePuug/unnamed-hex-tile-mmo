//! Keyboard to input messages. The client owns the clock for its own
//! movement: every fixed tick it attributes the elapsed time to the open
//! input and sends it, and every change of keys opens a new one. Only keys
//! cross the wire; the heading is what the server makes of them.

use common::mount::Kind;
use bevy::prelude::*;
use qrz::Convert;

use crate::{components::{DeathMarker, Displacing}, systems::lock::Lock, *};
use common_bevy::{
    components::{
        activation::{Activating, Activation, Cycle},
        behaviour::Side,
        heading::Heading,
        keybits::*,
        position::Position,
        resources::Endurance,
        status::Status,
        target::Target,
        ActorAttributes, AirTime, Turn,
    },
    message::{Event, *},
    moment::{lasting, Moment},
    resources::{map::Map, *},
    settings::Setting,
    skill_text,
    systems::{bodies::{Held, Shut}, combat::gate::AbilityFailReason, movement::dash},
};

pub const KEYCODE_JUMP: KeyCode = KeyCode::Numpad0;
pub const KEYCODE_UP: KeyCode = KeyCode::ArrowUp;
pub const KEYCODE_DOWN: KeyCode = KeyCode::ArrowDown;
pub const KEYCODE_LEFT: KeyCode = KeyCode::ArrowLeft;
pub const KEYCODE_RIGHT: KeyCode = KeyCode::ArrowRight;
/// Held, the arrows look about instead of moving: the character stands.
pub const KEYCODE_LOOK: KeyCode = KeyCode::ControlLeft;

/// Held, the player swings, a blow behind the last (`Cycle::swing`).
pub const KEYCODE_SWING: KeyCode = KeyCode::Space;
/// Pressed as a blow lands, a parry.
pub const KEYCODE_PARRY: KeyCode = KeyCode::KeyV;
/// A dash the way the arrows go, back with none held.
pub const KEYCODE_DASH: KeyCode = KeyCode::NumpadDecimal;

/// Whether `key` moves the character, looks about it or strikes with it,
/// beside the bar's.
pub fn plays(key: KeyCode) -> bool {
    [KEYCODE_JUMP, KEYCODE_UP, KEYCODE_DOWN, KEYCODE_LEFT, KEYCODE_RIGHT, KEYCODE_LOOK, KEYCODE_SWING, KEYCODE_PARRY, KEYCODE_DASH].contains(&key)
}

/// How long before a player may swing again a press of the key is kept for
/// it, so one a little early is a swing and not nothing.
const EARLY: std::time::Duration = std::time::Duration::from_millis(250);

/// Milliseconds an input stays open before a new one is opened for the same
/// keys, so the server confirms at least this often.
pub const INPUT_ROLL_MS: u128 = 1000;

/// Milliseconds of an open input accumulated before they go on the wire.
pub const INPUT_SEND_MS: u16 = 50;

/// How much longer the walk keys read as released: `activation::SETTLE`
/// from the press of a skill that roots its user, until the server's word of it,
/// or of a gather or a build, which a walk key let go a moment late would break
/// off. A new input opens
/// behind the press, so the server confirms where the press left the
/// player without waiting on the keys to change.
#[derive(Resource, Default)]
pub struct Settling {
    left: std::time::Duration,
    opens: bool,
}

impl Settling {
    /// Holds the walk keys released from now.
    pub fn begin(&mut self) {
        self.left = common_bevy::components::activation::SETTLE;
        self.opens = true;
    }
}

pub fn update_keybits(
    mut keys: crate::systems::help::Keys,
    mut presses: crate::systems::action_bar::Presses,
    mut query: Query<(Entity, &mut KeyBits, &Target, Option<&common_bevy::components::loadout::Loadout>, Option<&common_bevy::components::ActorAttributes>, Option<&common_bevy::components::activation::Activating>, &Status), With<Actor>>,
    (tuning, settings): (Res<common_bevy::tuning::Tuning>, Res<common_bevy::settings::Settings>),
    mut writer: MessageWriter<Try>,
    mut buffers: ResMut<InputQueues>,
    dt: Res<Time>,
    mut look: ResMut<crate::systems::camera::Look>,
    mut settling: ResMut<Settling>,
    (mut used, mut carried, mut beside, mut dashed): (Local<Option<(AbilityType, Moment)>>, Local<Option<Carried>>, Local<u8>, Local<Moment>),
    mut landed: MessageReader<Do>,
    sliding: Query<(), (With<Actor>, Changed<Displacing>)>,
    (lock, shuts, stamina, fallen): (Res<Lock>, Shuts, Query<(&Endurance, &AirTime), With<Actor>>, Query<(), With<DeathMarker>>),
) {
    let Ok((ent, mut keybits0, target, held, attrs, activating, &status)) = query.single_mut() else { return };
    let attrs = attrs.copied().unwrap_or_default();
    // The dead have no skill and no key but to look about, as on the server
    let fallen = fallen.contains(ent);
    let bar = if fallen { Default::default() } else { held.copied().unwrap_or_default().0 };
    let under_way = activating.and_then(|activating| activating.0).map(|activation| activation.ability);

    let delta_ns = dt.delta().as_nanos();
    keybits0.accumulator += delta_ns;

    settling.left = settling.left.saturating_sub(dt.delta());
    // It faces the foe it is locked on whatever it does with its keys, and
    // whatever is open over the world
    let mut keybits = KeyBits { faces: lock.faces, ..default() };
    let mut keys = keys.world();
    // The player's kit: each key's ability, used on the hostile it
    // faces, an empty key doing nothing.
    for (key, ability) in crate::systems::action_bar::KEYS.into_iter().zip(bar) {
        let Some(ability) = ability else { continue };
        // Asked here only to show it: the server's gate is the one
        // that refuses, so the press is sent whatever this one says
        let refused = presses.refusal(ability);
        if keys.pressed(key, crate::systems::skill_text::describe_now(ability, &attrs, &tuning, refused)) {
            if let Some(reason) = refused {
                presses.refuse(ability, reason);
            } else {
                if tuning.activation(ability) > 0.0 && attrs.pace_kept(&tuning) <= 0.0 {
                    settling.begin();
                }
                // Behind a skill under way the press queues, and
                // begins nothing its key holds
                if under_way.is_none() {
                    *used = Some((ability, presses.now()));
                }
            }
            writer.write(Try { event: Event::UseAbility { ent, ability, target: target.entity, at: presses.now() }});
        }
    }

    // Asked here of what the server will ask again: a dash it will not
    // pay for is none of its player's
    let dashes = stamina.single().is_ok_and(|(endurance, air)| {
        endurance.state >= settings.get(Setting::DashCost) as f32 && dash(air.step, None, Heading::NORTH, &status, &settings) != air.step
    });
    if keys.pressed(KEYCODE_DASH, "Dash the way the arrows go and sprint on while they are held, or dash back with none held") && dashes && !activating.is_some_and(Activating::parries) {
        // What settles holds no walk the dash is to go by
        settling.left = std::time::Duration::ZERO;
        keybits.set_pressed([KB_DASH], true);
        *dashed = presses.now();
    }
    // What it has under way, which a dash has broken off before the server says
    // so. A blow and a skill keep it where it stands until they land
    let acts = activating.and_then(|activating| activating.0).filter(|activation| activation.began >= *dashed);
    let kept = attrs.pace_kept(&tuning);
    // and while its key holds it past its length, of which the server's word comes
    // as that runs out
    let held_on = used.filter(|&(_, at)| at >= *dashed && attrs.hold_limit(&tuning) > 1.0).is_some_and(|(ability, at)| {
        kept <= 0.0 && presses.now() < at + lasting(attrs.activation(&tuning, ability) * attrs.hold_limit(&tuning))
    });
    let rooted = held_on || acts.is_some_and(|activation| activation.roots(kept));
    let jumps = keys.pressed(KEYCODE_JUMP, "Jump; in the air, open the glider or let it go");
    keybits.set_pressed([KB_JUMP], jumps && !rooted);
    if keys.held(KEYCODE_LOOK, "Hold to look around: the arrows look instead of moving") {
        let right = keys.held(KEYCODE_RIGHT, "Look right") as i32 - keys.held(KEYCODE_LEFT, "Look left") as i32;
        let up = keys.held(KEYCODE_UP, "Look up") as i32 - keys.held(KEYCODE_DOWN, "Look down") as i32;
        *look = look.moved(Vec2::new(right as f32, up as f32), dt.delta_secs());
    } else {
        *look = default();
        let walks = settling.left.is_zero() && !rooted;
        keybits.set_pressed([KB_FORWARD], keys.held(KEYCODE_UP, "Move forward") && walks);
        keybits.set_pressed([KB_BACK], keys.held(KEYCODE_DOWN, "Move back, facing ahead") && walks);
        let locked = lock.foe.is_some();
        let left = keys.held(KEYCODE_LEFT, if locked { "Step left round the foe you are locked on" } else { "Turn left" });
        let right = keys.held(KEYCODE_RIGHT, if locked { "Step right round the foe you are locked on" } else { "Turn right" });
        keybits.set_pressed([KB_SIDE_LEFT], locked && left && walks);
        keybits.set_pressed([KB_SIDE_RIGHT], locked && right && walks);
        keybits.set_pressed([KB_LEFT], !locked && left);
        keybits.set_pressed([KB_RIGHT], !locked && right);
    }
    // It goes slower through a blow and a skill of its own, or not at all, by
    // its build. A parry ends its sprint but for a build that keeps one, and a
    // blow that lands on it ends any, as on the server already
    let struck = landed.read().filter(|said| matches!(said.event, Event::Resolved { target: Some(target), outcome: Outcome::Landed, dot: false, .. } if target == ent)).count() > 0;
    let sprints = buffers.get(&ent).is_some_and(|buffer| buffer.sprints);
    keybits.set_pressed([KB_EASE], acts.is_some_and(|activation| activation.roots(0.0)));
    keybits.set_pressed([KB_HALT], sprints && (struck || acts.is_some() && kept <= 0.0));
    if fallen {
        keybits = KeyBits::default();
    }
    // Letting go of the key of the skill under way ends its hold, read
    // whatever is open so a hold never outlasts its key. The skill is the
    // one the server says is activating, or the one just asked for whose
    // answer is still to come. A build that holds nothing sends none.
    for (key, ability) in crate::systems::action_bar::KEYS.into_iter().zip(bar) {
        if ability.is_none() || !keys.released(key) {
            continue;
        }
        let asked = used.map(|(ability, _)| ability) == ability;
        if asked {
            *used = None;
        }
        if (asked || under_way == ability) && attrs.hold_limit(&tuning) > 1.0 {
            writer.write(Try { event: Event::Release { ent } });
        }
    }

    // A new input opens when the keys change or what the player moves under
    // does, behind a press that settles, as a slide begins, since the one
    // open began before it, after INPUT_ROLL_MS so the server confirms at
    // least that often,
    let now = Carried::by(ent, &status, &settings);
    let under = (carried.replace(now) != Some(now)).then_some(status);
    // and as a foe comes to stand beside it or leaves, since which of the two
    // sees that first tells where it can walk
    let next_to = buffers.get(&ent).and_then(|buffer| buffer.at).map_or(0, |at| shuts.about(ent, at).beside(at.tile));
    let opens = std::mem::take(&mut settling.opens) || !sliding.is_empty() || under.is_some() || std::mem::replace(&mut *beside, next_to) != next_to;
    if opens || !keybits0.same_input(&keybits) || keybits0.accumulator >= INPUT_ROLL_MS * 1_000_000 {
        *keybits0 = keybits;
        let Some(buffer) = buffers.get_mut(&ent) else { return };
        open_input(buffer, ent, keybits, under, &mut writer);
    }
}

/// The tiles a foe's body shuts to an actor (`bodies::Held`), as the client
/// has them now.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Shuts<'w, 's> {
    held: Res<'w, Held>,
    map: Res<'w, Map>,
    sides: Query<'w, 's, &'static Side>,
}

impl Shuts<'_, '_> {
    /// Those about `ent` at `at`
    fn about(&self, ent: Entity, at: Position) -> Shut {
        self.sides.get(ent).map_or(Shut::NONE, |&side| self.held.about(at.tile, side, &self.map))
    }
}

/// Strikes the player's own blows and raises its parry as their keys are
/// worked. Each is told to the client itself as it is to the server, as an
/// `Activate` from the moment of the press: the rules of both are the
/// player's own and the same on either side (`Cycle::swing`), so the
/// body moves with the key, and the server's word of the same moment, a trip
/// later, starts nothing over (`combat::Heard`). A swing kept up strikes each
/// blow from the moment the last landed. The dead strike none.
#[allow(clippy::too_many_arguments)]
pub fn strike(
    mut keys: crate::systems::help::Keys,
    mut presses: crate::systems::action_bar::Presses,
    mut player: Query<(Entity, &Activating, &mut Cycle, Option<&ActorAttributes>), (With<Actor>, Without<DeathMarker>)>,
    tuning: Res<common_bevy::tuning::Tuning>,
    mut asked: MessageWriter<Try>,
    mut told: MessageWriter<Do>,
    mut early: Local<Option<Moment>>,
) {
    let Ok((ent, activating, mut cycle, attrs)) = player.single_mut() else { return };
    let mut keys = keys.world();
    let attrs = attrs.copied().unwrap_or_default();
    let now = presses.now();
    let mut begins = |ability: AbilityType, asks: AbilityType, at: Moment| {
        let activation = Activation { ability, target: None, began: at, length: lasting(attrs.activation(&tuning, ability)) };
        asked.write(Try { event: Event::UseAbility { ent, ability: asks, target: None, at } });
        told.write(Do { event: Event::Activate { ent, activation } });
        activation.ends()
    };

    let parries = keys.pressed(KEYCODE_PARRY, skill_text::describe(AbilityType::Parry, &attrs, &tuning));
    let blow = activating.0.filter(|activation| activation.ability.kind() == SkillKind::Blow);
    if parries && (activating.0.is_none() || blow.is_some()) {
        match presses.refusal(AbilityType::Parry).filter(|&reason| reason != AbilityFailReason::Activating) {
            Some(reason) => presses.refuse(AbilityType::Parry, reason),
            None => {
                cycle.restart();
                *early = None;
                begins(AbilityType::Parry, AbilityType::Parry, now);
                return;
            }
        }
    }

    let does = skill_text::describe(AbilityType::Cut, &attrs, &tuning);
    if keys.pressed(KEYCODE_SWING, does.clone()) {
        *early = Some(now + EARLY);
    }
    let kept_up = keys.held(KEYCODE_SWING, does);
    if !kept_up && early.is_none_or(|until| now > until) {
        return;
    }
    // From the moment it may, where that was in this frame or the last
    let from = cycle.rested(&AbilityType::SWING, &tuning);
    if activating.0.is_some() || now < from || presses.refusal(AbilityType::Cut).is_some() {
        return;
    }
    let at = if from.until(now) < std::time::Duration::from_millis(50) { from } else { now };
    let (place, ability) = cycle.swing(at, &tuning);
    cycle.strike(place, begins(ability, AbilityType::Cut, at), crate::systems::combat::swing_rests(Some(&attrs), &tuning));
    *early = None;
}

/// What a status has an actor move under: what the physics reads of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carried {
    ent: Entity,
    held: bool,
    pace: f32,
    turn_pace: f32,
    mounted: Option<Kind>,
    /// What a press in the air gets it on, and whether it may
    second: Kind,
    shaken: bool,
}

impl Carried {
    fn by(ent: Entity, status: &Status, settings: &common_bevy::settings::Settings) -> Self {
        Carried { ent, held: status.is_held(), pace: status.pace(settings), turn_pace: status.turn_pace(settings), mounted: status.mounted, second: status.second, shaken: status.is_shaken() }
    }
}

/// Opens input `seq + 1` at the front of the queue, `under` a status that
/// has changed, and puts it on the wire, after flushing what the closing
/// input has not sent yet, so the server sees the old input whole before
/// the new one.
fn open_input(buffer: &mut InputQueue, ent: Entity, key_bits: KeyBits, under: Option<Status>, writer: &mut MessageWriter<Try>) {
    let Some(front) = buffer.queue.front_mut() else {
        panic!("Queue invariant violation: entity {ent} has empty queue");
    };
    send(front, writer);
    let Event::Input { seq, .. } = front.input else { panic!("not input") };
    let input = Event::Input { ent, key_bits, dt: 0, seq: seq.wrapping_add(1) };
    buffer.queue.push_front(Queued { under, ..Queued::next(input.clone()) });
    writer.write(Try { event: input });
}

/// Puts what `queued` holds unsent on the wire, a piece of it the server
/// runs whole and the replay runs as it did.
fn send(queued: &mut Queued, writer: &mut MessageWriter<Try>) {
    let event = queued.input.clone();
    let Event::Input { dt, .. } = &mut queued.input else { panic!("not input") };
    if *dt > 0 {
        writer.write(Try { event });
        queued.sent.push(Piece { dt: std::mem::take(dt), shut: queued.shut });
    }
}

/// Attributes the fixed tick to the open input and sends it once
/// `INPUT_SEND_MS` have gathered. Sub-millisecond time carries over, so the
/// client's clock and the server's agree over any span. Each piece runs on the
/// tiles shut to its player as it begins, as the server reads them as it
/// comes.
pub fn tick(
    time: Res<Time>,
    mut buffers: ResMut<InputQueues>,
    shuts: Shuts,
    mut writer: MessageWriter<Try>,
) {
    let delta_us = time.delta().as_micros() as u32;
    let entities: Vec<Entity> = buffers.entities().copied().collect();
    for ent in entities {
        let Some(buffer) = buffers.get_mut(&ent) else { continue };
        buffer.residual_us += delta_us;
        let dt = (buffer.residual_us / 1000) as u16;
        buffer.residual_us %= 1000;
        if dt == 0 { continue; }

        let shut = buffer.at.map_or(Shut::NONE, |at| shuts.about(ent, at));
        let Some(front) = buffer.queue.front_mut() else {
            panic!("Queue invariant violation: entity {ent} has empty queue");
        };
        let Event::Input { dt: unsent, .. } = &mut front.input else { panic!("not input") };
        if *unsent == 0 {
            front.shut = shut;
        }
        *unsent += dt;
        if *unsent >= INPUT_SEND_MS {
            send(front, &mut writer);
        }
    }
}

/// Adopts the server's position and turn state for a closed input and drops
/// it from the queue. Prediction then replays only what is still open, from
/// exactly where the server left the entity, on the status the closed input
/// left it. A confirmation behind the client's own leaving is of no one here.
pub fn do_confirm(
    mut reader: MessageReader<Do>,
    mut buffers: ResMut<InputQueues>,
    mut query: Query<(&mut Position, &mut AirTime, &mut Turn, Option<&ActorAttributes>, Option<&common_bevy::components::entity_type::EntityType>)>,
    map: Res<Map>,
    (settings, tuning): (Res<common_bevy::settings::Settings>, Res<common_bevy::tuning::Tuning>),
    mut corrections: ResMut<crate::systems::movement::Corrections>,
    snow: crate::systems::movement::Snow,
) {
    for message in reader.read() {
        let Do { event: Event::Confirm { ent, seq, position, airtime, turn } } = message else { continue };
        let (ent, seq) = (*ent, *seq);
        let Some(buffer) = buffers.get_mut(&ent) else { continue };

        // Never remove the last input: the open one accumulates.
        if buffer.queue.len() <= 1 {
            panic!("Queue invariant violation: attempted to remove last input (seq {seq}). Queue must always have at least 1 input.");
        }

        let removed = buffer.queue.pop_back().expect("queue should have at least 2 inputs");
        let Event::Input { seq: seq0, .. } = removed.input else { panic!("not input") };
        assert!(seq == seq0, "Seq mismatch: expected {seq0}, got {seq}");

        let mut status = removed.under.unwrap_or_default();
        if let Ok((mut pos, mut air, mut turn0, attrs, typ)) = query.get_mut(ent) {
            let gait = crate::systems::movement::Gait::of(attrs, &tuning);
            let predicted = crate::systems::movement::replay(&removed, *pos, *turn0, air.state, gait, &mut status, typ, snow.level(&pos), &map, &settings).position;
            let off = map.convert(position.tile - predicted.tile) + position.offset - predicted.offset;
            corrections.furthest = corrections.furthest.max(off.length());
            *pos = *position;
            air.state = *airtime;
            *turn0 = *turn;
        }

        buffer.queue.back_mut().expect("the open input").under.get_or_insert(status);

        if buffer.queue.len() > 5 {
            warn!("Input queue length: {} (confirmations lagging)", buffer.queue.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use common_bevy::{
        components::{entity_type::{actor::*, decorator::Decorator, EntityType}, position::Position, Air},
        settings::Settings,
        systems::movement::{advance, press, Afoot, MovementInput, MovementOutput},
    };
    use qrz::Qrz;

    /// Ledges, cliffs, trees and bouncers, none of them as the next.
    fn rough() -> Map {
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        for (q, r) in (-40..=40).flat_map(|q: i32| (-40..=40).map(move |r: i32| (q, r))) {
            let drawn = (q * q * 31 + r * r * 17 + q * r * 7 + q * 3 + r * 5).rem_euclid(97);
            let cover = match drawn {
                _ if drawn % 11 == 0 => common::Cover::NONE.with(1, common::Content::Pine),
                _ if drawn % 13 == 0 => common::Cover::NONE.with_bouncer(6),
                _ => common::Cover::NONE,
            };
            map.insert(Qrz { q, r, z: [0, 0, 1, 1, 2, 5][drawn as usize % 6] }, EntityType::Decorator(Decorator { cover, is_solid: false }));
        }
        map
    }

    /// What a system takes twice over is told only as it is first run, in a
    /// panic: each that works the player's keys is set up here.
    #[test]
    fn no_system_of_the_keys_takes_a_thing_twice() {
        fn sets_up<M>(system: impl IntoSystem<(), (), M>) {
            IntoSystem::into_system(system).initialize(&mut World::new());
        }
        sets_up(update_keybits);
        sets_up(strike);
        sets_up(super::tick);
        sets_up(do_confirm);
        sets_up(crate::systems::focus::track);
        sets_up(crate::systems::help::show);
        sets_up(crate::systems::lock::update);
        sets_up(crate::systems::mount::request);
        sets_up(crate::systems::gathering::request);
        sets_up(crate::systems::building::request);
        sets_up(crate::systems::building::update_claim);
        sets_up(crate::systems::chart::request);
        sets_up(crate::systems::planning::request);
        sets_up(crate::systems::settlers::request);
        sets_up(crate::systems::settlers::load);
        sets_up(crate::systems::drop_panel::handle_keys);
        sets_up(crate::systems::bag_panel::handle_numpad);
        sets_up(crate::systems::equipment_panel::handle_numpad);
        sets_up(crate::systems::mounts_panel::handle_numpad);
        sets_up(crate::systems::mounts_panel::update);
        sets_up(crate::systems::character_panel::toggle_panel);
        sets_up(crate::systems::character_panel_respec::handle_numpad);
        sets_up(crate::systems::skills_panel::handle_numpad);
        sets_up(crate::systems::skills_panel::place);
        sets_up(crate::systems::closeup::turn);
        sets_up(crate::systems::aim::offer);
        sets_up(crate::systems::warn::update);
        sets_up(crate::systems::targeting::update_targets);
        sets_up(crate::systems::movement::predict_local_player);
        sets_up(crate::systems::movement::simulate_remote);
        sets_up(crate::systems::combat_ui::update_activation_bars);
        sets_up(crate::systems::combat_ui::update_guard);
    }

    /// 0 jumps over the bare world, and is a panel's or the console's while
    /// one is open; and with the arrows taken nothing moves the character,
    /// though one locked on a foe faces it still.
    #[test]
    fn a_key_taken_by_what_is_open_moves_no_character() {
        use crate::systems::focus::{Focus, Panel, Takes};
        let moves = |open: Option<(Panel, Takes)>, key: KeyCode, locked: bool| {
            let mut world = World::new();
            world.insert_resource(rough());
            world.init_resource::<ButtonInput<KeyCode>>();
            world.init_resource::<crate::systems::help::Help>();
            world.init_resource::<bevy::diagnostic::FrameCount>();
            world.init_resource::<Time>();
            world.init_resource::<common_bevy::tuning::Tuning>();
            world.init_resource::<Settings>();
            world.init_resource::<crate::resources::Server>();
            world.init_resource::<Focus>();
            world.init_resource::<InputQueues>();
            world.init_resource::<crate::systems::camera::Look>();
            world.init_resource::<Settling>();
            world.init_resource::<Held>();
            world.init_resource::<Messages<Try>>();
            world.init_resource::<Messages<Do>>();
            world.insert_resource(Lock { foe: locked.then_some(Entity::PLACEHOLDER), faces: locked.then_some(Heading::NORTH.turned(5)) });
            if let Some((panel, takes)) = open {
                world.resource_mut::<Focus>().set(panel, Some(takes));
            }
            world.resource_mut::<ButtonInput<KeyCode>>().press(key);
            let player = world.spawn((Actor, KeyBits::default(), Target::default(), Status::default())).id();
            world.run_system_once(update_keybits).unwrap();
            let keys = world.get::<KeyBits>(player).unwrap();
            assert_eq!(keys.faces.is_some(), locked);
            keys.key_bits != 0
        };
        assert!(moves(None, KEYCODE_JUMP, false), "nothing is open");
        for panel in [Panel::Console, Panel::Character, Panel::Loot] {
            assert!(!moves(Some((panel, Takes::Numpad)), KEYCODE_JUMP, false), "{panel:?} has it");
            assert!(moves(Some((panel, Takes::Numpad)), KEYCODE_UP, false), "and leaves the arrows");
        }
        assert!(!moves(Some((Panel::Planning, Takes::Played)), KEYCODE_UP, false));
        assert!(moves(None, KEYCODE_JUMP, true));
        assert!(!moves(Some((Panel::Menu, Takes::Screen)), KEYCODE_JUMP, true));
    }

    /// The arrows go nowhere while a blow or a skill is under way, but for a
    /// build that moves through one, and a dash goes the way they point; through
    /// a parry they go as ever.
    #[test]
    fn a_blow_or_a_skill_under_way_holds_the_arrows_and_not_the_dash() {
        use common_bevy::components::Attribute;
        let goes = |ability: AbilityType, talent: i8, dashes: bool| {
            let mut world = World::new();
            world.insert_resource(Map::new(qrz::Map::new(1.0, 1.0)));
            world.init_resource::<ButtonInput<KeyCode>>();
            world.init_resource::<crate::systems::help::Help>();
            world.init_resource::<bevy::diagnostic::FrameCount>();
            world.init_resource::<Time>();
            world.init_resource::<common_bevy::tuning::Tuning>();
            world.init_resource::<Settings>();
            world.init_resource::<crate::systems::focus::Focus>();
            world.init_resource::<InputQueues>();
            world.init_resource::<crate::systems::camera::Look>();
            world.init_resource::<Settling>();
            world.init_resource::<Held>();
            world.init_resource::<Lock>();
            world.init_resource::<Messages<Try>>();
            world.init_resource::<Messages<Do>>();
            let mut server = crate::resources::Server::default();
            server.sync(Moment::from_millis(10_000), 0);
            let now = server.now(0);
            world.insert_resource(server);
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KEYCODE_UP);
            if dashes {
                keys.press(KEYCODE_DASH);
            }
            let activation = Activation { ability, target: None, began: now - std::time::Duration::from_millis(300), length: std::time::Duration::from_secs(1) };
            let player = world.spawn((
                Actor, KeyBits::default(), Target::default(), Status::default(), Activating(Some(activation)), AirTime::default(),
                Endurance { state: 100.0, max: 100.0 }, ActorAttributes::in_one(Attribute::Talent, talent),
            )).id();
            world.run_system_once(update_keybits).unwrap();
            let keys = world.get::<KeyBits>(player).unwrap();
            (keys.is_pressed(KB_FORWARD), keys.is_pressed(KB_DASH))
        };
        assert_eq!(goes(AbilityType::Overpower, 0, false), (false, false));
        assert_eq!(goes(AbilityType::Overpower, 4, false), (true, false), "a build of Flow's");
        assert_eq!([goes(AbilityType::Cut, 0, false), goes(AbilityType::Cut, 4, false)], [(false, false), (true, false)]);
        assert_eq!(goes(AbilityType::Parry, 0, false), (true, false));
        assert_eq!(goes(AbilityType::Overpower, 0, true), (true, true), "a dash breaks out, ahead");
    }

    /// Runs a player for `secs` with Up held throughout and the swing's key down
    /// in the spans of `held`, in seconds: each blow it struck and when, and
    /// whether it was under way with the player walking, or between two with the
    /// player standing, for longer than a few frames of either.
    fn swung(secs: f32, held: &[(f32, f32)]) -> (Vec<(AbilityType, f32)>, usize, usize) {
        const FRAME: f32 = 0.016;
        let mut app = App::new();
        app.insert_resource(Map::new(qrz::Map::new(1.0, 1.0)));
        app.init_resource::<ButtonInput<KeyCode>>().init_resource::<crate::systems::help::Help>().init_resource::<bevy::diagnostic::FrameCount>();
        app.init_resource::<Time>().init_resource::<common_bevy::tuning::Tuning>().init_resource::<Settings>().init_resource::<crate::systems::focus::Focus>();
        app.init_resource::<InputQueues>().init_resource::<crate::systems::camera::Look>().init_resource::<Settling>().init_resource::<Held>().init_resource::<Lock>();
        app.add_message::<Try>().add_message::<Do>();
        let mut server = crate::resources::Server::default();
        server.sync(Moment::from_millis(10_000), 0);
        app.insert_resource(server);
        app.add_systems(Update, (strike, crate::systems::combat::track, update_keybits).chain());
        let player = app.world_mut().spawn((
            Actor, KeyBits::default(), Target::default(), Status::default(), Activating::default(), AirTime::default(), Cycle::default(),
            Endurance { state: 100.0, max: 100.0 }, Transform::default(), Loc::default(), Heading::default(),
            common_bevy::components::activation::Recharges::default(),
        )).id();
        let start = Moment::from_millis(10_000);
        let (mut blows, mut walked, mut stood) = (Vec::new(), 0, 0);
        for frame in 0..(secs / FRAME) as usize {
            let t = frame as f32 * FRAME;
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(FRAME));
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.clear();
            keys.press(KEYCODE_UP);
            if held.iter().any(|&(from, to)| (from..to).contains(&t)) { keys.press(KEYCODE_SWING) } else { keys.release(KEYCODE_SWING) }
            app.update();
            for message in app.world_mut().resource_mut::<Messages<Do>>().drain() {
                if let Event::Activate { activation, .. } = message.event {
                    blows.push((activation.ability, activation.began.since(start).as_secs_f32()));
                }
            }
            let acts = app.world().get::<Activating>(player).unwrap().0.is_some();
            let walks = app.world().get::<KeyBits>(player).unwrap().is_pressed(KB_FORWARD);
            walked += (acts && walks) as usize;
            stood += (!acts && !walks) as usize;
        }
        (blows, walked, stood)
    }

    /// A tap strikes one blow, the next of the swing where it follows soon
    /// enough, and a key kept down strikes on, its player walking between the
    /// blows and standing through each.
    #[test]
    fn a_tap_strikes_one_blow_and_a_held_key_lets_its_player_go_between_them() {
        use AbilityType::{Backcut, Cleave, Cut};
        let struck = |held: &[(f32, f32)]| swung(3.0, held).0.into_iter().map(|(blow, _)| blow).collect::<Vec<_>>();
        assert_eq!(struck(&[(0.1, 0.2)]), [Cut]);
        assert_eq!(struck(&[(0.1, 0.2), (0.7, 0.8)]), [Cut, Backcut]);
        assert_eq!(struck(&[(0.1, 0.2), (0.7, 0.8), (1.4, 1.5)]), [Cut, Backcut, Cleave]);
        assert_eq!(struck(&[(0.1, 0.2), (0.45, 0.5)]), [Cut, Backcut], "a tap a little early is kept for its moment");
        assert_eq!(struck(&[(0.1, 0.2), (1.9, 2.0)]), [Cut, Cut], "one too late begins again");

        let tuning = common_bevy::tuning::Tuning::DEFAULT;
        let (blows, walked, stood) = swung(5.0, &[(0.1, 5.0)]);
        assert!(blows.iter().map(|&(blow, _)| blow).eq(AbilityType::SWING.into_iter().cycle().take(blows.len())) && blows.len() >= 5, "{blows:?}");
        for pair in blows.windows(2) {
            let gap = pair[1].1 - pair[0].1 - tuning.activation(pair[0].0);
            assert!(gap > 0.1, "{gap} s free behind {:?}", pair[0].0);
        }
        // The keys are read a frame behind what begins and ends
        assert!(walked <= blows.len() && stood <= blows.len() + 1, "it walked {walked} frames of its blows and stood {stood} between them");
    }

    /// One that hears of a hit is off its second mount and gets on none until
    /// that is over, and a mount it has changed to is the one it then gets on.
    #[test]
    fn news_of_a_hit_has_a_player_off_its_second_mount_for_a_while() {
        let mut app = App::new();
        app.insert_resource(rough());
        app.init_resource::<ButtonInput<KeyCode>>();
        app.init_resource::<crate::systems::help::Help>();
        app.init_resource::<bevy::diagnostic::FrameCount>();
        app.init_resource::<Time>();
        app.init_resource::<common_bevy::tuning::Tuning>();
        app.init_resource::<Settings>();
        app.init_resource::<crate::resources::Server>();
        app.init_resource::<crate::systems::focus::Focus>();
        app.init_resource::<InputQueues>();
        app.init_resource::<crate::systems::camera::Look>();
        app.init_resource::<Settling>();
        app.init_resource::<Held>();
        app.init_resource::<Lock>();
        app.add_message::<Try>();
        app.add_message::<Do>();
        app.add_systems(Update, update_keybits);
        let player = app.world_mut().spawn((Actor, KeyBits::default(), Target::default(), Status { second: Kind::Skis, ..default() })).id();
        app.world_mut().resource_mut::<InputQueues>().extend_one((player, InputQueue {
            queue: [Queued::next(Event::Input { ent: player, key_bits: default(), dt: 0, seq: 1 })].into(), ..default() }));
        let mut rides = |jumps: bool, hit: bool, second: Kind| {
            let mut status = Status { second, ..default() };
            if hit {
                status.shake(1.0);
            }
            *app.world_mut().get_mut::<Status>(player).unwrap() = status;
            let mut keys = ButtonInput::<KeyCode>::default();
            if jumps {
                keys.press(KEYCODE_JUMP);
            }
            app.insert_resource(keys);
            app.update();
            let world = app.world();
            let queue = &world.resource::<InputQueues>().get(&player).unwrap().queue;
            let above = Position { tile: Qrz { q: 0, r: 0, z: 40 }, offset: Vec3::ZERO };
            let (out, status) = crate::systems::movement::replayed(queue, above, Turn::default(), Air::Falling(0), default(), None, 0, world.resource::<Map>(), world.resource::<Settings>());
            (status.mounted, out.airtime == Air::Gliding)
        };
        assert_eq!(rides(false, false, Kind::Skis), (None, false));
        assert_eq!(rides(true, false, Kind::Skis), (Some(Kind::Skis), false), "it has not heard");
        assert_eq!(rides(false, true, Kind::Skis), (None, false), "it hears");
        assert_eq!(rides(true, true, Kind::Skis), (None, false), "and gets on none");
        assert_eq!(rides(false, false, Kind::Glider), (None, false), "it is over it, and has taken its glider");
        assert_eq!(rides(true, false, Kind::Glider), (None, true), "which it opens at once");
        assert_eq!(rides(false, true, Kind::Glider), (None, false), "and another hit has it from under that");
    }

    /// The server runs a player's messages as they come and its client runs
    /// what it sent over again: walking, turning, jumping, gliding, thrown by
    /// a bouncer and going round a foe it faces, over rough ground, on a horse
    /// until it is off it, the two have the player at one place, to the bit,
    /// at every tick.
    #[test]
    fn a_player_is_replayed_to_where_the_server_has_it() {
        /// Over some of the rough ground
        const SNOW: i32 = 0;
        let (map, settings) = (rough(), Settings::default());
        let typ = EntityType::Actor(ActorImpl::new(Origin::Evolved, Approach::Direct, Resilience::Vital, ActorIdentity::Player(default())));
        let run = |at: MovementOutput, status: &mut Status, keys: KeyBits, dt: u16, gait: crate::systems::movement::Gait| {
            let out = advance(MovementInput {
                position: at.position,
                heading: keys.faced(at.heading, status.turn_pace(&settings)),
                course: keys.course(),
                turn: keys.turn(),
                since_step_ms: at.since_step_ms,
                airtime: at.airtime,
                movement_speed: gait.speed,
                pace: status.pace(&settings),
                turn_pace: status.turn_pace(&settings),
                collides: true,
                frame: ActorIdentity::frame_of(Some(&typ), Some(status)),
                trunk: at.trunk,
                draft: ActorIdentity::draft_of(Some(&typ), Some(status)),
                shut: Shut::NONE,
                sprint_ms: at.sprint_ms,
                keeps: keys.keeps(gait.kept),
                halts: keys.halts(gait.kept) || status.mounted.is_some(),
                momentum: status.momentum(&settings),
                carry: at.carry,
                afoot: Afoot::of(Some(&typ), Some(status), &settings),
                settings,
            }, dt, &map);
            common_bevy::systems::movement::settle(status, &out, SNOW, &map);
            out
        };
        let (mut glided, mut dashed, mut sprinted, mut eased, mut rode, mut skied, mut thrown) = (0, 0, 0, 0, 0, 0, 0);
        for walk in 0..36u32 {
            // Half of them of a build that moves through its own blows
            let gait = crate::systems::movement::Gait { kept: [0.0, 0.6][walk as usize / 2 % 2], ..default() };
            let run = |at: MovementOutput, status: &mut Status, keys: KeyBits, dt: u16| run(at, status, keys, dt, gait);
            let mut world = World::new();
            world.init_resource::<Messages<Try>>();
            world.init_resource::<Time>();
            world.init_resource::<InputQueues>();
            world.init_resource::<Held>();
            world.insert_resource(rough());
            let ent = world.spawn_empty().id();
            let rides = Status { mounted: (walk % 2 == 1).then_some(Kind::Horse), second: if walk >= 24 { Kind::Skis } else { Kind::Glider }, ..default() };
            let mut status = rides;
            world.resource_mut::<InputQueues>().extend_one((ent, InputQueue {
                queue: [Queued { under: Some(rides), ..Queued::next(Event::Input { ent, key_bits: default(), dt: 0, seq: 1 }) }].into(), ..default() }));
            let turn = Turn { heading: common_bevy::components::heading::Heading::from_slot(walk as u8), ..default() };
            let start = Position::at_tile(map.get_by_qr(walk as i32 % 5 - 2, walk as i32 % 7 - 3).unwrap().0 + Qrz::Z);
            let mut server = MovementOutput { position: start, heading: turn.heading, since_step_ms: turn.since_step_ms, airtime: Air::Grounded, trunk: turn.trunk, sprint_ms: turn.sprint_ms, carry: turn.carry, fell_ms: 0 };
            let mut open = 1;
            for tick in 0..250u32 {
                // New keys every so often, a jump, a press in the air and a
                // dash among them; and for a while in each walk a foe is faced,
                // which goes round it by leaps
                let (keyed, faced) = (tick % 23 == walk % 23, (tick / 60) % 2 == 1);
                if keyed || faced && tick % 7 == 0 || tick % 120 == 0 {
                    let faces = faced.then(|| common_bevy::components::heading::Heading::from_slot((tick * 5 / 7 % 24) as u8));
                    let keys = [KB_FORWARD, KB_FORWARD | KB_JUMP, KB_FORWARD | KB_JUMP | KB_LEFT, KB_FORWARD | KB_RIGHT, KB_BACK, KB_FORWARD | KB_SIDE_LEFT, KB_SIDE_RIGHT | KB_DASH, KB_SIDE_RIGHT, KB_FORWARD | KB_EASE, KB_DASH, KB_FORWARD | KB_HALT][((tick / 23 + walk) % 11) as usize];
                    world.run_system_once(move |mut buffers: ResMut<InputQueues>, mut writer: MessageWriter<Try>| {
                        open_input(buffers.get_mut(&ent).unwrap(), ent, KeyBits { faces, ..keys.into() }, None, &mut writer);
                    }).unwrap();
                }
                world.resource_mut::<Time>().advance_by(std::time::Duration::from_micros(15_625));
                world.run_system_once(super::tick).unwrap();
                for Try { event } in world.resource_mut::<Messages<Try>>().drain() {
                    let Event::Input { key_bits, dt, seq, .. } = event else { continue };
                    if seq != open && key_bits.is_pressed(KB_JUMP) {
                        server.airtime = press(server.airtime, key_bits.course(), Some(&typ), &mut status, &mut server.carry, &settings);
                    }
                    if seq != open && key_bits.is_pressed(KB_DASH) {
                        server.airtime = dash(server.airtime, key_bits.course(), key_bits.faced(server.heading, status.turn_pace(&settings)), &status, &settings);
                    }
                    open = seq;
                    let mounted = status.mounted == Some(Kind::Horse);
                    server = run(server, &mut status, key_bits, dt);
                    thrown += (mounted && status.mounted.is_none()) as u32;
                }
                let queue = &world.resource::<InputQueues>().get(&ent).unwrap().queue;
                let (client, left) = crate::systems::movement::replayed(queue, start, turn, Air::Grounded, gait, Some(&typ), SNOW, &map, &settings);
                let Event::Input { key_bits, dt: unsent, .. } = queue.front().unwrap().input else { unreachable!() };
                let mut status = status;
                assert_eq!(client, run(server, &mut status, key_bits, unsent), "walk {walk}, tick {tick}");
                assert_eq!(left, status, "walk {walk}, tick {tick}: on its horse on one side and off it on the other");
                rode += (left.mounted == Some(Kind::Horse)) as u32;
                skied += (left.mounted == Some(Kind::Skis) && client.carry.pace() > 0.0) as u32;
                glided += (client.airtime == Air::Gliding) as u32;
                dashed += matches!(client.airtime, Air::Dashing { .. }) as u32;
                let sprints = client.sprint_ms > 0 && !matches!(client.airtime, Air::Dashing { .. });
                sprinted += sprints as u32;
                eased += (sprints && key_bits.is_pressed(KB_EASE)) as u32;
            }
        }
        assert!(glided > 100 && dashed > 100 && sprinted > 100 && eased > 100 && rode > 100 && skied > 100, "it glided {glided} ticks, dashed {dashed}, sprinted {sprinted}, {eased} of them through a blow, rode {rode} and skied {skied}");
        assert!(thrown > 2, "bouncers threw {thrown} off a horse");
    }
}
