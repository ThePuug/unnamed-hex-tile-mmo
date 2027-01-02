use bevy::{ecs::{query::QueryData, system::SystemParam}, prelude::*};

use common_bevy::{
    components::{
        activation::{Activating, Recharges}, entity_type::EntityType, heading::Heading, loadout::Loadout, resources::{Endurance, Health},
        status::Status, target::Target, Actor, ActorAttributes, AttackRange, Loc,
    },
    message::{AbilityType, Do, Event as GameEvent},
    moment::Moment,
    systems::{combat::gate::{admits, AbilityFailReason, Standing}, targeting},
};
use common_bevy::tuning::Tuning;

use crate::plugins::{lettering::{CREAM, GOLD, INK}, stone::{framed, Edge, Stone}};
use crate::systems::{combat_ui, pools, skill_text, status_marks, struck};

/// Marker component for individual ability slot UI
#[derive(Component)]
pub struct AbilitySlot {
    pub ability: Option<AbilityType>,
}

/// Half the viewed actor's bar, the four slots from this one of its `KEYS`
#[derive(Component)]
pub struct AbilitySlots(usize);

/// The skill an actor has queued behind the one it is activating, as the
/// server last said (`Event::Queued`): on the client's own character alone.
#[derive(Clone, Component, Copy, Debug, Eq, PartialEq)]
pub struct Queued(pub AbilityType);

/// The picture in a slot
#[derive(Component)]
pub struct SlotIcon;

/// The stone round it, which says whether its key would do anything now
#[derive(Component)]
pub struct SlotEdge;

/// The grey over it while its key would do nothing wherever its holder went
#[derive(Component)]
pub struct SlotVeil;

/// Marker for ability slot keybind label
#[derive(Component)]
pub struct SlotKeybind;

/// The shade over the part of a slot its recharge has yet to light: hung
/// from the top, so the slot fills from the bottom as the recharge runs
#[derive(Component)]
pub struct CooldownOverlay;

/// Side of the picture in one of the bar's slots, in px
const PICTURE_PX: f32 = 72.;
/// The pools' hexagon's height, in px
const HEXAGON_PX: f32 = 121.;
/// Room between the bar's slots
const SLOT_GAP_PX: f32 = 5.;
/// Room between the row and the line under it
const LINE_GAP_PX: f32 = 4.;
/// Width of the viewed actor's activation bar, in px
const ACTIVATION_PX: f32 = 300.;

/// Lays out what the viewed actor fights by, along the bottom of the
/// screen: its action bar in one row, the pools' hexagon between its halves,
/// each half empty until `sync_loadout` fills it; under the row how far it has
/// come to its next level (`levels::line`); over it its
/// activation bar, and over that the marks of its status; and over the row's
/// right end the mounts the player has with it.
pub fn setup(
    mut commands: Commands,
    query: Query<Entity, With<IsDefaultUiCamera>>,
    mut materials: ResMut<Assets<pools::PoolsMaterial>>,
) {
    let camera = query.single().expect("query did not return exactly one result");

    commands.spawn((
        UiTargetCamera(camera),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.),
            bottom: Val::Px(10.),
            left: Val::Px(0.),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(6.),
            ..default()
        },
        Pickable::IGNORE,
        crate::components::ViewHud,
    ))
    .with_children(|parent| {
        status_marks::row(parent, status_marks::Of::Viewed, Node::default());
        combat_ui::activation_bar(parent.spawn_empty(), None, ACTIVATION_PX, Node::default());
        let row = Node { align_items: AlignItems::Center, column_gap: Val::Px(SLOT_GAP_PX), ..default() };
        parent.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(LINE_GAP_PX), ..default() }).with_children(|under| {
            under.spawn(row.clone()).with_children(|bar| {
                bar.spawn((row.clone(), AbilitySlots(0)));
                pools::hexagon(bar, &mut materials, Val::Px(HEXAGON_PX));
                bar.spawn((row, AbilitySlots(KEYS.len() / 2)));
                crate::systems::mounts_panel::spawn_beside(bar);
            });
            crate::systems::levels::line(under);
        });
    });
}

/// The bar's keys, a slot each of a `Loadout`'s eight.
pub const KEYS: [KeyCode; 8] = [
    KeyCode::KeyQ, KeyCode::KeyW, KeyCode::KeyE, KeyCode::KeyR,
    KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD, KeyCode::KeyF,
];

/// What stands on each of the bar's keys for an actor of `typ`: a player's
/// own bar, `held`, an empty key empty; a creature's blows in its cycle's
/// order from the first key.
pub fn loadout(typ: &EntityType, held: Option<&Loadout>) -> [Option<AbilityType>; 8] {
    use common_bevy::components::entity_type::actor::ActorIdentity;
    match typ {
        EntityType::Actor(actor) => match actor.identity {
            ActorIdentity::Player(_) => held.copied().unwrap_or_default().0,
            ActorIdentity::Npc(_) | ActorIdentity::Animal(_) => {
                let mut bar = [None; 8];
                for (slot, &ability) in bar.iter_mut().zip(actor.identity.cycle()) {
                    *slot = Some(ability);
                }
                bar
            }
            ActorIdentity::Nest(_) | ActorIdentity::Settler(_) => [None; 8],
        },
        _ => [None; 8],
    }
}

/// Fills the bar with the loadout of the actor the client sees as, anew
/// whenever that actor or its bar changes.
pub fn sync_loadout(
    asset_server: Res<AssetServer>,
    mut commands: Commands,
    seer: Query<(Entity, &EntityType, Option<&Loadout>), With<crate::components::Viewed>>,
    halves: Query<(Entity, &AbilitySlots)>,
    mut shown: Local<Option<(Entity, Option<Loadout>)>>,
) {
    let seer = seer.single().ok();
    let seen = seer.map(|(ent, _, held)| (ent, held.copied()));
    if seen == *shown {
        return;
    }
    *shown = seen;
    for (half, &AbilitySlots(first)) in &halves {
        commands.entity(half).despawn_related::<Children>();
        let Some((_, typ, held)) = seer else { continue };
        commands.entity(half).with_children(|parent| {
            for (keybind, ability) in crate::caps!(KEYS).into_iter().zip(loadout(typ, held)).skip(first).take(KEYS.len() / 2) {
                spawn_slot(parent, keybind, ability, ability.map(|a| asset_server.load(icon_path(a))));
            }
        });
    }
}

/// Where a skill's icon is: `icons/skills/` and its name in kebab case,
/// `PerfectStride` at `perfect-stride.png`, as the assets repo's icongen
/// names what it draws.
pub fn icon_path(ability: AbilityType) -> String {
    let mut stem = String::new();
    for (i, c) in format!("{ability:?}").chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            stem.push('-');
        }
        stem.push(c.to_ascii_lowercase());
    }
    format!("icons/skills/{stem}.png")
}


/// The stone of the slot whose skill is queued
const QUEUED: Color = GOLD;
/// The stone round a skill whose target is what refuses it
const REACHING: Color = Color::srgb_u8(0xdd, 0x94, 0x40);
/// What a picture whose key does nothing is drawn through, and what stands
/// over it: between them its colours go to a dark grey
pub const GREYED: (Color, Color) = (Color::srgb(0.45, 0.45, 0.45), Color::srgba(0.27, 0.27, 0.26, 0.5));

/// A slot round a picture `side` across under `parent`: `icon` in it
/// (`SlotIcon`) where it holds a skill, its stone round that (`SlotEdge`),
/// and the cap of `keybind` (`SlotKeybind`) half off its corner. A slot
/// `named` is the key's own, where help shows what the key does; one not is a
/// picture of a slot, as a panel shows the bar. Returns the slot.
pub fn slot_frame<'a>(parent: &'a mut ChildSpawnerCommands, keybind: crate::systems::keycap::Cap, icon: Option<Handle<Image>>, side: f32, named: bool) -> EntityCommands<'a> {
    let (whole, inset) = framed(side);
    let within = Node { position_type: PositionType::Absolute, top: Val::Px(inset), left: Val::Px(inset), width: Val::Px(side), height: Val::Px(side), ..default() };
    let mut slot = parent.spawn(Node { width: Val::Px(whole), height: Val::Px(whole), flex_shrink: 0., ..default() });
    slot.with_children(|parent| {
        let edge = if icon.is_some() { Edge::Plain } else { Edge::Empty };
        if let Some(icon) = icon {
            parent.spawn((ImageNode::new(icon), within.clone(), SlotIcon));
            parent.spawn((within, BackgroundColor(Color::NONE), SlotVeil));
        }
        parent.spawn((Node { position_type: PositionType::Absolute, width: Val::Percent(100.), height: Val::Percent(100.), ..default() }, Stone::Frame(edge), SlotEdge));
        let mut cap = crate::systems::keycap::corner_keycap(parent, keybind);
        cap.insert(SlotKeybind);
        if !named {
            cap.remove::<crate::systems::keycap::Names>();
        }
    });
    slot
}

fn spawn_slot(parent: &mut ChildSpawnerCommands, keybind: crate::systems::keycap::Cap, ability: Option<AbilityType>, icon: Option<Handle<Image>>) {
    let (_, inset) = framed(PICTURE_PX);
    slot_frame(parent, keybind, icon, PICTURE_PX, true).insert(AbilitySlot { ability }).with_children(|parent| {
        parent.spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(inset),
                left: Val::Px(inset),
                width: Val::Px(PICTURE_PX),
                height: Val::Px(0.),
                ..default()
            },
            BackgroundColor(INK.with_alpha(0.78)),
            CooldownOverlay,
        ));
    });
}

/// What the client holds of an actor that the gate asks of.
#[derive(QueryData)]
pub struct Stands {
    loc: &'static Loc,
    heading: Option<&'static Heading>,
    status: Option<&'static Status>,
    activating: Option<&'static Activating>,
    recharges: Option<&'static Recharges>,
    endurance: Option<&'static Endurance>,
    health: Option<&'static Health>,
    queued: Option<&'static Queued>,
    loadout: Option<&'static Loadout>,
    reach: Option<&'static AttackRange>,
    target: Option<&'static Target>,
    attrs: Option<&'static ActorAttributes>,
    position: Option<&'static common_bevy::components::position::Position>,
    typ: Option<&'static common_bevy::components::entity_type::EntityType>,
    air: Option<&'static common_bevy::components::AirTime>,
    /// The client's own character, who picks its targets here; another
    /// actor viewed has targets only the server knows
    controlled: Has<Actor>,
}

impl StandsItem<'_, '_> {
    /// The target a press would name (`input::update_keybits`)
    fn targets(&self) -> Option<Entity> {
        self.target.and_then(|target| target.entity)
    }

    /// Whether it is held up by the water where the client has it
    fn swims(&self, map: &common_bevy::resources::map::Map) -> bool {
        let draft = common_bevy::components::entity_type::actor::ActorIdentity::draft_of(self.typ, self.status);
        self.position.is_some_and(|&position| common_bevy::systems::movement::swimming(position, draft, map))
    }

    /// The gate's answer for `ability` at `now` on the game clock, as far
    /// as the client can give it (`gate::admits`), with its target standing
    /// at `target`, and `swimming` or not. A pool the client holds none of
    /// is never short, and health it holds none of pays for nothing; an
    /// actor viewed and not controlled is taken to have its target in
    /// reach. Near enough the end of an activation it is not busy: the
    /// server takes a skill asked for then behind the one under way
    /// (`ActorAttributes::queue_window`), and the skill under way asked
    /// for again is abandoned.
    fn asks(&self, tuning: &Tuning, ability: AbilityType, now: Moment, target: Option<&Loc>, swimming: bool) -> Result<(), AbilityFailReason> {
        let status = self.status.copied().unwrap_or_default();
        let attrs = self.attrs.copied().unwrap_or_default();
        let health = self.health.map_or(0.0, |health| health.state);
        let standing = Standing {
            held: status.is_held(),
            swimming,
            gliding: self.air.is_some_and(|air| air.step == common_bevy::components::Air::Gliding),
            pinned: status.is_pinned(),
            activating: self.activating.and_then(|activating| activating.0).is_some_and(|activation| {
                activation.ability != ability && now.until(activation.ends()).as_secs_f32() > attrs.queue_window(tuning)
            }),
            carried: self.loadout.is_none_or(|bar| bar.carries(ability, tuning, &attrs)),
            recharged: self.recharges.is_none_or(|recharges| recharges.is_ready(ability, now)),
            endurance: self.endurance.map_or(f32::INFINITY, |endurance| attrs.funds(tuning, endurance.state, health)),
        };
        let foe = if self.controlled {
            target.map(|target| (self.loc.distance(target), targeting::faces(self.heading, self.loc, target)))
        } else {
            Some((0, true))
        };
        admits(tuning, ability, &standing, self.reach.copied().unwrap_or_default().0, foe)
    }
}

/// The gate as the client asks it: the shared check, on the game clock,
/// of what the client holds.
#[derive(SystemParam)]
pub struct Gate<'w, 's> {
    tuning: Res<'w, Tuning>,
    server: Res<'w, crate::resources::Server>,
    time: Res<'w, Time>,
    map: Res<'w, common_bevy::resources::map::Map>,
    lain: Query<'w, 's, common_bevy::systems::bodies::Lain>,
}

impl Gate<'_, '_> {
    /// Now, on the game clock recharges are stamped in
    fn now(&self) -> Moment {
        self.server.now(self.time.elapsed().as_millis())
    }

    /// The gate's answer for `ability` used by the actor that `stands` now
    fn asks(&self, stands: &StandsItem<'_, '_>, ability: AbilityType) -> Result<(), AbilityFailReason> {
        let target = stands.targets().and_then(|target| self.lain.get(target).ok()).map(|body| body.nearest(*stands.loc));
        stands.asks(&self.tuning, ability, self.now(), target.as_ref(), stands.swims(&self.map))
    }
}

/// How long a slot flashes after a press the gate would refuse
const REFUSED_FLASH: f32 = 0.25;
/// The least time between two reason words, so a key drummed raises one
const WORD_GAP: f32 = 0.5;
const FLASHED: Color = CREAM;

/// When a press on a slot was last refused, on the client's clock, while
/// its flash lasts
#[derive(Component)]
pub struct Refused(Moment);

/// The player's presses on the bar, asked of the gate before the server
/// answers: what a press would be refused for, and the showing of it.
#[derive(SystemParam)]
pub struct Presses<'w, 's> {
    gate: Gate<'w, 's>,
    player: Query<'w, 's, (Stands, &'static Transform), With<Actor>>,
    slots: Query<'w, 's, (Entity, &'static AbilitySlot)>,
    commands: Commands<'w, 's>,
    said: Local<'s, Option<Moment>>,
}

impl Presses<'_, '_> {
    /// Now, on the game clock a press is stamped in
    pub fn now(&self) -> Moment {
        self.gate.now()
    }

    /// Why the gate would refuse the player's `ability` now, None where it
    /// would not
    pub fn refusal(&self, ability: AbilityType) -> Option<AbilityFailReason> {
        let (stands, _) = self.player.single().ok()?;
        self.gate.asks(&stands, ability).err()
    }

    /// Shows a press on `ability` refused for `reason`: its slot flashes,
    /// and the reason's word rises over the player as the refusal sounds.
    pub fn refuse(&mut self, ability: AbilityType, reason: AbilityFailReason) {
        let now = Moment::ZERO + self.gate.time.elapsed();
        for (slot, held) in &self.slots {
            if held.ability == Some(ability) {
                self.commands.entity(slot).try_insert(Refused(now));
            }
        }
        if self.said.is_some_and(|said| now.since(said).as_secs_f32() < WORD_GAP) {
            return;
        }
        *self.said = Some(now);
        self.commands.write_message(crate::plugins::sfx::Play::refused());
        if let Ok((_, body)) = self.player.single() {
            struck::float(&mut self.commands, skill_text::word(reason), struck::REFUSED, struck::RISEN, body, now);
        }
    }
}

/// What a slot shows of its skill: the gate's own answer, ready or why not
#[derive(Clone, Copy, Debug, PartialEq)]
struct AbilityState(Result<(), AbilityFailReason>);

/// The three ways a slot is drawn
#[derive(Debug, PartialEq)]
enum Look {
    Lit,
    /// Nothing its holder does by moving or turning changes it: held,
    /// busy, pinned, recharging, too dear, more than it carries
    Greyed,
    /// Its target is what refuses it: none, too far, or outside the arc
    Reaching,
}

impl AbilityState {
    fn look(&self) -> Look {
        match self.0 {
            Ok(()) => Look::Lit,
            Err(AbilityFailReason::NoTargets | AbilityFailReason::OutOfRange | AbilityFailReason::NotFacing) => Look::Reaching,
            Err(_) => Look::Greyed,
        }
    }

    fn edge(&self) -> Edge {
        match self.look() {
            Look::Lit | Look::Greyed => Edge::Plain,
            Look::Reaching => Edge::Of(REACHING),
        }
    }

    /// What its picture is drawn through, and what stands over it
    fn tint(&self) -> (Color, Color) {
        match self.look() {
            Look::Lit => (Color::WHITE, Color::NONE),
            Look::Greyed => GREYED,
            Look::Reaching => (Color::srgb(0.6, 0.6, 0.6), Color::NONE),
        }
    }
}

/// The share of `ability`'s recharge still to run at `now`, 0 once ready
fn recharge_left(recharges: &Recharges, ability: AbilityType, now: Moment) -> f32 {
    recharges.of(ability)
        .filter(|recharge| !recharge.length.is_zero())
        .map_or(0.0, |recharge| (recharge.left(now).as_secs_f32() / recharge.length.as_secs_f32()).clamp(0.0, 1.0))
}

/// Keeps what the server says an actor has queued on that actor.
pub fn do_queued(mut commands: Commands, mut reader: MessageReader<Do>) {
    for message in reader.read() {
        let GameEvent::Queued { ent, ability } = message.event else { continue };
        let Ok(mut actor) = commands.get_entity(ent) else { continue };
        match ability {
            Some(ability) => actor.try_insert(Queued(ability)),
            None => actor.try_remove::<Queued>(),
        };
    }
}

/// Shows each slot's skill as the gate would answer the viewed actor for
/// it now: lit where it would be used; lit from the bottom as its recharge
/// runs; greyed while its holder is held or busy, while it recharges,
/// costs more endurance than its holder may spend, is past what its
/// Repertoire carries, or is a move and its holder pinned; its stone orange
/// and it dim while its target is none, out of reach or outside the arc. The
/// slot of the skill queued is of a stone of its own, and the stone of one
/// whose press was refused flashes.
pub fn update(
    mut commands: Commands,
    gate: Gate,
    slot_query: Query<(Entity, &AbilitySlot, &Children, Option<&Refused>)>,
    mut edges: Query<&mut Stone, With<SlotEdge>>,
    mut overlay_query: Query<&mut Node, With<CooldownOverlay>>,
    mut icon_query: Query<&mut ImageNode, With<SlotIcon>>,
    mut veils: Query<&mut BackgroundColor, With<SlotVeil>>,
    viewed: Query<Stands, With<crate::components::Viewed>>,
) {
    let Ok(stands) = viewed.single() else {
        return;
    };
    let now = gate.now();
    let clock = Moment::ZERO + gate.time.elapsed();

    for (ent, slot, children, refused) in &slot_query {
        let (state, left) = match slot.ability {
            None => (None, 0.0),
            Some(ability) => (
                Some(AbilityState(gate.asks(&stands, ability))),
                stands.recharges.map_or(0.0, |recharges| recharge_left(recharges, ability, now)),
            ),
        };
        let flashing = refused.is_some_and(|refused| clock.since(refused.0).as_secs_f32() < REFUSED_FLASH);
        if refused.is_some() && !flashing {
            commands.entity(ent).remove::<Refused>();
        }
        let queued = slot.ability.is_some() && slot.ability == stands.queued.map(|queued| queued.0);
        let edge = if flashing {
            Edge::Of(FLASHED)
        } else if queued {
            Edge::Of(QUEUED)
        } else {
            state.as_ref().map_or(Edge::Empty, AbilityState::edge)
        };
        let (tint, veil) = state.as_ref().map_or((Color::WHITE, Color::NONE), AbilityState::tint);
        for child in children.iter() {
            if let Ok(mut stone) = edges.get_mut(child) {
                stone.set_if_neq(Stone::Frame(edge));
            }
            if let Ok(mut over) = veils.get_mut(child) {
                over.set_if_neq(BackgroundColor(veil));
            }
            if let Ok(mut node) = overlay_query.get_mut(child) {
                let height = Val::Px(left * PICTURE_PX);
                if node.height != height {
                    node.height = height;
                }
            }
            if let Ok(mut icon) = icon_query.get_mut(child) {
                if icon.color != tint {
                    icon.color = tint;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use common_bevy::components::activation::{Activation, Recharge};

    /// The tile ahead of an actor at the origin heading north, the one
    /// behind it, and one ahead beyond any reach
    const AHEAD: (i32, i32) = (0, -1);
    const BEHIND: (i32, i32) = (0, 1);
    const FAR: (i32, i32) = (0, -9);

    /// What a slot holding `ability` shows for the client's own character
    /// standing free at the origin, heading north, after `change`, with
    /// its target at `target`
    fn shown(ability: AbilityType, target: Option<(i32, i32)>, change: impl FnOnce(&mut EntityWorldMut)) -> AbilityState {
        let mut world = World::new();
        let mut actor = world.spawn((
            Loc::from_qrz(0, 0, 0), Heading::NORTH, Status::default(), Activating(None), Recharges::default(),
            Endurance::full(1_000.0), Actor,
        ));
        change(&mut actor);
        let ent = actor.id();
        let target = target.map(|(q, r)| Loc::from_qrz(q, r, 0));
        let mut query = world.query::<Stands>();
        let stands = query.get(&world, ent).unwrap();
        AbilityState(stands.asks(&Tuning::DEFAULT, ability, Moment::from_millis(1_000), target.as_ref(), false))
    }

    fn refused(reason: AbilityFailReason) -> AbilityState {
        AbilityState(Err(reason))
    }

    #[test]
    fn a_slot_shows_the_gates_own_answer_for_each_reason() {
        let strike = AbilityType::Frenzy;
        assert_eq!(shown(strike, Some(AHEAD), |_| {}), AbilityState(Ok(())));
        assert_eq!(shown(strike, Some(AHEAD), |actor| { actor.get_mut::<Status>().unwrap().hold(1.0); }), refused(AbilityFailReason::Held));
        let busy = Activating(Some(Activation { ability: AbilityType::Overpower, target: None, began: Moment::ZERO, length: Duration::from_secs(2) }));
        assert_eq!(shown(strike, Some(AHEAD), |actor| { actor.insert(busy); }), refused(AbilityFailReason::Activating));
        let recharging = |actor: &mut EntityWorldMut| {
            actor.get_mut::<Recharges>().unwrap().start(strike, Recharge { began: Moment::ZERO, length: Duration::from_secs(5) });
        };
        assert_eq!(shown(strike, Some(AHEAD), recharging), refused(AbilityFailReason::Recharging));
        assert_eq!(shown(strike, Some(AHEAD), |actor| { actor.insert(Endurance { state: 0.0, max: 100.0 }); }), refused(AbilityFailReason::NoEndurance));
        assert_eq!(shown(AbilityType::Leap, Some(AHEAD), |actor| { actor.get_mut::<Status>().unwrap().pin(1.0); }), refused(AbilityFailReason::Pinned));
        // A bar full before the key it stands on
        let past = Loadout::DEFAULT.cleared(0).placed(AbilityType::Lunge, 0).placed(strike, 7);
        assert_eq!(shown(strike, Some(AHEAD), |actor| { actor.insert(past); }), refused(AbilityFailReason::TooHeavy));
        assert_eq!(shown(strike, None, |_| {}), refused(AbilityFailReason::NoTargets));
        assert_eq!(shown(strike, Some(FAR), |_| {}), refused(AbilityFailReason::OutOfRange));
        assert_eq!(shown(strike, Some(BEHIND), |_| {}), refused(AbilityFailReason::NotFacing));
        assert_eq!(shown(strike, Some(FAR), recharging), refused(AbilityFailReason::Recharging), "its recharge before its range");
    }

    #[test]
    fn a_stance_stays_lit_mid_activation() {
        let busy = Activating(Some(Activation { ability: AbilityType::Overpower, target: None, began: Moment::ZERO, length: Duration::from_secs(2) }));
        assert_eq!(shown(AbilityType::Brace, None, |actor| { actor.insert(busy); }).look(), Look::Lit);
    }

    #[test]
    fn a_skill_is_shown_busy_until_the_one_under_way_is_near_enough_its_end_to_queue_behind() {
        let tuning = Tuning::DEFAULT;
        let ending = |left: f32| Activating(Some(Activation { ability: AbilityType::Overpower, target: None, began: Moment::ZERO, length: Duration::from_secs_f32(1.0 + left) }));
        assert_eq!(shown(AbilityType::Frenzy, Some(AHEAD), |actor| { actor.insert(ending(tuning.queue_window + 1.0)); }), refused(AbilityFailReason::Activating));
        assert_eq!(shown(AbilityType::Frenzy, Some(AHEAD), |actor| { actor.insert(ending(tuning.queue_window * 0.5)); }), AbilityState(Ok(())));
        assert_eq!(shown(AbilityType::Overpower, Some(AHEAD), |actor| { actor.insert(ending(tuning.queue_window + 1.0)); }), AbilityState(Ok(())), "the skill under way may be abandoned");
    }

    #[test]
    fn health_pays_past_an_empty_pool_for_one_that_exerts_and_no_other() {
        use common_bevy::components::Attribute;
        let exerts = ActorAttributes::in_one(Attribute::Vitality, ActorAttributes::STEPS as i8);
        let spent = (Endurance { state: 0.0, max: 100.0 }, Health { state: 1_000.0, max: 1_000.0 });
        assert_eq!(shown(AbilityType::Frenzy, Some(AHEAD), |actor| { actor.insert((spent, exerts)); }), AbilityState(Ok(())));
        assert_eq!(shown(AbilityType::Frenzy, Some(AHEAD), |actor| { actor.insert(spent); }), refused(AbilityFailReason::NoEndurance));
    }

    #[test]
    fn an_actor_viewed_and_not_controlled_is_never_shown_out_of_reach() {
        assert_eq!(shown(AbilityType::Frenzy, None, |actor| { actor.remove::<Actor>(); }), AbilityState(Ok(())));
    }

    #[test]
    fn every_refusal_is_drawn_apart_from_ready_and_not_facing_as_out_of_range() {
        let reasons = [
            AbilityFailReason::NoTargets, AbilityFailReason::Held, AbilityFailReason::Activating, AbilityFailReason::Recharging,
            AbilityFailReason::NoEndurance, AbilityFailReason::OutOfRange, AbilityFailReason::NotFacing, AbilityFailReason::NotHeld,
            AbilityFailReason::TooHeavy, AbilityFailReason::Pinned, AbilityFailReason::NoRoom,
        ];
        let ready = AbilityState(Ok(()));
        for reason in reasons {
            let state = refused(reason);
            assert!(state.tint() != ready.tint(), "{reason:?} shows in its picture");
            assert_eq!(state.edge() != ready.edge(), state.look() == Look::Reaching, "{reason:?} is its target's fault, and its stone's another, or it is not");
        }
        assert_eq!(refused(AbilityFailReason::NotFacing).look(), refused(AbilityFailReason::OutOfRange).look());
        assert_eq!(refused(AbilityFailReason::Held).look(), refused(AbilityFailReason::Recharging).look());
    }

    #[test]
    fn a_recharge_runs_down_for_its_own_skill_alone() {
        let at = Moment::from_millis;
        let mut recharges = Recharges::default();
        recharges.start(AbilityType::Frenzy, Recharge { began: at(1_000), length: Duration::from_secs(4) });
        let left = |ms| recharge_left(&recharges, AbilityType::Frenzy, at(ms));
        assert_eq!(left(1_000), 1.0);
        assert!(left(2_000) > left(3_000), "it runs down");
        assert_eq!(left(5_000), 0.0);
        assert_eq!(left(9_000), 0.0, "and stays run");
        assert_eq!(recharge_left(&recharges, AbilityType::Overpower, at(2_000)), 0.0, "no other skill with it");
    }
}

#[cfg(test)]
mod loadout_tests {
    use super::*;
    use common_bevy::{components::entity_type::actor::*, archetype::EnemyArchetype};

    fn npc(npc: EnemyArchetype) -> EntityType {
        EntityType::Actor(ActorImpl::new(Origin::Evolved, Approach::Direct, Resilience::Vital, ActorIdentity::Npc(npc)))
    }

    #[test]
    fn a_player_shows_each_key_as_its_own_bar_holds_it() {
        let player = EntityType::Actor(ActorImpl::new(Origin::Evolved, Approach::Direct, Resilience::Vital, ActorIdentity::Player(common_bevy::components::look::People::default())));
        assert_eq!(loadout(&player, None), Loadout::DEFAULT.0);
        let held = Loadout::DEFAULT.placed(AbilityType::Lurk, 0).cleared(1);
        assert_eq!(loadout(&player, Some(&held)), held.0);
        assert_eq!(loadout(&player, Some(&held))[1], None, "a key emptied stands empty");
    }

    #[test]
    fn a_creature_shows_its_cycle_in_order() {
        for archetype in EnemyArchetype::ALL {
            let shown: Vec<AbilityType> = loadout(&npc(archetype), None).into_iter().flatten().collect();
            assert_eq!(shown, archetype.profile().cycle, "{archetype:?}");
        }
    }
}

#[cfg(test)]
mod icon_tests {
    use super::*;

    /// A skill without its icon shows an empty slot; icongen draws one for
    /// every skill, any of which a player may put on its bar.
    #[test]
    fn every_skill_on_a_bar_has_its_icon() {
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        for ability in Loadout::pool() {
            let path = assets.join(icon_path(ability));
            assert!(path.exists(), "{ability:?} has no icon at {}", path.display());
        }
    }

    #[test]
    fn an_icon_is_named_in_kebab_case() {
        assert_eq!(icon_path(AbilityType::PerfectStride), "icons/skills/perfect-stride.png");
        assert_eq!(icon_path(AbilityType::Leap), "icons/skills/leap.png");
        assert_eq!(icon_path(AbilityType::SharpenedBlades), "icons/skills/sharpened-blades.png");
    }

    #[test]
    fn no_two_skills_share_an_icon() {
        let paths: std::collections::HashSet<String> = AbilityType::ALL.into_iter().map(icon_path).collect();
        assert_eq!(paths.len(), AbilityType::ALL.len());
    }
}
