use bevy::prelude::*;
use common::network::Channel;
use qrz::Qrz;

use crate::network::ClientNet;

use crate::{
    plugins::diagnostics::network_ui::NetworkMetrics,
    resources::{EntityMap, LoadedChunks},
};
use crate::*;
use common_bevy::{
    chunk::{calculate_visible_chunks, loc_to_chunk, ChunkId, FIXED_STREAM_RADIUS},
    components::{behaviour::*, entity_type::*},
    message::{Component, Event, *},
    moment::Moment,
    resources::*,
};

// Helper function to get human-readable message type name
fn get_message_type_name(message: &Do) -> &'static str {
    match &message.event {
        Event::Init { .. } => "Init",
        Event::Calendar { .. } => "Calendar",
        Event::Spawn { .. } => "Spawn",
        Event::Confirm { .. } => "Confirm",
        Event::Despawn { .. } => "Despawn",
        Event::Respawn { .. } => "Respawn",
        Event::Incremental { component, .. } => match component {
            Component::Loc(_) => "Inc:Loc",
            Component::Heading(_) => "Inc:Heading",
            Component::Health(_) => "Inc:Health",
            Component::Endurance(_) => "Inc:Endurance",
            Component::CombatState(_) => "Inc:Combat",
            Component::PlayerControlled(_) => "Inc:PlayerControlled",
            Component::Returning(_) => "Inc:Returning",
            Component::Side(_) => "Inc:Side",
            Component::Status(_) => "Inc:Status",
            Component::Equipment(_) => "Inc:Equipment",
        },
        Event::ChunkData { .. } => "ChunkData",
        Event::Activate { .. } => "Activate",
        Event::Resolved { .. } => "Resolved",
        Event::Recharge { .. } => "Recharge",
        Event::Pong { .. } => "Pong",
        Event::MovementIntent { .. } => "MovementIntent",
        Event::Displace { .. } => "Displace",
        Event::Teleport { .. } => "Teleport",
        Event::EvictChunks { .. } => "EvictChunks",
        Event::Cloud { .. } => "Cloud",
        Event::Inventory { .. } => "Inventory",
        Event::Gather { .. } => "Gather",
        Event::Mount { .. } => "Mount",
        Event::CoverChanged { .. } => "CoverChanged",
        Event::Den { .. } => "Den",
        Event::Loot { .. } => "Loot",
        Event::Activity { .. } => "Activity",
        Event::Build { .. } => "Build",
        Event::Home { .. } => "Home",
        Event::Lives { .. } => "Lives",
        Event::Hail { .. } => "Hail",
        Event::Plan { .. } => "Plan",
        Event::Raise { .. } => "Raise",
        Event::Sited { .. } => "Sited",
        Event::Planning { .. } => "Planning",
        Event::Layout { .. } => "Layout",
        Event::Planned { .. } => "Planned",
        Event::Draw { .. } => "Draw",
        Event::Charted { .. } => "Charted",
        Event::Settings { .. } => "Settings",
        Event::Wagon { .. } => "Wagon",
        Event::Stopped { .. } => "Stopped",
        Event::Load { .. } => "Load",
        Event::Loaded { .. } => "Loaded",
        Event::Store { .. } => "Store",
        Event::Stored { .. } => "Stored",
        Event::Send { .. } => "Send",
        Event::Rollback { .. } => "Rollback",
        Event::Wants { .. } => "Wants",
        Event::Sheltered { .. } => "Sheltered",
        Event::View { .. } => "View",
        Event::Wearing { .. } => "Wearing",
        Event::SetLoadout { .. } => "SetLoadout",
        Event::RespecAttributes { .. } => "RespecAttributes",
        Event::Queued { .. } => "Queued",
        _ => "Other",
    }
}

pub fn write_do(
    mut commands: Commands,
    mut do_writer: MessageWriter<Do>,
    conn: Option<ResMut<ClientNet>>,
    entered: Res<crate::plugins::shell::Entered>,
    mut l2r: ResMut<EntityMap>,
    mut buffers: ResMut<InputQueues>,
    dens: Res<crate::systems::den::Dens>,
    mut network_metrics: ResMut<NetworkMetrics>,
    time: Res<Time>,
    client_timers: Res<crate::resources::Metrics>,
) {
    let Some(mut conn) = conn else { return };
    let _t = client_timers.time(&common::metrics::client::WRITE_DO);
    while let Some(serialized) = conn.receive_message(Channel::Ordered) {
        let (message, _) = bincode::serde::decode_from_slice(&serialized, bincode::config::legacy()).unwrap();

        // Track network metrics (received from server)
        let message_type = get_message_type_name(&message);
        network_metrics.record_received(message_type, serialized.len());
        // The one message about the character out of the world
        if let Do { event: Event::Wearing { .. } } = message {
            do_writer.write(message);
            continue;
        }
        if !conn.of_this_world(Channel::Ordered, &message, &entered) {
            continue;
        }

        match message {

            // insert l2r for player
            Do { event: Event::Init { ent: ent0, dt, calendar, haven, seed }} => {
                commands.insert_resource(common_bevy::haven::Haven(haven));
                // Create local player entity with markers
                // Health/Endurance will be inserted by Incremental events from server
                let ent = commands.spawn((
                    Actor,
                    crate::components::Viewed,
                    PlayerControlled,
                    common_bevy::components::target::Target::default(), // For unified targeting system
                    common_bevy::components::ally_target::AllyTarget::default(), // For ally targeting
                )).id();
                info!("INIT: Spawned local player entity {:?} with Actor and PlayerControlled markers", ent);
                l2r.insert(ent, ent0);
                buffers.extend_one((ent, InputQueue {
                    queue: [Event::Input { ent, key_bits: default(), dt: 0, seq: 1 }].into(), ..default() }));
                do_writer.write(Do { event: Event::Init { ent, dt, calendar, haven, seed }});
            }

            // The client now sees the world as an actor it does not control:
            // its character left the world to view, and goes from here too,
            // for a server Despawn of the local player is kept for respawn
            Do { event: Event::View { ent, qrz } } => {
                let Some(&viewed) = l2r.get_by_right(&ent) else {
                    warn!("View: the server's {ent} is not held here");
                    continue
                };
                // The server tells the actor of every den in its sight
                // anew, and of none told to the character
                for &at in dens.0.keys() {
                    do_writer.write(Do { event: Event::Den { ent: Entity::PLACEHOLDER, at, den: None } });
                }
                let players: Vec<Entity> = buffers.entities().copied().collect();
                for player in players {
                    buffers.remove(&player);
                    l2r.remove_by_left(&player);
                    commands.entity(player).despawn();
                }
                do_writer.write(Do { event: Event::View { ent: viewed, qrz } });
            }

            // insert l2r entry when spawning an actor or a rune
            Do { event: Event::Spawn { ent, typ, qrz, attrs } } => {
                let ent = match typ {
                    EntityType::Actor(_) | EntityType::Rune(_) => {
                        if let Some(&loc) = l2r.get_by_right(&ent) {
                            loc
                        }
                        else {
                            let loc = commands.spawn(typ).id();
                            l2r.insert(loc, ent);
                            loc
                        }
                    },
                    _ => { Entity::PLACEHOLDER }
                };
                do_writer.write(Do { event: Event::Spawn { ent, typ, qrz, attrs }});
            }

            Do { event: Event::Despawn { ent, died } } => {
                // The local player has an input queue; it falls as any
                // actor does, but keeps its entity: the server respawns it,
                // and it stands again
                let local = l2r.get_by_right(&ent).copied().filter(|local| buffers.get(local).is_some());
                if let Some(local_ent) = local {
                    commands.entity(local_ent).try_insert(crate::components::DeathMarker { death_time: Moment::ZERO + time.elapsed() });
                } else {
                    // For NPCs/other players: remove from EntityMap and delay despawn
                    // Entity stays alive for 3s in a death pose so damage numbers can render
                    let Some((local_ent, _)) = l2r.remove_by_right(&ent) else {
                        continue
                    };

                    // One gone from sight, lurking or out of range, goes as
                    // it stands: a fall would say where it went
                    if !died {
                        if let Ok(mut cmd) = commands.get_entity(local_ent) {
                            cmd.despawn();
                        }
                    } else if let Ok(mut cmd) = commands.get_entity(local_ent) {
                        cmd.insert(
                            crate::components::DeathMarker {
                                death_time: Moment::ZERO + time.elapsed(),
                            }
                        );
                    } else {
                        warn!("Despawn for already-dead local entity {:?} (server {:?})", local_ent, ent);
                    }
                }
            }
            // A den is about no entity here
            Do { event: Event::Den { ent: _, at, den } } => {
                do_writer.write(Do { event: Event::Den { ent: Entity::PLACEHOLDER, at, den } });
            }
            Do { event: event @ (Event::Pong { .. } | Event::Calendar { .. } | Event::Settings { .. }) } => {
                do_writer.write(Do { event });
            }
            // How a skill ended is told for whom it struck as much as for
            // its user: one whose user is gone here still lands on its
            // target, by no one the client knows, and one on a target not
            // held here, a lurker the server withholds, on no one
            Do { event: Event::Resolved { ent, ability, target, damage, outcome, dot } } => {
                let here = |ent: Entity| l2r.get_by_right(&ent).copied().unwrap_or(Entity::PLACEHOLDER);
                let (ent, target) = (here(ent), target.map(here));
                do_writer.write(Do { event: Event::Resolved { ent, ability, target, damage, outcome, dot } });
            }
            // Every other is about an entity, known here by an id of its
            // own; one about an actor fallen or gone from here is about
            // nothing. The ground comes on a channel of its own (`read_stream`).
            Do { event: mut event @ (
                Event::Confirm { .. }
                | Event::Respawn { .. }
                | Event::Teleport { .. }
                | Event::Displace { .. }
                | Event::Incremental { .. }
                | Event::Inventory { .. }
                | Event::Loot { .. }
                | Event::Home { .. }
                | Event::Lives { .. }
                | Event::Wants { .. }
                | Event::Planned { .. }
                | Event::Wagon { .. }
                | Event::Stopped { .. }
                | Event::Loaded { .. }
                | Event::Stored { .. }
                | Event::Charted { .. }
                | Event::Sheltered { .. }
                | Event::Sited { .. }
                | Event::Layout { .. }
                | Event::Activity { .. }
                | Event::Activate { .. }
                | Event::Recharge { .. }
                | Event::RespecAttributes { .. }
                | Event::SetLoadout { .. }
                | Event::Queued { .. }
            ) } => {
                let Some(ent) = event.ent_mut() else { continue };
                let Some(&local) = l2r.get_by_right(ent) else { continue };
                *ent = local;
                // An activation's target goes by the client's id too, or as
                // none where it is unknown here
                if let Event::Activate { activation, .. } = &mut event {
                    activation.target = activation.target.and_then(|target| l2r.get_by_right(&target).copied());
                }
                do_writer.write(Do { event });
            }
            _ => {}
        }
    }

    // Listen for MovementIntent on Unreliable channel for bandwidth efficiency
    // Unreliable channel is used for frequent, self-correcting messages (latest wins)
    while let Some(serialized) = conn.receive_message(Channel::Unreliable) {
        let (message, _) = bincode::serde::decode_from_slice(&serialized, bincode::config::legacy()).unwrap();

        // Track network metrics (received from server)
        let message_type = get_message_type_name(&message);
        network_metrics.record_received(message_type, serialized.len());
        // One of a world left names an entity of it, which is no longer held
        if !entered.0 {
            continue;
        }

        match message {
            // An intent for an entity not yet spawned is dropped: the next one repairs it.
            Do { event: mut event @ Event::MovementIntent { .. } } => {
                let Some(ent) = event.ent_mut() else { continue };
                let Some(&local) = l2r.get_by_right(ent) else { continue };
                *ent = local;
                do_writer.write(Do { event });
            }
            _ => {
                panic!("Unexpected message on Unreliable channel: {:?}", message);
            }
        }
    }
}

/// Lays the ground on the map as the server streams it: each chunk, what
/// changes on it and its eviction in the order they were sent, so the map
/// holds what the server says the client does (INV-005) and each tile as
/// the server last had it (INV-008).
pub fn read_stream(
    mut do_writer: MessageWriter<Do>,
    conn: Option<ResMut<ClientNet>>,
    entered: Res<crate::plugins::shell::Entered>,
    mut loaded_chunks: ResMut<LoadedChunks>,
    map: Res<common_bevy::resources::map::Map>,
    mut network_metrics: ResMut<NetworkMetrics>,
    client_timers: Res<crate::resources::Metrics>,
) {
    let Some(mut conn) = conn else { return };
    let _t = client_timers.time(&common::metrics::client::READ_STREAM);
    while let Some(serialized) = conn.receive_message(Channel::Stream) {
        let (message, _) = bincode::serde::decode_from_slice(&serialized, bincode::config::legacy()).unwrap();
        network_metrics.record_received(get_message_type_name(&message), serialized.len());
        if !conn.of_this_world(Channel::Stream, &message, &entered) {
            continue;
        }

        match message {
            Do { event: Event::ChunkData { ent: _, chunk_id, tiles, under } } => {
                // Each column's `(q, r)` is its place in the chunk's order
                let columns: Vec<(i32, i32)> = common_bevy::chunk::chunk_tiles(chunk_id).collect();
                for (&(q, r), (ground, typ, water)) in columns.iter().zip(tiles) {
                    let qrz = Qrz { q, r, z: ground.z };
                    map.insert(qrz, typ);
                    map.set_water(q, r, water);
                    map.set_fine(qrz, ground.fine);
                }
                for (column, ground, typ, roof) in under {
                    let Some(&(q, r)) = columns.get(column as usize) else { continue };
                    let qrz = Qrz { q, r, z: ground.z };
                    map.insert_under(qrz, typ, roof);
                    map.set_fine(qrz, ground.fine);
                }
                loaded_chunks.insert(chunk_id);
            }
            Do { event: Event::EvictChunks { ent: _, chunks } } => {
                for &chunk_id in &chunks {
                    map.remove_chunk(chunk_id);
                }
                loaded_chunks.evict(&chunks);
            }
            Do { event: Event::View { ent: _, qrz } } => {
                let streamed: std::collections::HashSet<ChunkId> = calculate_visible_chunks(loc_to_chunk(qrz), FIXED_STREAM_RADIUS).into_iter().collect();
                let gone: Vec<ChunkId> = loaded_chunks.chunks.difference(&streamed).copied().collect();
                for &chunk_id in &gone {
                    map.remove_chunk(chunk_id);
                }
                loaded_chunks.evict(&gone);
            }
            // A change to a tile of a chunk still to come is in the chunk
            Do { event: Event::CoverChanged { ent: _, tile, cover } } => {
                let Some(EntityType::Decorator(decorator)) = map.get(tile) else { continue };
                map.insert(tile, EntityType::Decorator(decorator::Decorator { cover, ..decorator }));
                do_writer.write(Do { event: Event::CoverChanged { ent: Entity::PLACEHOLDER, tile, cover } });
            }
            Do { event: Event::Cloud { ent: _, cloud } } => {
                do_writer.write(Do { event: Event::Cloud { ent: Entity::PLACEHOLDER, cloud } });
            }
            _ => warn!("Unexpected message on the stream: {}", get_message_type_name(&message)),
        }
    }
}

/// Sends what the client asks of the server, each entity named by the
/// server's id for it. Only the events listed here cross the wire.
pub fn send_try(
    conn: Option<ResMut<ClientNet>>,
    mut reader: MessageReader<Try>,
    l2r: Res<EntityMap>,
) {
    let Some(mut conn) = conn else {
        reader.clear();
        return;
    };
    for message in reader.read() {
        let mut event = message.event.clone();
        match event {
            // These are about no entity
            Event::Play | Event::Arrive | Event::Leave | Event::Ping | Event::ChangeCalendar { .. } | Event::Rollback { .. } => {}
            Event::Input { .. }
            | Event::UseAbility { .. }
            | Event::View { .. }
            | Event::Gather { .. }
            | Event::Take { .. }
            | Event::CloseLoot { .. }
            | Event::Drop { .. }
            | Event::Build { .. }
            | Event::Hail { .. }
            | Event::Plan { .. }
            | Event::Raise { .. }
            | Event::Sited { .. }
            | Event::Planning { .. }
            | Event::Draw { .. }
            | Event::Load { .. }
            | Event::Store { .. }
            | Event::Send { .. }
            | Event::Wear { .. }
            | Event::Mount { .. }
            | Event::Teleport { .. }
            | Event::SpawnParty { .. }
            | Event::RespecAttributes { .. }
            | Event::SetLoadout { .. }
            | Event::Release { .. } => {
                // One the server never told the client of has nothing to ask
                let Some(ent) = event.ent_mut() else { continue };
                let Some(&remote) = l2r.get_by_left(ent) else { continue };
                *ent = remote;
                // Whoever else it names goes by the server's id too: an ability's target, or none
                match &mut event {
                    Event::UseAbility { target, .. } => *target = target.and_then(|target| l2r.get_by_left(&target).copied()),
                    Event::Hail { settler, .. } | Event::Send { settler, .. } => {
                        let Some(&remote) = l2r.get_by_left(settler) else { continue };
                        *settler = remote;
                    }
                    _ => {}
                }
            }
            _ => continue,
        }
        if let Event::Leave = event {
            conn.leave();
        }
        conn.send_reliable(Channel::Ordered, bincode::serde::encode_to_vec(Try { event }, bincode::config::legacy()).unwrap());
    }
}

/// Re-sets the clock from the server's game world time a Pong carries
pub fn handle_pong(
    mut reader: MessageReader<Do>,
    mut server: ResMut<crate::resources::Server>,
    time: Res<Time>,
) {
    for message in reader.read() {
        let Do { event: Event::Pong { dt } } = message else { continue };
        server.sync(*dt, time.elapsed().as_millis());
    }
}

/// Send periodic pings to keep latency estimate up-to-date
/// Sends a ping every 5 seconds to measure network conditions
pub fn periodic_ping(
    mut server: ResMut<crate::resources::Server>,
    mut try_writer: MessageWriter<Try>,
    time: Res<Time>,
) {
    const PING_INTERVAL_MS: u128 = 5000; // Ping every 5 seconds

    let client_now = time.elapsed().as_millis();

    // Check if it's time to send another ping
    if client_now.saturating_sub(server.last_ping_time) >= PING_INTERVAL_MS {
        server.last_ping_time = client_now;
        try_writer.write(Try { event: Event::Ping });
    }
}

/// Takes the trip to the server, half the round trip renet measures on
/// every packet, once it has measured one
pub fn track_latency(conn: Option<Res<ClientNet>>, mut server: ResMut<crate::resources::Server>) {
    let Some(conn) = conn else { return };
    let rtt = conn.rtt();
    if !rtt.is_zero() {
        server.latency = rtt.as_millis() / 2;
    }
}
