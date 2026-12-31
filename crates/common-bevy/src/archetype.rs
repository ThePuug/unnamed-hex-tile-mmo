//! The enemy archetypes: what each is called, the blows it strikes, and how
//! an NPC of one spends the steps its level gives it.

use common::den::Habitat;

use crate::{
    commitment::MARKS,
    components::{entity_type::actor::{Approach, Resilience}, ActorAttributes, Attribute},
    message::AbilityType,
};

/// The enemy archetypes, each an Approach: a cycle of blows, and a build.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum EnemyArchetype {
    #[default]
    Berserker,
    Juggernaut,
    Flanker,
    Defender,
    Skirmisher,
    Ambusher,
}

/// What an archetype is ([`EnemyArchetype::profile`]).
pub struct Profile {
    /// What an NPC of it is called
    pub name: &'static str,
    /// The blows it strikes, in this order round and round
    /// (`activation::Cycle`): the last leaves it winded
    pub cycle: &'static [AbilityType],
    pub approach: Approach,
    pub resilience: Resilience,
    /// The attribute its build goes into, up to a bare facet of its
    /// commitment ([`calculate_enemy_attributes`])
    pub build: Attribute,
    /// The ground it dens on: a den site of this habitat is one of its. None
    /// of one that wanders, and has no den in the world
    pub habitat: Option<Habitat>,
}

impl EnemyArchetype {
    pub const ALL: [Self; 6] = [Self::Berserker, Self::Juggernaut, Self::Flanker, Self::Defender, Self::Skirmisher, Self::Ambusher];

    /// The number a store keeps the archetype by. It is given once: an
    /// archetype renamed or reworked keeps it, a new one takes the next
    /// never used, and a removed one's is never given again.
    pub fn id(self) -> u32 {
        match self {
            Self::Berserker => 1,
            Self::Juggernaut => 2,
            Self::Flanker => 3,
            Self::Defender => 4,
            Self::Skirmisher => 5,
            Self::Ambusher => 6,
        }
    }

    /// The archetype kept as `id`, or none where the game no longer has it.
    pub fn kept_as(id: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|archetype| archetype.id() == id)
    }

    /// Everything that sets this archetype apart, one row each
    pub const fn profile(self) -> Profile {
        use AbilityType::*;
        use Approach::*;
        use Resilience::*;
        match self {
            Self::Berserker  => Profile { name: "Wild Dog",      cycle: &[Bite, Bite, Flurry, Rush], approach: Direct,        resilience: Primal,   build: Attribute::Technique, habitat: None },
            Self::Juggernaut => Profile { name: "Juggernaut",    cycle: &[Slash, Slam, Smash],       approach: Binding,       resilience: Vital,    build: Attribute::Vitality,  habitat: Some(Habitat::Rock) },
            Self::Flanker    => Profile { name: "Forest Sprite", cycle: &[Slip, Slip, Smash],        approach: Subversive,    resilience: Mental,   build: Attribute::Talent,    habitat: Some(Habitat::Woods) },
            Self::Defender   => Profile { name: "Defender",      cycle: &[Slash, Slash, Riposte],    approach: Vigilant,      resilience: Hardened, build: Attribute::Resolve,   habitat: Some(Habitat::Range) },
            Self::Skirmisher => Profile { name: "Skirmisher",    cycle: &[Nick, Rush],               approach: Fluid,         resilience: Shielded, build: Attribute::Knowledge, habitat: Some(Habitat::Scrub) },
            Self::Ambusher   => Profile { name: "Ambusher",      cycle: &[Bite, Fade, Smash],        approach: Opportunistic, resilience: Blessed,  build: Attribute::Power,     habitat: Some(Habitat::River) },
        }
    }

    /// The archetype that dens on `habitat`; none in the open, where what
    /// lives wanders
    pub fn denning_on(habitat: Habitat) -> Option<Self> {
        Self::ALL.into_iter().find(|archetype| archetype.profile().habitat == Some(habitat))
    }

    /// The stem of its den's model, `models/den-<stem>-active.glb` and its
    /// cleared twin
    pub fn den_model(self) -> &'static str {
        match self {
            Self::Berserker => "berserker",
            Self::Juggernaut => "juggernaut",
            Self::Flanker => "flanker",
            Self::Defender => "defender",
            Self::Skirmisher => "skirmisher",
            Self::Ambusher => "ambusher",
        }
    }
}

/// The attributes of an NPC of `archetype` at `level`: the steps it holds
/// in the one attribute the archetype builds, up to the bare facet of that
/// attribute's commitment, none in a spectrum and none shifted. Past that
/// a level adds no step, and counts where it meets a foe.
pub fn calculate_enemy_attributes(
    level: u8,
    archetype: EnemyArchetype,
) -> ActorAttributes {
    let steps = ActorAttributes::held(level as u32).min(MARKS[3]) as i8;
    ActorAttributes::in_one(archetype.profile().build, steps).at_level(level as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_habitat_but_the_open_has_the_one_archetype_that_dens_on_it() {
        for habitat in Habitat::ALL {
            let denning: Vec<_> = EnemyArchetype::ALL.into_iter().filter(|archetype| archetype.profile().habitat == Some(habitat)).collect();
            assert_eq!(denning.len(), (habitat != Habitat::Open) as usize, "{habitat:?}");
            assert_eq!(EnemyArchetype::denning_on(habitat), denning.first().copied());
        }
    }

    #[test]
    fn no_two_archetypes_share_a_name_or_a_cycle() {
        for (i, a) in EnemyArchetype::ALL.into_iter().enumerate() {
            for b in &EnemyArchetype::ALL[i + 1..] {
                let (a, b) = (a.profile(), b.profile());
                assert_ne!(a.name, b.name);
                assert_ne!(a.cycle, b.cycle);
            }
        }
    }

    #[test]
    fn an_archetype_fights_by_blows_alone() {
        for archetype in EnemyArchetype::ALL {
            let cycle = archetype.profile().cycle;
            assert!(!cycle.is_empty() && cycle.iter().all(|blow| blow.kind() == crate::message::SkillKind::Blow), "{archetype:?}");
        }
    }

    #[test]
    fn an_archetype_builds_its_one_attribute_up_to_a_bare_facet() {
        for archetype in EnemyArchetype::ALL {
            let own = archetype.profile().build;
            let low = calculate_enemy_attributes(3, archetype);
            let high = calculate_enemy_attributes(30, archetype);
            for attribute in Attribute::ALL {
                assert_eq!(high.value(attribute) > 0, attribute == own, "{archetype:?} builds {own:?} alone");
            }
            assert!(high.value(own) > low.value(own), "a higher level holds more of it");
            assert_eq!(high.tier(own), 4, "{archetype:?} reaches the facet bare and stops");
            assert_eq!(calculate_enemy_attributes(20, archetype).value(own), high.value(own), "past the facet a level adds no step");
            assert_eq!((low.total_level(), high.total_level()), (3, 30));
        }
    }
}
