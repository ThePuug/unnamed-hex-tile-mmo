use serde::{Deserialize, Serialize};

use crate::{animal::Animal, archetype::EnemyArchetype, components::look::People};

/// Who an actor is, which names it and picks the body it is drawn with: a
/// player of some people, an NPC of an archetype, the nest an archetype's
/// pack lives in, or a settler of some people, who builds a hub and
/// fights no one. A nest has no
/// body: its den is drawn as the world's, and it stands where that does,
/// never turning and never moved.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ActorIdentity {
    Player(People),
    Npc(EnemyArchetype),
    Nest(EnemyArchetype),
    Settler(People),
    Animal(Animal),
}

/// The share of a run a settler walks at, on foot or riding in.
pub const SETTLER_PACE: f32 = 0.5;

/// The body every rider sits on.
pub const HORSE: &str = "horse";

/// How a body winds up on the ground before a jump leaves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crouch {
    /// How long, in milliseconds
    pub ms: i16,
    /// The hundredths of its pace it keeps
    pub pace: u8,
}

impl Crouch {
    /// A body's on four legs, or on two.
    fn of(four_legged: bool, settings: &crate::settings::Settings) -> Self {
        use crate::settings::Setting;
        let (ms, pace) = if four_legged { (Setting::JumpGather, Setting::JumpGatherPace) } else { (Setting::JumpCrouch, Setting::JumpCrouchPace) };
        Self { ms: settings.get(ms) as i16, pace: settings.get(pace) as u8 }
    }
}

impl ActorIdentity {
    /// The archetype a wild creature fights as: its bar, its build and its
    /// mind. None for a player, a settler, or a nest, which has no way of
    /// fighting.
    pub fn fights_as(&self) -> Option<EnemyArchetype> {
        match self {
            ActorIdentity::Npc(archetype) => Some(*archetype),
            ActorIdentity::Animal(animal) => Some(animal.fights_as()),
            ActorIdentity::Player(_) | ActorIdentity::Nest(_) | ActorIdentity::Settler(_) => None,
        }
    }

    /// What a wild creature holds: the blows it strikes in this order round and
    /// round (`activation::Cycle`), its own or its archetype's, or the skills
    /// its mind chooses among. Nothing, for what is none.
    pub fn bar(&self) -> Vec<crate::message::AbilityType> {
        match self {
            ActorIdentity::Animal(animal) if animal.cycle().is_some() => animal.cycle().unwrap_or_default().to_vec(),
            _ => self.fights_as().map_or(Vec::new(), EnemyArchetype::bar),
        }
    }

    /// How near a wild creature comes to its foe to strike, in tiles: beside it
    /// for one with blows of its own.
    pub fn reach(&self) -> i32 {
        match self.bar().first() {
            Some(first) if first.kind() == crate::message::SkillKind::Blow => 1,
            _ => crate::components::AttackRange::default().0,
        }
    }

    /// The number a store keeps a wild creature's kind by; none for what is
    /// none.
    pub fn kept(&self) -> Option<u32> {
        match self {
            ActorIdentity::Npc(archetype) => Some(archetype.id()),
            ActorIdentity::Animal(animal) => Some(animal.id()),
            ActorIdentity::Player(_) | ActorIdentity::Nest(_) | ActorIdentity::Settler(_) => None,
        }
    }

    /// The pace this actor moves at where its status leaves it `status`:
    /// a settler walks at [`SETTLER_PACE`] whatever its status, its horse
    /// included. The server steers by this and a client simulates by it;
    /// a pace only one of them knows is drawn running ahead and pulled
    /// back at every tile.
    pub fn pace(&self, status: f32) -> f32 {
        match self {
            ActorIdentity::Settler(_) => SETTLER_PACE,
            _ => status,
        }
    }

    /// The body it is drawn with, by the stem of its rig under `actors/`:
    /// identity decides it, the triumvirate shapes combat only. A nest has
    /// none.
    pub fn body(&self) -> Option<&'static str> {
        Some(match self {
            ActorIdentity::Player(people) | ActorIdentity::Settler(people) => people.body(),
            ActorIdentity::Npc(EnemyArchetype::Defender) => "player",
            ActorIdentity::Npc(EnemyArchetype::Berserker) => "dog",
            ActorIdentity::Npc(EnemyArchetype::Flanker) => "sprite",
            ActorIdentity::Npc(EnemyArchetype::Juggernaut) => "juggernaut",
            ActorIdentity::Npc(EnemyArchetype::Skirmisher) => "grasshopper",
            ActorIdentity::Npc(EnemyArchetype::Ambusher) => "crocodile",
            ActorIdentity::Animal(animal) => animal.body(),
            ActorIdentity::Nest(_) => return None,
        })
    }

    /// How deep water must stand over the ground to float this actor, in
    /// world units: its body's waterline, or its horse's while `mounted`.
    /// Infinite where the body declares none, which walks the bed at any
    /// depth, as a nest's absent body does.
    pub fn draft(&self, mounted: bool) -> f32 {
        let body = if mounted { Some(HORSE) } else { self.body() };
        body.and_then(common::body::waterline).unwrap_or(f32::INFINITY)
    }

    /// The draft of the actor `typ` names, under `status`
    /// ([`ActorIdentity::draft`]); infinite for what is no actor.
    pub fn draft_of(typ: Option<&crate::components::entity_type::EntityType>, status: Option<&crate::components::status::Status>) -> f32 {
        match typ {
            Some(crate::components::entity_type::EntityType::Actor(actor)) => actor.identity.draft(status.is_some_and(|s| s.mounted)),
            _ => f32::INFINITY,
        }
    }

    /// How this actor is laid out along its trunk: as its body on four legs
    /// is, or its horse while `mounted`; None on two, which stand over their
    /// position. One longer than a tile ends here as far behind its position
    /// as its nose is ahead: what is past that lies where its front has been
    /// ([`Behind`](crate::components::behind::Behind)), and neither walls nor
    /// a drop has to do with it.
    pub fn frame(&self, mounted: bool) -> Option<common::body::Frame> {
        let body = if mounted { Some(HORSE) } else { self.body() };
        let frame = body.and_then(common::body::frame)?;
        let long = crate::components::behind::is_long(frame.rear);
        Some(common::body::Frame { rear: if long { common::body::NOSE } else { frame.rear }, ..frame })
    }

    /// How far off rock this actor is drawn: its body's half width, or its
    /// horse's while `mounted`.
    pub fn radius(&self, mounted: bool) -> f32 {
        let body = if mounted { Some(HORSE) } else { self.body() };
        body.map_or(common::body::PERSON, common::body::radius)
    }

    /// How far behind its position the body of this actor ends, where it is
    /// longer than a tile.
    pub fn length(&self) -> Option<f32> {
        self.body().and_then(common::body::frame).map(|frame| frame.rear).filter(|&rear| crate::components::behind::is_long(rear))
    }

    /// The frame of the actor `typ` names, under `status`
    /// ([`ActorIdentity::frame`]); none for what is no actor.
    pub fn frame_of(typ: Option<&crate::components::entity_type::EntityType>, status: Option<&crate::components::status::Status>) -> Option<common::body::Frame> {
        match typ {
            Some(crate::components::entity_type::EntityType::Actor(actor)) => actor.identity.frame(status.is_some_and(|s| s.mounted)),
            _ => None,
        }
    }

    /// How this actor winds up to jump: as its body on two legs or on four
    /// does, or its horse's while `mounted`.
    pub fn crouch(&self, mounted: bool, settings: &crate::settings::Settings) -> Crouch {
        let body = if mounted { Some(HORSE) } else { self.body() };
        Crouch::of(body.is_some_and(common::body::four_legged), settings)
    }

    /// The crouch of the actor `typ` names, under `status`
    /// ([`ActorIdentity::crouch`]); for what is no actor, one on two legs.
    pub fn crouch_of(typ: Option<&crate::components::entity_type::EntityType>, status: Option<&crate::components::status::Status>, settings: &crate::settings::Settings) -> Crouch {
        match typ {
            Some(crate::components::entity_type::EntityType::Actor(actor)) => actor.identity.crouch(status.is_some_and(|s| s.mounted), settings),
            _ => Crouch::of(false, settings),
        }
    }

    /// How high this actor stands, in its body's units, at least as high
    /// as any of it: `mounted`, half its body over its horse, since it
    /// sits below the horse's head. None where it has no body.
    pub fn height(&self, mounted: bool) -> Option<f32> {
        let body = common::body::height(self.body()?)?;
        Some(if mounted { common::body::height(HORSE)? + body / 2.0 } else { body })
    }

    /// Get human-readable display name for this actor
    pub fn display_name(&self) -> &'static str {
        match self {
            ActorIdentity::Player(_) => "Player",
            ActorIdentity::Npc(archetype) => archetype.profile().name,
            ActorIdentity::Nest(_) => "Nest",
            ActorIdentity::Settler(_) => "Settler",
            ActorIdentity::Animal(animal) => animal.name(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_npc_is_named_for_its_archetype() {
        assert_eq!(ActorIdentity::Npc(EnemyArchetype::Flanker).display_name(), "Forest Sprite");
        assert_eq!(ActorIdentity::Player(People::default()).display_name(), "Player");
    }

    /// A player floats and is drawn as its people's body does, whichever
    /// that is.
    #[test]
    fn a_peoples_body_is_its_own() {
        for people in People::all() {
            assert_eq!(ActorIdentity::Player(people).body(), Some(people.body()));
            assert_eq!(People::of_body(people.body()), Some(people));
            assert!(ActorIdentity::Player(people).draft(false).is_finite(), "{people:?} swims");
            let height = |mounted| ActorIdentity::Player(people).height(mounted).expect("it has a body");
            assert!(height(false) > ActorIdentity::Player(people).draft(false), "{people:?} treads with its head out");
            assert!(height(true) > height(false));
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ActorImpl {
    pub origin: Origin,
    pub approach: Approach,
    pub resilience: Resilience,
    pub identity: ActorIdentity,
}

impl ActorImpl {
    pub fn new(origin: Origin, approach: Approach, resilience: Resilience, identity: ActorIdentity) -> Self {
        ActorImpl { origin, approach, resilience, identity }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub enum Origin {
    Evolved,       // Product of natural selection and biological processes
    Synthetic,     // Crafted by artificial means or intelligent design
    Essential,     // Pure manifestation of fundamental forces or concepts
    Corrupted,     // Twisted, blighted, perverted from original form
    Mythic,        // Born from legend, collective belief, and remembered stories
    Forgotten,     // Ancient beings erased from memory, lost to time
    Indiscernible, // Origin cannot be traced or categorized
}

impl Origin {
    /// Get color representing this origin (for UI display)
    pub fn color(&self) -> (f32, f32, f32) {
        match self {
            Origin::Evolved => (0.4, 0.8, 0.4),       // Green - natural, biological
            Origin::Synthetic => (0.7, 0.7, 0.9),     // Light blue - technological
            Origin::Essential => (0.9, 0.9, 1.0),     // Bright white/blue - pure, elemental
            Origin::Corrupted => (0.6, 0.3, 0.6),     // Dark purple - twisted, blighted
            Origin::Mythic => (1.0, 0.8, 0.3),        // Gold - legendary
            Origin::Forgotten => (0.5, 0.5, 0.6),     // Faded gray/blue - lost to time
            Origin::Indiscernible => (0.7, 0.7, 0.7), // Gray - mysterious, unknowable
        }
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub enum Approach {
    Direct, // simple, straightforward, honest
    Subversive, // comes from an angle, where its foe is not looking
    Opportunistic, // seizes the opening a foe gives away
    Vigilant, // watchful, gives no opening
    Binding, // controlling, dominant, restrictive
    Fluid, // keeps the fight moving, never lets it settle
    Overwhelming, // relentless, unstoppable, inescapable
}

impl Approach {
    /// Get display name for this approach
    pub fn display_name(&self) -> &'static str {
        match self {
            Approach::Direct => "Direct",
            Approach::Subversive => "Subversive",
            Approach::Opportunistic => "Opportunistic",
            Approach::Vigilant => "Vigilant",
            Approach::Binding => "Binding",
            Approach::Fluid => "Fluid",
            Approach::Overwhelming => "Overwhelming",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub enum Resilience {
    Vital,     // Physical endurance, emotional stamina
    Mental,    // Consciousness under duress, intellectual fortitude
    Hardened,  // Physical armor, callused to appeals
    Shielded,  // Magical wards, protected by reputation
    Blessed,   // Divine favor, sustained by conviction
    Primal,    // Elemental resistance, raw authenticity
    Eternal,   // Exists across time, cannot be permanently ended
}

impl Resilience {
    /// Get display name for this resilience
    pub fn display_name(&self) -> &'static str {
        match self {
            Resilience::Vital => "Vital",
            Resilience::Mental => "Mental",
            Resilience::Hardened => "Hardened",
            Resilience::Shielded => "Shielded",
            Resilience::Blessed => "Blessed",
            Resilience::Primal => "Primal",
            Resilience::Eternal => "Eternal",
        }
    }
}
