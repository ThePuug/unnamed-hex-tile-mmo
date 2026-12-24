//! What every fighter needs beside the fight, which its installer
//! schedules: its `Loc` following its `Position`, what is behind that
//! following it, and the dead removed.

use bevy::prelude::*;
use common_bevy::{
    components::{behind::Behind, entity_type::EntityType, heading::Heading, position::Position, resources::RespawnTimer, Loc},
    message::{Component, Do, Event},
    resources::map::Map,
};

/// Moves each actor's `Loc` onto the tile its `Position` has reached, and
/// says so.
pub fn update(
    mut writer: MessageWriter<Do>,
    mut query: Query<(Entity, &mut Loc, &mut Position), Changed<Position>>,
    map: Res<Map>,
) {
    for (ent, mut loc0, mut position) in &mut query {
        let qrz = position.reached(&map);
        if **loc0 != qrz {
            position.rebase(qrz, &map);
            **loc0 = qrz;
            writer.write(Do { event: Event::Incremental { ent, component: Component::Loc(Loc::new(qrz)) } });
        }
    }
}

/// Has each body longer than a tile follow its `Loc` ([`Behind`]), and lays
/// out each new one behind the way it faces. Clients that see it follow each
/// step by themselves, so it is sent only where it went otherwise.
pub fn lie(
    mut commands: Commands,
    mut writer: MessageWriter<Do>,
    mut long: Query<(Entity, &Loc, &mut Behind), Changed<Loc>>,
    new: Query<(Entity, &Loc, &Heading, &EntityType), (Added<EntityType>, Without<Behind>)>,
    map: Res<Map>,
) {
    let mut tell = |ent: Entity, behind: &Behind| {
        writer.write(Do { event: Event::Incremental { ent, component: Component::Behind(behind.clone()) } });
    };
    for (ent, &loc, mut behind) in &mut long {
        if !behind.follow(loc, &map) {
            tell(ent, &behind);
        }
    }
    for (ent, &loc, &heading, typ) in &new {
        let EntityType::Actor(actor) = typ else { continue };
        let Some(length) = actor.identity.length() else { continue };
        let behind = Behind::laid(loc, heading, length, &map);
        tell(ent, &behind);
        commands.entity(ent).insert(behind);
    }
}

/// Despawns each entity a `Despawn` names, but a dead player waiting to
/// respawn. The live server runs it after the network send, so the
/// message goes out before the entity is gone.
pub fn cleanup_despawned(
    mut commands: Commands,
    mut reader: MessageReader<Do>,
    respawn_query: Query<&RespawnTimer>,
) {
    for message in reader.read() {
        if let Do { event: Event::Despawn { ent, .. } } = message {
            let ent = *ent;
            if respawn_query.get(ent).is_ok() {
                continue;
            }
            commands.entity(ent).despawn();
        }
    }
}
