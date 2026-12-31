//! # Engagements
//!
//! The engagement — a group of NPCs spawned together — and what tracks it:
//! its members, who last watched it, and where each member stands round
//! its target. Builds one at a location and finds where a party stands to
//! engage. Where a den or party goes in the world is the installer's to say.

use bevy::prelude::*;
use qrz::Qrz;

use common_bevy::{
    components::{
        behaviour::Side,
        equipment::{Equipment, Item, Piece},
        entity_type::{
            actor::{ActorIdentity, ActorImpl, Origin},
            EntityType,
        },
        heading::Heading,
        look::{Look, People},
        position::Position,
        AirTime, Loc,
    },
    plugins::nntree::NearestNeighbor,
    archetype::{calculate_enemy_attributes, EnemyArchetype},
    moment::Moment,
    systems::combat::resources::Fighter,
};
use common_bevy::tuning::Tuning;

/// A group of NPCs spawned together, its members its [`Members`], and
/// any that join it after. It is cleaned up once every one is dead, or no
/// client has watched it for a while (`engagement_cleanup`).
#[derive(Component, Debug, Clone)]
pub struct Engagement {
    /// How many of its NPCs may be winding up a blow at one target at
    /// once: high by default, lower to make an engagement easier.
    pub attack_capacity: u8,
}

/// An engagement's attack capacity unless set lower
pub const ATTACK_CAPACITY: u8 = 6;

impl Default for Engagement {
    fn default() -> Self {
        Self { attack_capacity: ATTACK_CAPACITY }
    }
}

/// The engagement an NPC belongs to. Its target must exist as it is
/// inserted, or the engine drops it.
#[derive(Component, Debug, Clone, Copy)]
#[relationship(relationship_target = Members)]
pub struct EngagementMember(pub Entity);

/// An engagement's NPCs, kept by the engine from their [`EngagementMember`]:
/// a member despawned leaves it, and it goes with the last. Never
/// `linked_spawn`: an NPC's Despawn is routed to clients before it goes.
#[derive(Component, Debug, Default)]
#[relationship_target(relationship = EngagementMember)]
pub struct Members(Vec<Entity>);

impl Members {
    /// Every member not yet despawned.
    pub fn all(&self) -> impl Iterator<Item = Entity> + '_ {
        self.0.iter().copied()
    }
}

/// Last time players were near this engagement (for abandonment tracking)
#[derive(Component, Debug, Clone, Copy)]
pub struct LastPlayerProximity {
    /// The moment a player was last within proximity range, on the
    /// server's clock
    pub last_seen: Moment,
}

impl LastPlayerProximity {
    pub fn new(current_time: Moment) -> Self {
        Self {
            last_seen: current_time,
        }
    }

    pub fn update(&mut self, current_time: Moment) {
        self.last_seen = current_time;
    }

    /// Whether no player has been near for `abandonment_duration` up to
    /// `current_time`, on the server's clock
    pub fn is_abandoned(&self, current_time: Moment, abandonment_duration: std::time::Duration) -> bool {
        current_time.since(self.last_seen) >= abandonment_duration
    }
}

/// What an engagement's places were last assigned for: a ring to each
/// target its NPCs chase.
#[derive(Component, Debug, Clone, Default)]
pub struct HexAssignment(pub Vec<Ring>);

/// The living NPCs of an engagement that chase one target, and the tile it
/// stood on. Their places are assigned afresh when any of the three
/// changes, and not otherwise.
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub target: Entity,
    pub tile: Qrz,
    pub npcs: Vec<Entity>,
}

/// The hex an NPC is assigned to stand on, the one record of it:
/// `assign_hexes` writes it, chase walks to it.
#[derive(Clone, Component, Copy, Debug)]
pub struct AssignedHex(pub Qrz);

/// How far apart two parties staged to fight stand, as the balance arena
/// sets its teams apart: inside the range either acquires a target from.
pub const STAGE_GAP: i32 = 24;

/// The tile a party stands on to engage one at `from`, ahead along `dir`:
/// `STAGE_GAP` out, drawn in until it stands where the one there spots it,
/// by the measure of reach (`behaviour::spotted`). On flat ground it is the
/// arena's gap.
pub fn engaging_at(from: Qrz, dir: Qrz, elevation: impl Fn(i32, i32) -> i32) -> Qrz {
    let range = crate::behaviour::ACQUISITION_RANGE as i32;
    (1..=STAGE_GAP).rev()
        .map(|d| from + dir * d)
        .map(|at| Qrz { z: elevation(at.q, at.r) + 1, ..at })
        .find(|at| Loc::new(*at).distance(&Loc::new(from)) <= range)
        .unwrap_or(from + dir)
}

/// Spawn an engagement of `npc_count` NPCs of `kind` at `level`, on
/// `side`, round `location`, each taking a target from `notice` tiles; each
/// stands a tile above the ground `elevation` gives at its column. Returns
/// the engagement.
#[allow(clippy::too_many_arguments)]
pub fn spawn_engagement(
    tuning: &Tuning,
    location: Qrz,
    kind: ActorIdentity,
    side: Side,
    level: u8,
    notice: u32,
    npc_count: u8,
    elevation: impl Fn(i32, i32) -> i32,
    commands: &mut Commands,
    time: &Time,
) -> Entity {
    let engagement_entity = commands
        .spawn((
            Engagement::default(),
            Loc::new(location),
            LastPlayerProximity::new(Moment::ZERO + time.elapsed()),
            HexAssignment::default(),
        ))
        .id();

    for i in 0..npc_count {
        spawn_member(tuning, engagement_entity, location, i as usize, kind, side, level, notice, &elevation, commands, time);
    }

    engagement_entity
}

/// Spawns one NPC of `kind`, a wild creature, which fights as its archetype
/// does (`ActorIdentity::fights_as`), at `level` into `engagement`, on `side`,
/// in the `index`th place round `location`, a tile above the ground
/// `elevation` gives there, taking a target from `notice` tiles. The
/// engagement must exist, or be spawned by the same commands before this.
#[allow(clippy::too_many_arguments)]
pub fn spawn_member(
    tuning: &Tuning,
    engagement: Entity,
    location: Qrz,
    index: usize,
    kind: ActorIdentity,
    side: Side,
    level: u8,
    notice: u32,
    elevation: impl Fn(i32, i32) -> i32,
    commands: &mut Commands,
    time: &Time,
) -> Entity {
    let archetype = kind.fights_as().expect("a wild creature fights as some archetype");
    let base = location + member_offset(index);
    let npc_location = Qrz { z: elevation(base.q, base.r) + 1, ..base };

    let actor_impl = ActorImpl {
        origin: Origin::Evolved,
        approach: archetype.profile().approach,
        resilience: archetype.profile().resilience,
        identity: kind,
    };

    let npc_loc = Loc::new(npc_location);
    let npc_entity = commands
        .spawn((
            EntityType::Actor(actor_impl),
            npc_loc,
            Fighter::new(tuning, calculate_enemy_attributes(level, archetype), Moment::ZERO + time.elapsed()),
            side,
            EngagementMember(engagement),
        ))
        .id();
    // One with a people's body has a look of that people, its own
    if let Some(people) = actor_impl.identity.body().and_then(People::of_body) {
        commands.entity(npc_entity).insert(Look::drawn_as(people, npc_entity.to_bits()));
    }
    // An NPC wears what the server gives it, with no bag and no asking.
    let worn = kit(kind);
    if worn.items().next().is_some() {
        commands.entity(npc_entity).insert(worn);
    }

    let chase = crate::behaviour::chase::Chase {
        acquisition_range: notice,
        leash_distance: crate::behaviour::LEASH_DISTANCE,
        roams: false,
    };
    commands.entity(npc_entity).insert((
        NearestNeighbor::new(npc_entity, npc_loc),
        chase,
        crate::behaviour::perception::Skill::default(),
        crate::behaviour::Bar::of(kind),
        crate::behaviour::perception::Sight::default(),
        common_bevy::components::AttackRange::CREATURE,
        Heading::default(),
        common_bevy::components::Turn::default(),
        Position::at_tile(npc_location),
        AirTime::default(),
        common_bevy::components::movement_intent_state::MovementIntentState::default(),
    ));
    npc_entity
}

/// Has each of `members` follow its engagement's place along a route, or
/// keep to it where that stays ([`crate::behaviour::chase::Chase::roams`]).
pub fn roam(members: &[Entity], roams: bool, commands: &mut Commands) {
    for &member in members {
        commands.entity(member).entry::<crate::behaviour::chase::Chase>().and_modify(move |mut chase| chase.roams = roams);
    }
}

/// Where the `index`th member of a pack stands round its place: one of
/// the six neighbours, in a fixed order round again past the sixth.
pub fn member_offset(index: usize) -> Qrz {
    let directions = [
        Qrz { q: 1, r: 0, z: 0 },
        Qrz { q: -1, r: 0, z: 0 },
        Qrz { q: 0, r: 1, z: 0 },
        Qrz { q: 0, r: -1, z: 0 },
        Qrz { q: 1, r: -1, z: 0 },
        Qrz { q: -1, r: 1, z: 0 },
    ];
    directions[index % directions.len()]
}

/// What an NPC of `kind` wears: the Defender its plate cuirass and
/// sword-breaker; the rest go bare.
fn kit(kind: ActorIdentity) -> Equipment {
    let mut worn = Equipment::default();
    if kind == ActorIdentity::Npc(EnemyArchetype::Defender) {
        worn.wear(Item::of(Piece::named("sentinel-cuirass"), 0));
        worn.wear(Item::of(Piece::named("sword-breaker"), 0));
    }
    worn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_the_flat_a_party_engages_at_the_stage_gap() {
        let from = Qrz { q: 0, r: 0, z: 1 };
        assert_eq!(engaging_at(from, Qrz { q: 1, r: 0, z: 0 }, |_, _| 0), Qrz { q: STAGE_GAP, r: 0, z: 1 });
    }

    #[test]
    fn up_a_slope_a_party_draws_in_until_it_is_spotted() {
        let from = Qrz { q: 0, r: 0, z: 1 };
        let at = engaging_at(from, Qrz { q: 1, r: 0, z: 0 }, |q, _| q);
        assert!(Loc::new(at).distance(&Loc::new(from)) <= crate::behaviour::ACQUISITION_RANGE as i32, "{at:?}");
        assert!(at.q < STAGE_GAP, "drawn in from the gap: {at:?}");
    }
}
