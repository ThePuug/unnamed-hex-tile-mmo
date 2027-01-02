use bevy::prelude::*;
use common::network::Channel;
use qrz::*;

use common_bevy::{
    components::{ *,
        behaviour::*,
        entity_type::{ *,
            actor::*,
        },
        equipment::{Equipment, Inventory},
        keybits::*,
        look::Look,
        name::CharacterName,
        resources::*,
    },
    message::{ Event, * },
    moment::Moment,
    plugins::nntree::*,
    resources::*,
    systems::combat::resources::Fighter,
};
use crate::*;


use crate::network::{ServerNet, NetServerEvent};
use crate::systems::characters::{Admins, Character, Characters, Kept};
use crate::systems::economy::{Cause, Holder, Moved, Thing};
use combat::RunTime;
use common_bevy::tuning::Tuning;

/// A connected client entering the world or leaving it. Connection is not
/// presence: a client connects to its character select, enters when it
/// asks to play, and may leave and enter again on the one connection. A
/// disconnect leaves the world too.
///
/// A client in the world may instead view an actor: its lobby entry is
/// then that actor, which streams the world to it and sends it what an
/// owner sees, while nothing it sends controls it. Its character left the
/// world to view, and leaving the view leaves the actor as it was. An
/// actor is one client's at most: a player's character is no one else's
/// to view, nor an actor another client is viewing.
#[derive(Event, Debug)]
pub enum Presence {
    Enter { client_id: ::renet::ClientId },
    /// The client's world has loaded, and its character steps into play.
    Arrive { client_id: ::renet::ClientId },
    Leave { client_id: ::renet::ClientId },
    View { client_id: ::renet::ClientId, ent: Entity },
    /// The player plays from elsewhere, another client or another server:
    /// its character leaves the world, and its client here is let go.
    Elsewhere { identity: common::network::Identity },
}

/// A character whose client is still loading the world: it is spawned,
/// so the world streams to its client, and stands in no one's reach or
/// sight, since it is not in the `NNTree` everything finds a body by.
/// Its client's `Event::Arrive` puts it there, or the first thing it does;
/// an admin's teleport is not its doing, so a recorder looks round the
/// world with one no creature knows of.
#[derive(Component)]
pub struct Arriving;

/// The haven's ground, read on a thread of its own, the clients who
/// asked to enter before their character was recalled, and the looks
/// clients gave a character not yet set on it. Ground no one has
/// read yet takes the world's generator as long as routing its
/// continent's rivers, and the server answers no client until it is
/// read: the frames run meanwhile, so the console still hears it.
#[derive(Resource)]
pub struct Admission {
    ground: Option<std::thread::JoinHandle<Qrz>>,
    waiting: Vec<::renet::ClientId>,
    looks: std::collections::HashMap<::renet::ClientId, (Look, Option<CharacterName>)>,
}

impl Admission {
    /// Starts reading the ground at `haven` from `registry`.
    pub fn reading(haven: Qrz, registry: crate::resources::islands::Islands) -> Self {
        let ground = std::thread::spawn(move || Qrz { z: registry.elevation_at(haven.q, haven.r) + 1, ..haven });
        Self { ground: Some(ground), waiting: Vec::new(), looks: default() }
    }
}

/// Stands the spawn point on the haven's ground once it is read and opens
/// the server to clients, and from then on has every waiting client ask
/// to enter again each frame.
pub fn admit(mut admission: ResMut<Admission>, mut conn: ResMut<ServerNet>, mut commands: Commands) {
    if admission.ground.as_ref().is_some_and(|ground| !ground.is_finished()) {
        return;
    }
    if let Some(ground) = admission.ground.take() {
        let spawn = ground.join().expect("the haven's ground read");
        info!("the haven's ground is read: players enter at {spawn:?}");
        commands.insert_resource(common_bevy::components::resources::SpawnPoint(spawn));
        conn.open();
    }
    // Each asks again, and waits again where its character is not yet recalled
    for client_id in admission.waiting.drain(..) {
        commands.trigger(Presence::Enter { client_id });
    }
}

/// The first character of the player `identity`, standing at `at`, at the level
/// `settings` have one begin at, what it is made holding in the ledger.
fn first(identity: common::network::Identity, at: Qrz, settings: &common_bevy::settings::Settings, mut moved: impl FnMut(Moved)) -> Kept {
    let fresh = Kept::fresh(at, settings.get(common_bevy::settings::Setting::FirstLevel) as u32);
    for &item in &fresh.inventory.items {
        moved(Moved { what: Thing::Piece(item), count: 1, from: Holder::World, to: Holder::Character(identity), cause: Cause::Outfit });
    }
    fresh
}

/// Sets each look a client gave on its character once that is recalled,
/// making the character of a player who has none, and has the client told
/// ([`show_characters`]). One whose character is in the world by then
/// keeps the look it entered with. A name given with it is the character's
/// first where it has none; where that is another's, the client is told so
/// and nothing is set.
pub fn set_looks(
    mut conn: ResMut<ServerNet>,
    lobby: Res<Lobby>,
    spawn_point: Option<Res<SpawnPoint>>,
    playing: Query<&Character>,
    mut admission: ResMut<Admission>,
    mut known: ResMut<Characters>,
    mut shown: ResMut<Shown>,
    settings: Res<common_bevy::settings::Settings>,
    mut moved: MessageWriter<Moved>,
) {
    let Some(spawn_point) = spawn_point else { return };
    admission.looks.retain(|&client_id, (look, name)| {
        let Some(identity) = conn.identity(client_id).filter(|_| !lobby.contains_left(&client_id)) else { return false };
        if playing.iter().any(|playing| playing.0 == identity) {
            return false;
        }
        if !known.knows(identity) {
            return true;
        }
        if let Some(name) = *name {
            match known.call(identity, name) {
                None => return true,
                Some(true) => {}
                Some(false) => {
                    conn.send(client_id, Channel::Ordered, &Do { event: Event::NameTaken { name } });
                    return false;
                }
            }
        }
        known.set_look(identity, *look, || first(identity, spawn_point.0, &settings, |entry| { moved.write(entry); }));
        shown.0.remove(&client_id);
        false
    });
}

/// The clients told what their character wears since they were last in
/// the world, or gave it a look.
#[derive(Resource, Default)]
pub struct Shown(std::collections::HashSet<::renet::ClientId>);

/// Tells each client out of the world what its character wears and how it
/// looks, once its character is recalled, each time it leaves the world
/// and each time its look is set.
pub fn show_characters(mut conn: ResMut<ServerNet>, lobby: Res<Lobby>, mut known: ResMut<Characters>, mut shown: ResMut<Shown>) {
    let out: Vec<_> = conn.clients_id().into_iter().filter(|client_id| !lobby.contains_left(client_id)).collect();
    shown.0.retain(|client_id| out.contains(client_id));
    for client_id in out {
        if shown.0.contains(&client_id) {
            continue;
        }
        let Some(identity) = conn.identity(client_id) else { continue };
        if !known.knows(identity) {
            continue;
        }
        let kept = known.as_left(identity);
        let equipment = kept.map(|kept| kept.equipment).unwrap_or_default();
        conn.send(client_id, Channel::Ordered, &Do { event: Event::Wearing { equipment, look: kept.and_then(|kept| kept.look), name: known.name(identity) }});
        shown.0.insert(client_id);
    }
}

pub fn do_manage_connections(
    trigger: On<NetServerEvent>,
    mut commands: Commands,
) {
    match trigger.event() {
        NetServerEvent::ClientConnected { client_id } => {
            info!("Client {} connected", client_id);
        }
        NetServerEvent::ClientDisconnected { client_id, reason } => {
            info!("Client {} disconnected: {:?}", client_id, reason);
            commands.trigger(Presence::Leave { client_id: *client_id });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn do_presence(
    trigger: On<Presence>,
    tuning: Res<Tuning>,
    mut commands: Commands,
    mut conn: ResMut<ServerNet>,
    mut lobby: ResMut<Lobby>,
    mut buffers: ResMut<InputQueues>,
    mut guards: ResMut<crate::systems::input::InputGuards>,
    mut loaded: ResMut<crate::systems::aoi::Loaded>,
    mut writer: MessageWriter<Do>,
    time: Res<Time>,
    (runtime, settings, arriving, islands, real, map): (Res<RunTime>, Res<common_bevy::settings::Settings>, Query<(), With<Arriving>>, Res<crate::resources::islands::Islands>, Res<Time<Real>>, Res<common_bevy::resources::map::Map>),
    spawn_point: Option<Res<common_bevy::components::resources::SpawnPoint>>,
    mut admission: ResMut<Admission>,
    characters: Query<(), With<PlayerControlled>>,
    (actors, synced): (Query<(&EntityType, &Loc, Option<&ActorAttributes>), Without<RespawnTimer>>, Query<crate::systems::world::Synced>),
    (mut known, admins): (ResMut<Characters>, Res<Admins>),
    playing: Query<Playing>,
) {
    match trigger.event() {
        Presence::Enter { client_id } => {
            let client_id = *client_id;
                if lobby.contains_left(&client_id) {
                    return;
                }
                let Some(identity) = conn.identity(client_id) else {
                    warn!("Client {} names no player and cannot enter", client_id);
                    return;
                };
                // The look it gave is set on its character first
                let looking = admission.looks.contains_key(&client_id);
                let mut wait = || {
                    if !admission.waiting.contains(&client_id) {
                        admission.waiting.push(client_id);
                    }
                };
                // A player in the world from another connection leaves it
                // there, and enters here as it left
                if playing.iter().any(|playing| playing.0 .0 == identity) {
                    commands.trigger(Presence::Elsewhere { identity });
                    return wait();
                }
                let (Some(spawn_point), true) = (spawn_point, known.knows(identity) && !looking) else { return wait() };
                info!("Player {} entered the world", client_id);
                let Kept { look, equipment, inventory: bag, attrs, experience, loadout, second, mut mounts, at: qrz, heading, home, lives } = known.as_left(identity).cloned().unwrap_or_else(|| {
                    first(identity, spawn_point.0, &settings, |entry| { commands.write_message(entry); })
                });
                // An admin's has every mount. Unbuilt: how a player unlocks one
                if admins.has(identity) {
                    mounts.0.extend(common::mount::Kind::ALL.into_iter().filter(|kind| !mounts.0.contains(kind)).collect::<Vec<_>>());
                }
                // One entering with none chosen is given one, the same
                // each time until its player chooses
                let look = look.unwrap_or_else(|| Look::drawn(identity.name().bytes().fold(0, |seed: u64, byte| seed.wrapping_mul(31).wrapping_add(byte as u64))));
                let name = known.name(identity);
                let typ = EntityType::Actor(ActorImpl::new(
                    Origin::Evolved,
                    Approach::Direct,
                    Resilience::Vital,
                    ActorIdentity::Player(look.people)));
                let loc = Loc::new(qrz);
                let attrs = attrs.geared(&tuning, Some(&equipment));
                let fighter = Fighter::new(&tuning, attrs, Moment::ZERO + time.elapsed());
                let (health, endurance, combat_state) = (fighter.health, fighter.endurance, fighter.combat_state);

                let ent = commands.spawn((
                    typ,
                    loc,
                    fighter,
                    (PlayerControlled, common_bevy::components::behaviour::Side::PLAYERS),
                    crate::systems::actor::VisibleChunkCache::default(),
                    Arriving,
                )).id();
                commands.entity(ent).insert((
                    common_bevy::components::AttackRange::default(),
                    equipment,
                    bag.clone(),
                    (Character(identity), look, loadout, heading),
                    common_bevy::components::status::Status { second, ..default() },
                    mounts.clone(),
                    experience,
                ));
                if let Some(name) = name {
                    commands.entity(ent).insert(name);
                }
                if let Some(home) = home {
                    commands.entity(ent).insert(common_bevy::components::Home(home));
                }
                if let Some(lives) = lives {
                    commands.entity(ent).insert(common_bevy::components::Lives(lives));
                }

                guards.enter(ent, identity, Moment::ZERO + real.elapsed());
                // init input buffer for client
                buffers.extend_one((ent, InputQueue {
                    queue: [Queued::next(Event::Input { ent, key_bits: KeyBits::default(), dt: 0, seq: 1 })].into(), ..default() }));

                // init client
                let dt = runtime.now(&time);
                conn.send(client_id, Channel::Ordered, &Do { event: Event::Init { ent, dt, calendar: runtime.calendar, haven: spawn_point.0, seed: islands.seed() }});
                conn.send(client_id, Channel::Ordered, &Do { event: Event::Settings { settings: *settings }});

                // Send own Spawn + component states directly to connecting client
                // AOI will handle discovering nearby entities via Changed<Loc>
                use crate::systems::world::generate_actor_spawn_events;
                let spawn_events = generate_actor_spawn_events(
                    ent,
                    typ,
                    qrz,
                    None,
                    Some(&look),
                    name.as_ref(),
                    Some(attrs),
                    Some(&PlayerControlled),
                    Some(&common_bevy::components::behaviour::Side::PLAYERS),
                    Some(&heading),
                    Some(&health),
                    Some(&endurance),
                    // A guard is a creature's
                    None,
                    Some(&combat_state),
                    Some(&equipment),
                    None,
                    None,
                    None,
                );

                for event in spawn_events {
                    conn.send(client_id, Channel::Ordered, &event);
                }

                // The bag goes to its owner only, after Init so the client has its entity
                conn.send(client_id, Channel::Ordered, &Do { event: Event::Inventory { ent, bag }});
                conn.send(client_id, Channel::Ordered, &Do { event: Event::SetLoadout { ent, loadout }});
                conn.send(client_id, Channel::Ordered, &Do { event: Event::Mounts { ent, mounts }});
                conn.send(client_id, Channel::Ordered, &Do { event: Event::Experience { ent, experience, earned: 0 }});

                // Write Spawn to message bus so `do_stream` streams the ground round it
                writer.write(Do { event: Event::Spawn { ent, typ, qrz, attrs: Some(attrs) } });

                lobby.insert(client_id, ent);
            }
            Presence::Elsewhere { identity } => {
                let here = lobby.iter().find(|&(_, &ent)| playing.get(ent).is_ok_and(|playing| playing.0 .0 == *identity)).map(|(&client_id, _)| client_id);
                let Some(client_id) = here else { return };
                info!("The player of client {} plays from elsewhere", client_id);
                commands.trigger(Presence::Leave { client_id });
                conn.disconnect(client_id);
            }
            // Into the tree, and its place told anew, so those near it
            // and it are shown each other
            Presence::Arrive { client_id } => {
                let Some(&ent) = lobby.get_by_left(client_id).filter(|&&ent| arriving.contains(ent)) else { return };
                let Ok((_, &loc, _)) = actors.get(ent) else { return };
                commands.entity(ent).remove::<Arriving>().insert((NearestNeighbor::new(ent, loc), loc));
                info!("Player {} arrived in the world", client_id);
            }
            Presence::Leave { client_id } => {
                let client_id = *client_id;
                admission.waiting.retain(|&waiting| waiting != client_id);
                if let Some((_, ent)) = lobby.remove_by_left(&client_id) {
                    // What is queued for the character goes with it: the
                    // client drops it unread
                    conn.drop_queued(client_id);
                    info!("Player {} left the world", client_id);
                    remember(ent, &playing, spawn_point.as_deref(), &map, &mut known);
                    if let Ok((&Character(identity), ..)) = playing.get(ent) {
                        guards.leave(ent, identity, Moment::ZERO + real.elapsed());
                    }
                    loaded.left(ent);
                    release(ent, characters.contains(ent), &mut commands, &mut buffers);
                }
                // Answered whether or not it had entered: the client counts
                // on one for each it asks
                for channel in [Channel::Ordered, Channel::Stream] {
                    conn.send(client_id, channel, &Do { event: Event::Leave });
                }
            }
            Presence::View { client_id, ent: viewed } => {
                let (client_id, viewed) = (*client_id, *viewed);
                if characters.contains(viewed) || lobby.contains_right(&viewed) {
                    info!("Client {} may not view {}: a player's character, or viewed already", client_id, viewed);
                    return;
                }
                let Ok((&typ, &loc, attrs)) = actors.get(viewed) else { return };
                let Some((_, ent)) = lobby.remove_by_left(&client_id) else { return };
                info!("Client {} views {}", client_id, viewed);
                remember(ent, &playing, spawn_point.as_deref(), &map, &mut known);
                if let Ok((&Character(identity), ..)) = playing.get(ent) {
                    guards.leave(ent, identity, Moment::ZERO + real.elapsed());
                }
                // What the client holds it holds still, now for the actor it
                // views: AOI takes off its client what stands too far from there
                let held = loaded.holds(ent, viewed);
                loaded.hand_over(ent, viewed);
                release(ent, characters.contains(ent), &mut commands, &mut buffers);
                lobby.insert(client_id, viewed);
                // The client must know the actor to see as it
                if let (false, Ok(synced)) = (held, synced.get(viewed)) {
                    for event in synced.events(viewed) {
                        conn.send(client_id, Channel::Ordered, &event);
                    }
                }
                // On the stream too, in its place among the chunks: whatever of
                // the character's stream comes before it, the client lets go
                // of all that is not round the actor
                for channel in [Channel::Ordered, Channel::Stream] {
                    conn.send(client_id, channel, &Do { event: Event::View { ent: viewed, qrz: *loc }});
                }
                // Streaming starts from the actor as it does from a character
                // entering: `do_stream` sends the chunks round it,
                // and AOI from its `Loc` changing, so what stands round it comes too
                commands.entity(viewed).try_insert((crate::systems::actor::VisibleChunkCache::default(), loc));
                writer.write(Do { event: Event::Spawn { ent: viewed, typ, qrz: *loc, attrs: attrs.copied() } });
            }
        }
}


/// A character in the world, and everything of it that is kept as it
/// leaves.
type Playing = (
    &'static Character,
    &'static Look,
    &'static Equipment,
    &'static Inventory,
    &'static ActorAttributes,
    &'static common_bevy::components::loadout::Loadout,
    (&'static common_bevy::components::status::Status, &'static common_bevy::components::Mounts, &'static common_bevy::components::Experience),
    &'static Loc,
    &'static common_bevy::components::heading::Heading,
    Option<&'static common_bevy::components::Home>,
    Option<&'static common_bevy::components::Lives>,
    Has<RespawnTimer>,
);

/// Keeps `ent` as it stands, where it is a character, for when its player
/// next enters; one that lies dead, as it would have stood again.
fn remember(ent: Entity, playing: &Query<Playing>, spawn_point: Option<&SpawnPoint>, map: &common_bevy::resources::map::Map, known: &mut Characters) {
    let Ok((&Character(identity), look, equipment, inventory, attrs, loadout, (status, mounts, &experience), loc, heading, home, lives, dead)) = playing.get(ent) else { return };
    let at = spawn_point.filter(|_| dead).map_or(**loc, |spawn_point| common_bevy::systems::combat::resources::stands_again(spawn_point, home, Some(map)));
    let (home, lives) = (home.map(|home| home.0), lives.map(|lives| lives.0));
    known.leave(identity, Kept { look: Some(*look), equipment: *equipment, inventory: inventory.clone(), attrs: *attrs, experience, loadout: *loadout, second: status.second, mounts: mounts.clone(), at, heading: *heading, home, lives });
}

/// Takes `ent`, a lobby entry its client just left, out of the client's
/// hands: a character leaves the world, and AOI takes it off everyone who
/// saw it; a viewed actor stays as it was, only no longer streaming to the
/// client.
fn release(
    ent: Entity,
    character: bool,
    commands: &mut Commands,
    buffers: &mut InputQueues,
) {
    if !character {
        commands.entity(ent).try_remove::<(
            crate::systems::actor::VisibleChunkCache,
            crate::systems::clouds::Sent,
        )>();
        return;
    }
    buffers.remove(&ent);
    commands.entity(ent).despawn();
}

/// The `Try` in `bytes`, which a client sent and may be anything.
fn read(bytes: &[u8]) -> Result<Try, bincode::error::DecodeError> {
    bincode::serde::borrow_decode_from_slice(bytes, bincode::config::legacy()).map(|(asked, _)| asked)
}

/// Whether what `event` asks is done with the hands, which one that has
/// fallen does none of until it stands again.
fn by_hand(event: &Event) -> bool {
    matches!(
        event,
        Event::Gather { .. }
            | Event::Take { .. }
            | Event::Drop { .. }
            | Event::Build { .. }
            | Event::Raise { .. }
            | Event::Bridge { .. }
            | Event::Hail { .. }
            | Event::Plan { .. }
            | Event::Draw { .. }
            | Event::Load { .. }
            | Event::Store { .. }
            | Event::Send { .. }
            | Event::Wear { .. }
            | Event::Salvage { .. }
            | Event::Upgrade { .. }
            | Event::Mount { .. }
            | Event::Second { .. }
    )
}

/// Whether the player `identity` may ask for `event`: what changes the
/// world, or where its player stands in it, at a word is only an admin's
/// to ask.
fn may_ask(event: &Event, identity: Option<common::network::Identity>, admins: &Admins) -> bool {
    let by_admin = matches!(
        event,
        Event::ChangeCalendar { .. }
            | Event::Rollback { .. }
            | Event::SpawnParty { .. }
            | Event::SpawnOutfit { .. }
            | Event::Teleport { .. }
            | Event::View { .. }
    );
    !by_admin || identity.is_some_and(|identity| admins.has(identity))
}

/// Reads what each client asks for onto the message bus.
///
/// What a client asks of its character is asked for the character the
/// lobby holds for it, whatever entity the client named, and for nothing
/// while it views an actor instead. Only the events listed here are taken
/// from a client; every other is the server's own. An admin's are taken
/// from an admin alone ([`may_ask`]): a client built without the dev
/// console sends none, but nothing holds a client to how it was built.
pub fn write_try(
    mut commands: Commands,
    mut writer: MessageWriter<Try>,
    mut conn: ResMut<ServerNet>,
    lobby: Res<Lobby>,
    characters: Query<(), With<PlayerControlled>>,
    arriving: Query<(), With<Arriving>>,
    fallen: Query<(), With<RespawnTimer>>,
    time: Res<Time>,
    runtime: Res<RunTime>,
    admins: Res<Admins>,
    mut admission: ResMut<Admission>,
) {
    for client_id in conn.clients_id() {
        // What the client controls: its character, never an actor it views
        let character = lobby.get_by_left(&client_id).copied().filter(|&ent| characters.contains(ent));
        while let Some(serialized) = conn.receive_message(client_id, Channel::Ordered) {
            // Nothing past a message that does not read can be trusted to:
            // its sender is of another build, or no client at all
            let mut event = match read(&serialized) {
                Ok(Try { event }) => event,
                Err(e) => {
                    warn!("Client {client_id} sent a message that does not read, and is disconnected: {e}");
                    conn.disconnect(client_id);
                    break;
                }
            };
            if !may_ask(&event, conn.identity(client_id), &admins) {
                warn!("Client {client_id} is refused, its account marked no admin's: {event:?}");
                continue;
            }
            match event {
                Event::Ping { at } => {
                    let dt = runtime.now(&time);
                    let early = dt.until(at).as_millis() as i32 - at.until(dt).as_millis() as i32;
                    conn.send(client_id, Channel::Ordered, &Do { event: Event::Pong { dt, early }});
                }
                Event::Play => commands.trigger(Presence::Enter { client_id }),
                Event::Arrive => commands.trigger(Presence::Arrive { client_id }),
                Event::Leave => commands.trigger(Presence::Leave { client_id }),
                Event::SetLook { look, name } => {
                    admission.looks.insert(client_id, (look.fitted(), name));
                }
                Event::View { ent, .. } => commands.trigger(Presence::View { client_id, ent }),
                // An admin's party and outfit are placed about whichever actor
                // they name, and an admin's calendar is the world's
                Event::SpawnParty { .. } | Event::SpawnOutfit { .. } | Event::ChangeCalendar { .. } | Event::Rollback { .. } => {
                    writer.write(Try { event });
                }
                Event::Input { .. }
                | Event::Gather { .. }
                | Event::Take { .. }
                | Event::CloseLoot { .. }
                | Event::Drop { .. }
                | Event::Build { .. }
                | Event::Hail { .. }
                | Event::Plan { .. }
                | Event::Raise { .. }
                | Event::Bridge { .. }
                | Event::Sited { .. }
                | Event::Planning { .. }
                | Event::Draw { .. }
                | Event::Load { .. }
                | Event::Store { .. }
                | Event::Send { .. }
                | Event::UseAbility { .. }
                | Event::RespecAttributes { .. }
                | Event::SetLoadout { .. }
                | Event::Release { .. }
                | Event::Wear { .. }
                | Event::Salvage { .. }
                | Event::Upgrade { .. }
                | Event::Mount { .. }
                | Event::Second { .. }
                | Event::Say { .. }
                | Event::Teleport { .. } => {
                    let Some(character) = character.filter(|&ent| !(by_hand(&event) && fallen.contains(ent))) else { continue };
                    // Its client says it has loaded; one that acts has,
                    // whatever is said, or it would act unseen
                    let idle = match event {
                        Event::Input { key_bits, .. } => key_bits.same_input(&KeyBits::default()),
                        Event::Teleport { .. } => true,
                        _ => false,
                    };
                    if !idle && arriving.contains(character) {
                        commands.trigger(Presence::Arrive { client_id });
                    }
                    let Some(ent) = event.ent_mut() else { continue };
                    *ent = character;
                    writer.write(Try { event });
                }
                _ => {}
            }
        }
    }
}

/// Who a `Do` is sent to, and how: the clients concerned with the entity
/// it is about, or every client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    /// Every client that has the entity loaded and the one whose lobby
    /// entry it is, in order
    Seen(Entity),
    /// The client whose lobby entry the entity is, in order
    Owner(Entity),
    /// That client, in the stream's own order: a chunk, what changes on it
    /// and its eviction are laid on the client's map as they are sent, and
    /// one overtaking another would leave a hole or a stale cover there
    Streamed(Entity),
    /// Every client that simulates the entity, in order
    Moving(Entity),
    /// Every client, in order: what is the same for the whole world
    Everyone,
}

/// The route a `Do` takes, or none for an event that stays on the server.
/// A `Spawn` is sent where it is made, to the clients it is for.
fn route(event: &Event) -> Option<Route> {
    match event {
        Event::Incremental { ent, .. }
        | Event::Despawn { ent, .. }
        | Event::Activity { ent, .. }
        | Event::Respawn { ent, .. }
        | Event::Teleport { ent, .. }
        | Event::Displace { ent, .. }
        | Event::Activate { ent, .. }
        | Event::RespecAttributes { ent, .. }
        | Event::Say { ent, .. }
        | Event::Fell { ent, .. }
        | Event::Resolved { ent, .. } => Some(Route::Seen(*ent)),
        // Only its owner's bar shows a recharge
        Event::Recharge { ent, .. }
        | Event::Queued { ent, .. }
        | Event::Confirm { ent, .. }
        | Event::SetLoadout { ent, .. }
        | Event::Mounts { ent, .. }
        | Event::Experience { ent, .. }
        | Event::Inventory { ent, .. }
        | Event::Place { ent, .. }
        | Event::Home { ent, .. }
        | Event::Lives { ent, .. }
        | Event::Wants { ent, .. }
        | Event::Planned { ent, .. }
        | Event::Wagon { ent, .. }
        | Event::Stopped { ent, .. }
        | Event::Loaded { ent, .. }
        | Event::Stored { ent, .. }
        | Event::Charted { ent, .. }
        | Event::Sheltered { ent, .. }
        | Event::Sited { ent, .. }
        | Event::Layout { ent, .. }
        | Event::Loot { ent, .. } => Some(Route::Owner(*ent)),
        Event::ChunkData { ent, .. }
        | Event::EvictChunks { ent, .. }
        | Event::CoverChanged { ent, .. }
        | Event::Decked { ent, .. }
        | Event::Cloud { ent, .. } => Some(Route::Streamed(*ent)),
        Event::MovementIntent { ent, .. } => Some(Route::Moving(*ent)),
        Event::Calendar { .. } | Event::Settings { .. } => Some(Route::Everyone),
        _ => None,
    }
}

/// Sends every `Do` on the bus to the clients its route names, encoded
/// once. A `Despawn` takes the actor off each it is sent to: one that
/// stands again, a player respawned, is sent as any other coming near.
pub fn send_do(
    mut conn: ResMut<ServerNet>,
    mut reader: MessageReader<Do>,
    mut loaded: ResMut<crate::systems::aoi::Loaded>,
    lobby: Res<Lobby>,
    metrics: Res<crate::plugins::metrics::Metrics>,
    characters: Query<(), With<PlayerControlled>>,
) {
    let mut _t = None;
    for message in reader.read() {
        let Some(route) = route(&message.event) else { continue };
        _t.get_or_insert_with(|| metrics.time(&common::metrics::server::SEND_DO));
        let owner = |ent: Entity| lobby.get_by_right(&ent);
        let sent = match route {
            Route::Everyone => {
                let everyone = conn.clients_id();
                conn.send_each(everyone, Channel::Ordered, message)
            }
            Route::Owner(ent) => owner(ent).map_or(0, |client_id| conn.send(*client_id, Channel::Ordered, message)),
            Route::Streamed(ent) => owner(ent).map_or(0, |client_id| conn.send(*client_id, Channel::Stream, message)),
            Route::Seen(ent) => {
                // Its owner too: a client viewing the actor sees what befalls it
                let seeing = loaded.seers(ent).filter_map(|seer| lobby.get_by_right(&seer));
                conn.send_each(owner(ent).into_iter().chain(seeing).copied(), Channel::Ordered, message)
            }
            Route::Moving(ent) => {
                // A client viewing the actor simulates it as any other it sees;
                // a character's own client predicts it and wants none
                let viewer = owner(ent).filter(|_| !characters.contains(ent));
                let simulating = loaded.seers(ent).filter_map(|seer| lobby.get_by_right(&seer)).chain(viewer);
                conn.send_each(simulating.copied(), Channel::Ordered, message)
            }
        };
        // The terrain's share of what is sent
        match message.event {
            Event::ChunkData { .. } => metrics.record(&common::metrics::server::CHUNK_BYTES, sent as f64),
            Event::Despawn { ent, .. } => {
                loaded.gone(ent);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_only_its_owner_should_know_goes_to_its_owner_alone() {
        let ent = Entity::from_raw_u32(7).unwrap();
        assert_eq!(route(&Event::Loot { ent, cells: None }), Some(Route::Owner(ent)));
        let activation = activation::Activation { ability: AbilityType::Frenzy, target: None, began: Moment::ZERO, length: default() };
        assert_eq!(route(&Event::Activate { ent, activation }), Some(Route::Seen(ent)));
        assert_eq!(route(&Event::Resolved { ent, ability: AbilityType::Frenzy, target: None, damage: 0.0, outcome: Outcome::Missed, dot: false, critical: false }), Some(Route::Seen(ent)));
        assert_eq!(route(&Event::Recharge { ent, ability: AbilityType::Frenzy, began: Moment::ZERO, length: default() }), Some(Route::Owner(ent)));
        assert_eq!(route(&Event::UseAbility { ent, ability: AbilityType::Frenzy, target: None, at: Moment::ZERO }), None, "a skill is asked for, never told as asked");
        assert_eq!(route(&Event::Despawn { ent, died: true }), Some(Route::Seen(ent)));
        assert_eq!(route(&Event::Displace { ent, destination: Qrz::default(), duration_ms: 0, around: None }), Some(Route::Seen(ent)), "a player's own client draws its slide");
    }

    #[test]
    fn the_worlds_calendar_goes_to_everyone() {
        let calendar = common_bevy::systems::Calendar::running(1_000);
        assert_eq!(route(&Event::Calendar { calendar }), Some(Route::Everyone));
    }

    #[test]
    fn a_message_that_is_no_try_is_refused() {
        let asked = bincode::serde::encode_to_vec(Try { event: Event::Ping { at: Moment::ZERO } }, bincode::config::legacy()).unwrap();
        assert!(matches!(read(&asked), Ok(Try { event: Event::Ping { .. } })));
        assert!(read(&[0xFF; 4]).is_err(), "an event that does not exist");
        assert!(read(&asked[..asked.len() - 1]).is_err(), "one cut short");
        assert!(read(&[]).is_err());
    }

    #[test]
    fn only_an_admin_changes_the_world_at_a_word() {
        use common::network::Identity;
        let (admin, player) = (Identity::Key([1; 16]), Identity::Key([2; 16]));
        let admins = Admins::from_iter([admin]);
        let ent = Entity::from_raw_u32(7).unwrap();
        let asked = [
            Event::Rollback { game: false, ms: 0 },
            Event::ChangeCalendar { change: common_bevy::systems::CalendarChange::Reset },
            Event::Teleport { ent, qrz: Qrz::default() },
            Event::SpawnOutfit { ent },
            Event::View { ent, qrz: Qrz::default() },
        ];
        for event in &asked {
            assert!(may_ask(event, Some(admin), &admins), "{event:?}");
            assert!(!may_ask(event, Some(player), &admins), "{event:?}");
            assert!(!may_ask(event, None, &admins), "{event:?} of a client naming no player");
        }
        assert!(may_ask(&Event::Play, Some(player), &admins));
        assert!(!may_ask(&asked[0], Some(admin), &Admins::default()), "marked no longer");
    }

    #[test]
    fn what_the_server_keeps_to_itself_is_sent_to_no_one() {
        assert_eq!(route(&Event::Play), None);
    }
}
