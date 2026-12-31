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
    resources::map::Map,
    archetype::{calculate_enemy_attributes, EnemyArchetype},
    moment::Moment,
    systems::{combat::resources::Fighter, movement::Climb},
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
/// `side`, round `location` ([`places`]), each taking a target from `notice`
/// tiles. Returns the engagement.
#[allow(clippy::too_many_arguments)]
pub fn spawn_engagement(
    tuning: &Tuning,
    location: Qrz,
    kind: ActorIdentity,
    side: Side,
    level: u8,
    notice: u32,
    npc_count: u8,
    map: &Map,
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

    for place in places(map, location, npc_count as usize) {
        spawn_member(tuning, engagement_entity, place, kind, side, level, notice, commands, time);
    }

    engagement_entity
}

/// Spawns one NPC of `kind`, a wild creature, which fights as its archetype
/// does (`ActorIdentity::fights_as`), at `level` into `engagement`, on `side`,
/// at `place`, one of the engagement's ([`places`]), taking a target from
/// `notice` tiles. The engagement must exist, or be spawned by the same commands
/// before this.
#[allow(clippy::too_many_arguments)]
pub fn spawn_member(
    tuning: &Tuning,
    engagement: Entity,
    place: Qrz,
    kind: ActorIdentity,
    side: Side,
    level: u8,
    notice: u32,
    commands: &mut Commands,
    time: &Time,
) -> Entity {
    let archetype = kind.fights_as().expect("a wild creature fights as some archetype");

    let actor_impl = ActorImpl {
        origin: Origin::Evolved,
        approach: archetype.profile().approach,
        resilience: archetype.profile().resilience,
        identity: kind,
    };

    let npc_loc = Loc::new(place);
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
        Position::at_tile(place),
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

/// Where `count` members of a pack stand round `location`: a tile each of the
/// ground walked to from it, the nearest first and in one order, so whichever it
/// stands on it comes to its place and to the others on foot. Where there is
/// less of that than there are members they share it, and stand at `location`
/// where there is none, or the map does not hold it.
pub fn places(map: &Map, location: Qrz, count: usize) -> Vec<Qrz> {
    // Each opposite the one before, so a few stand on all sides
    const ROUND: [(i32, i32); 6] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)];
    let mut ground: Vec<Qrz> = map.stood(location).into_iter().collect();
    let mut looked = 0;
    while looked < ground.len() && ground.len() <= count {
        let from = ground[looked];
        for onto in ROUND.iter().flat_map(|&(q, r)| map.column(from.q + q, from.r + r)) {
            if Climb::WALK.takes(map, from, onto) && !ground.contains(&onto) {
                ground.push(onto);
            }
        }
        looked += 1;
    }
    let round = ground.get(1..).unwrap_or_default();
    (0..count).map(|nth| if round.is_empty() { location } else { round[nth % round.len()] + Qrz::Z }).collect()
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

    /// Ground nine tiles about the origin, each tile's level as `lies` says.
    fn ground(lies: impl Fn(i32, i32) -> i32) -> Map {
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        for tile in (0..=9).flat_map(|far| Qrz::default().ring(far)) {
            map.insert(Qrz { z: lies(tile.q, tile.r), ..tile }, EntityType::Decorator(default()));
        }
        map
    }

    /// On the flat a pack stands close round its place, a tile to each.
    #[test]
    fn a_pack_stands_round_its_place() {
        let at = Qrz { q: 0, r: 0, z: 1 };
        for count in [0, 1, 3, 6, 7, 12] {
            let stood = places(&ground(|_, _| 0), at, count);
            assert_eq!(stood.iter().collect::<std::collections::HashSet<_>>().len(), count);
            assert!(stood.iter().all(|place| (1..=1 + (count > 6) as i32).contains(&place.flat_distance(&at)) && place.z == 1), "{count}: {stood:?}");
        }
    }

    /// A pack comes out on ground it walks to from its place and nowhere else:
    /// along a ledge and round the end of a wall, down no cliff, and up none that
    /// is a jump. Where there is too little of it they share what there is.
    #[test]
    fn a_pack_stands_where_it_walks_to_from_its_place() {
        let at = Qrz { q: 0, r: 0, z: 41 };
        // A ledge a tile wide, falling away on the one side and up a jump on the other
        let ledge = ground(|q, _| match q { ..0 => 0, 0 => 40, _ => 42 });
        let stood = places(&ledge, at, 6);
        assert!(stood.iter().all(|place| place.q == 0 && place.z == 41), "{stood:?}");
        assert_eq!(stood.iter().collect::<std::collections::HashSet<_>>().len(), 6);
        let pillar = |held: i32| ground(move |q, r| if r == 0 && (0..held).contains(&q) { 40 } else { 0 });
        assert_eq!(places(&pillar(2), at, 3), [Qrz { q: 1, r: 0, z: 41 }; 3], "the one other tile");
        assert_eq!(places(&pillar(1), at, 3), [at; 3], "no other tile");
        assert_eq!(places(&ledge, Qrz { q: 40, r: 0, z: 1 }, 2), [Qrz { q: 40, r: 0, z: 1 }; 2], "ground the map does not hold");
    }

    #[test]
    fn up_a_slope_a_party_draws_in_until_it_is_spotted() {
        let from = Qrz { q: 0, r: 0, z: 1 };
        let at = engaging_at(from, Qrz { q: 1, r: 0, z: 0 }, |q, _| q);
        assert!(Loc::new(at).distance(&Loc::new(from)) <= crate::behaviour::ACQUISITION_RANGE as i32, "{at:?}");
        assert!(at.q < STAGE_GAP, "drawn in from the gap: {at:?}");
    }
}
