//! Loot: what an NPC leaves as it dies. An NPC holds nothing; its loot
//! enters play from the world as a pile where it stood, anyone's to take.

use bevy::prelude::*;
use common::{Material, Stack, Stackable};
use common_bevy::{
    animal::Animal,
    archetype::EnemyArchetype,
    components::{
        entity_type::{actor::ActorIdentity, EntityType},
        position::Position,
        Loc,
    },
    message::{Do, Event},
};

use crate::systems::{
    economy::{Cause, Holder},
    gathering::Looters,
};

/// What one of `kind` may leave as it dies, and the chance it does.
fn left_by(kind: ActorIdentity) -> Option<(Stack, f32)> {
    let hide = |count| Stack { kind: Stackable::Material(Material::Hide), count };
    match kind {
        ActorIdentity::Npc(EnemyArchetype::Berserker) => Some((hide(1), 0.5)),
        ActorIdentity::Animal(Animal::Pig | Animal::Goat) => Some((hide(1), 0.75)),
        ActorIdentity::Animal(Animal::Puma) => Some((hide(2), 1.0)),
        _ => None,
    }
}

/// What a death of `kind` leaves on `roll`, a share in `0..1`.
fn rolled(kind: ActorIdentity, roll: f32) -> Option<Stack> {
    left_by(kind).filter(|&(_, chance)| roll < chance).map(|(stack, _)| stack)
}

/// Lays what each NPC that died leaves, where it stood, as a drop is laid
/// ([`Looters::lay`]). Where nowhere there takes it, it leaves nothing.
/// The deaths are read before anything is laid: laying tells the clients,
/// on the bus the deaths came by.
pub fn leave_loot(mut heard: ParamSet<(MessageReader<Do>, Looters)>, dice: Res<combat::dice::Dice>, actors: Query<(&EntityType, &Loc, &Position)>) {
    let died: Vec<Entity> = heard
        .p0()
        .read()
        .filter_map(|message| match message {
            Do { event: Event::Despawn { ent, died: true } } => Some(*ent),
            _ => None,
        })
        .collect();
    let mut looters = heard.p1();
    for ent in died {
        let Ok((EntityType::Actor(actor), loc, position)) = actors.get(ent) else { continue };
        let kind = actor.identity;
        let Some(stack) = rolled(kind, dice.roll(("loot", ent)).share()) else { continue };
        let Some((tile, slot)) = looters.lay(stack, **loc, (position.tile.q, position.tile.r), position.offset.xz(), None) else {
            info!("loot: a {} died at ({}, {}), where nothing it leaves can lie", kind.display_name(), loc.q, loc.r);
            continue;
        };
        looters.moved(stack, Holder::World, Holder::Pile(tile, slot), Cause::Loot(kind));
        info!("loot: a {} left {} {:?} in slot {slot} of {tile:?}", kind.display_name(), stack.count, stack.kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dog leaves a hide on some of its deaths and nothing on the rest;
    /// the lower the roll, the likelier it leaves one.
    #[test]
    fn a_dog_leaves_a_hide_by_chance() {
        let hide = Stackable::Material(Material::Hide);
        assert_eq!(rolled(ActorIdentity::Npc(EnemyArchetype::Berserker), 0.0).map(|stack| stack.kind), Some(hide));
        assert_eq!(rolled(ActorIdentity::Npc(EnemyArchetype::Berserker), 0.999_999), None);
        let leaves = |roll: f32| rolled(ActorIdentity::Npc(EnemyArchetype::Berserker), roll).is_some();
        let rolls: Vec<f32> = (0..100).map(|i| i as f32 / 100.0).collect();
        assert!(rolls.windows(2).all(|pair| leaves(pair[0]) >= leaves(pair[1])), "a lower roll never leaves less");
    }
}
