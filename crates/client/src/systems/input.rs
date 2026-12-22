//! Keyboard to input messages. The client owns the clock for its own
//! movement: every fixed tick it attributes the elapsed time to the open
//! input and sends it, and every change of keys opens a new one. Only keys
//! cross the wire; the heading is what the server makes of them.

use bevy::prelude::*;
use qrz::Convert;

use crate::{components::Displacing, *};
use common_bevy::{
    components::{
        keybits::*,
        position::Position,
        status::Status,
        target::Target,
        ActorAttributes, AirTime, Turn,
    },
    message::{Event, *},
    resources::{map::Map, *},
    systems::movement::MOVEMENT_SPEED,
};

pub const KEYCODE_JUMP: KeyCode = KeyCode::Numpad0;
pub const KEYCODE_UP: KeyCode = KeyCode::ArrowUp;
pub const KEYCODE_DOWN: KeyCode = KeyCode::ArrowDown;
pub const KEYCODE_LEFT: KeyCode = KeyCode::ArrowLeft;
pub const KEYCODE_RIGHT: KeyCode = KeyCode::ArrowRight;
/// Held, the arrows look about instead of moving: the character stands.
pub const KEYCODE_LOOK: KeyCode = KeyCode::ControlLeft;

/// Milliseconds an input stays open before a new one is opened for the same
/// keys, so the server confirms at least this often.
pub const INPUT_ROLL_MS: u128 = 1000;

/// Milliseconds of an open input accumulated before they go on the wire.
pub const INPUT_SEND_MS: u16 = 50;

/// How much longer the walk keys read as released: `activation::SETTLE`
/// from the press of a skill that takes time, a gather or a build, which
/// a walk key let go a moment late would break off. A new input opens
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
    console: Res<crate::plugins::console::DevConsole>,
    menu: Res<crate::plugins::shell::menu::GameMenu>,
    focus: Res<crate::systems::focus::NumpadFocus>,
    panel: Res<crate::systems::character_panel::CharacterPanelState>,
    mut query: Query<(Entity, &mut KeyBits, &Target, Option<&common_bevy::components::loadout::Loadout>, Option<&common_bevy::components::ActorAttributes>, Option<&common_bevy::components::activation::Activating>, &Status), With<Actor>>,
    (tuning, settings): (Res<common_bevy::tuning::Tuning>, Res<common_bevy::settings::Settings>),
    mut writer: MessageWriter<Try>,
    mut buffers: ResMut<InputQueues>,
    dt: Res<Time>,
    mut look: ResMut<crate::systems::camera::Look>,
    mut settling: ResMut<Settling>,
    (mut used, mut carried): (Local<Option<AbilityType>>, Local<Option<Carried>>),
    sliding: Query<(), (With<Actor>, Changed<Displacing>)>,
) {
    // The menu and the console's world clock, whose arrows scrub the
    // clock, are modal: while one is open every gameplay key reads as
    // released, so the character stops and nothing fires. A panel is not;
    // an open one has the numpad, so the jump on it fires only with none
    // open.
    let modal = menu.open
        || (console.visible && console.current_menu == crate::plugins::console::MenuPath::WorldClock)
        // The plan of a hub has the arrows for its cursor
        || focus.has(crate::systems::focus::Panel::Planning);
    let Ok((ent, mut keybits0, target, held, attrs, activating, &status)) = query.single_mut() else { return };
    let attrs = attrs.copied().unwrap_or_default();
    let bar = held.copied().unwrap_or_default().0;
    let under_way = activating.and_then(|activating| activating.0).map(|activation| activation.ability);

    let delta_ns = dt.delta().as_nanos();
    keybits0.accumulator += delta_ns;

    settling.left = settling.left.saturating_sub(dt.delta());
    let mut keybits = KeyBits::default();
    if !modal {
        // The player's kit: each key's ability, used on the hostile it
        // faces, an empty key doing nothing. A skill picked in the skills
        // tab is placed by the keys instead (`skills_panel::place`).
        let kit = bar.into_iter().map(|ability| ability.filter(|_| panel.placing().is_none()));
        for (key, ability) in crate::systems::action_bar::KEYS.into_iter().zip(kit) {
            let Some(ability) = ability else { continue };
            // Asked here only to show it: the server's gate is the one
            // that refuses, so the press is sent whatever this one says
            let refused = presses.refusal(ability);
            if keys.pressed(key, crate::systems::skill_text::describe_now(ability, &attrs, &tuning, refused)) {
                if let Some(reason) = refused {
                    presses.refuse(ability, reason);
                } else {
                    if tuning.activation(ability) > 0.0 {
                        settling.begin();
                    }
                    // Behind a skill under way the press queues, and
                    // begins nothing its key holds
                    if under_way.is_none() {
                        *used = Some(ability);
                    }
                }
                writer.write(Try { event: Event::UseAbility { ent, ability, target: target.entity }});
            }
        }

        keybits.set_pressed([KB_JUMP], focus.is_empty() && keys.pressed(KEYCODE_JUMP, "Jump; in the air, open the glider or let it go"));
        if keys.held(KEYCODE_LOOK, "Hold to look around: the arrows look instead of moving") {
            let right = keys.held(KEYCODE_RIGHT, "Look right") as i32 - keys.held(KEYCODE_LEFT, "Look left") as i32;
            let up = keys.held(KEYCODE_UP, "Look up") as i32 - keys.held(KEYCODE_DOWN, "Look down") as i32;
            *look = look.moved(Vec2::new(right as f32, up as f32), dt.delta_secs());
        } else {
            *look = default();
            let walks = settling.left.is_zero();
            keybits.set_pressed([KB_FORWARD], keys.held(KEYCODE_UP, "Move forward") && walks);
            keybits.set_pressed([KB_BACK], keys.held(KEYCODE_DOWN, "Move back, facing ahead") && walks);
            keybits.set_pressed([KB_LEFT], keys.held(KEYCODE_LEFT, "Turn left"));
            keybits.set_pressed([KB_RIGHT], keys.held(KEYCODE_RIGHT, "Turn right"));
        }
    } else {
        *look = default();
    }
    // Letting go of the key of the skill under way ends its hold, read
    // whatever is open so a hold never outlasts its key. The skill is the
    // one the server says is activating, or the one just asked for whose
    // answer is still to come. A build that holds nothing sends none.
    for (key, ability) in crate::systems::action_bar::KEYS.into_iter().zip(bar) {
        if ability.is_none() || !keys.released(key) {
            continue;
        }
        let asked = *used == ability;
        if asked {
            *used = None;
        }
        if (asked || under_way == ability) && attrs.hold_limit(&tuning) > 1.0 {
            writer.write(Try { event: Event::Release { ent } });
        }
    }

    // A new input opens when the keys change or what the player moves under
    // does, behind a press that settles, as a slide begins, since the one
    // open began before it, or after INPUT_ROLL_MS so the server confirms at
    // least that often.
    let now = Carried::by(ent, &status, &settings);
    let under = (carried.replace(now) != Some(now)).then_some(status);
    let opens = std::mem::take(&mut settling.opens) || !sliding.is_empty() || under.is_some();
    if opens || !keybits0.same_input(&keybits) || keybits0.accumulator >= INPUT_ROLL_MS * 1_000_000 {
        *keybits0 = keybits;
        let Some(buffer) = buffers.get_mut(&ent) else { return };
        open_input(buffer, ent, keybits, under, &mut writer);
    }
}

/// What a status has an actor move under: what the physics reads of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carried {
    ent: Entity,
    held: bool,
    pace: f32,
    turn_pace: f32,
    mounted: bool,
}

impl Carried {
    fn by(ent: Entity, status: &Status, settings: &common_bevy::settings::Settings) -> Self {
        Carried { ent, held: status.is_held(), pace: status.pace(settings), turn_pace: status.turn_pace(settings), mounted: status.mounted }
    }
}

/// Opens input `seq + 1` at the front of the queue, `under` a status that
/// has changed, and puts it on the wire, after flushing what the closing
/// input has not sent yet, so the server sees the old input whole before
/// the new one.
fn open_input(buffer: &mut InputQueue, ent: Entity, key_bits: KeyBits, under: Option<Status>, writer: &mut MessageWriter<Try>) {
    let Some(Queued { input: Event::Input { key_bits: kb0, seq: seq0, .. }, .. }) = buffer.queue.front().cloned() else {
        panic!("Queue invariant violation: entity {ent} has empty queue");
    };
    if buffer.unsent_ms > 0 {
        writer.write(Try { event: Event::Input { ent, key_bits: kb0, dt: buffer.unsent_ms, seq: seq0 }});
        buffer.unsent_ms = 0;
    }
    let seq = seq0.wrapping_add(1);
    buffer.queue.push_front(Queued { input: Event::Input { ent, key_bits, dt: 0, seq }, under });
    writer.write(Try { event: Event::Input { ent, key_bits, dt: 0, seq }});
}

/// Attributes the fixed tick to the open input and sends it once
/// `INPUT_SEND_MS` have gathered. Sub-millisecond time carries over, so the
/// client's clock and the server's agree over any span.
pub fn tick(
    time: Res<Time>,
    mut buffers: ResMut<InputQueues>,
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

        let Some(Queued { input: Event::Input { key_bits, dt: dt0, seq, .. }, .. }) = buffer.queue.front_mut() else {
            panic!("Queue invariant violation: entity {ent} has empty queue");
        };
        *dt0 = dt0.saturating_add(dt);
        let (key_bits, seq) = (*key_bits, *seq);

        buffer.unsent_ms += dt;
        if buffer.unsent_ms >= INPUT_SEND_MS {
            writer.write(Try { event: Event::Input { ent, key_bits, dt: buffer.unsent_ms, seq }});
            buffer.unsent_ms = 0;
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
    settings: Res<common_bevy::settings::Settings>,
    mut corrections: ResMut<crate::systems::movement::Corrections>,
) {
    for message in reader.read() {
        let Do { event: Event::Confirm { ent, seq, position, airtime, turn } } = message else { continue };
        let (ent, seq) = (*ent, *seq);
        let Some(buffer) = buffers.get_mut(&ent) else { continue };

        // Never remove the last input: the open one accumulates.
        if buffer.queue.len() <= 1 {
            panic!("Queue invariant violation: attempted to remove last input (seq {seq}). Queue must always have at least 1 input.");
        }

        let Queued { input: removed, under } = buffer.queue.pop_back().expect("queue should have at least 2 inputs");
        let Event::Input { seq: seq0, .. } = removed else { panic!("not input") };
        assert!(seq == seq0, "Seq mismatch: expected {seq0}, got {seq}");

        let mut status = under.unwrap_or_default();
        if let Ok((mut pos, mut air, mut turn0, attrs, typ)) = query.get_mut(ent) {
            let speed = attrs.map_or(MOVEMENT_SPEED, |a| a.movement_speed());
            let predicted = crate::systems::movement::replay(&removed, *pos, *turn0, air.state, speed, &mut status, typ, &map, &settings).position;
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
