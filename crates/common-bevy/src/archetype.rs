//! The enemy archetypes: what each is drawn as, the one skill it holds,
//! and how an NPC of one spends the steps its level gives it.

use common::den::Habitat;

use crate::{
    commitment::MARKS,
    components::{entity_type::actor::{Approach, Resilience}, ActorAttributes, Attribute},
    message::AbilityType,
};

/// The enemy archetypes, each an Approach: one skill, and a build whose
/// one commitment that skill is played under.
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
    /// The skill it is known by, and the rest of its bar: any skills, of
    /// any Approach, as many as its build's Repertoire carries
    pub ability: AbilityType,
    pub rest: &'static [AbilityType],
    pub approach: Approach,
    pub resilience: Resilience,
    /// The attribute its build goes into, up to a bare facet of its
    /// commitment ([`calculate_enemy_attributes`])
    pub build: Attribute,
    /// The ground it dens on: a den site of this habitat is one of its
    pub habitat: Habitat,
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
            Self::Berserker  => Profile { name: "Wild Dog",      ability: Bite, rest: &[Bite, Flurry, Rush], approach: Direct,    resilience: Primal,   build: Attribute::Technique, habitat: Habitat::Open },
            Self::Juggernaut => Profile { name: "Juggernaut",    ability: Yank, rest: &[Maul],          approach: Binding,   resilience: Vital,    build: Attribute::Vitality, habitat: Habitat::Rock },
            Self::Flanker      => Profile { name: "Forest Sprite", ability: Backstab, rest: &[Sidestep], approach: Subversive,  resilience: Mental,   build: Attribute::Talent, habitat: Habitat::Woods },
            Self::Defender   => Profile { name: "Defender",      ability: Clash, rest: &[Reprisal],     approach: Vigilant,  resilience: Hardened, build: Attribute::Resolve, habitat: Habitat::Range },
            Self::Skirmisher => Profile { name: "Skirmisher",    ability: Graze, rest: &[Lunge],      approach: Fluid,     resilience: Shielded, build: Attribute::Knowledge, habitat: Habitat::Scrub },
            Self::Ambusher   => Profile { name: "Ambusher",      ability: Lurk, rest: &[Punish],   approach: Opportunistic, resilience: Blessed,  build: Attribute::Power, habitat: Habitat::River },
        }
    }

    /// The archetype that dens on `habitat`
    pub fn denning_on(habitat: Habitat) -> Self {
        Self::ALL.into_iter().find(|archetype| archetype.profile().habitat == habitat).unwrap_or_default()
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

impl EnemyArchetype {
    /// How near it comes to its foe to strike, in tiles: beside it for one
    /// with blows of its own, which reach no further
    pub fn reach(self) -> i32 {
        match self.profile().ability.kind() {
            crate::message::SkillKind::Blow => 1,
            _ => crate::components::AttackRange::default().0,
        }
    }

    /// The skills an NPC of it holds: blows of its own, which it strikes in
    /// this order round and round (`activation::Cycle`), or skills a player's
    /// bar may hold too, which its mind chooses among
    pub fn bar(self) -> Vec<AbilityType> {
        let profile = self.profile();
        std::iter::once(profile.ability).chain(profile.rest.iter().copied()).collect()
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
    fn every_habitat_has_the_one_archetype_that_dens_on_it() {
        for habitat in Habitat::ALL {
            let denning: Vec<_> = EnemyArchetype::ALL.into_iter().filter(|archetype| archetype.profile().habitat == habitat).collect();
            assert_eq!(denning.len(), 1, "{habitat:?}");
            assert_eq!(EnemyArchetype::denning_on(habitat), denning[0]);
        }
    }

    #[test]
    fn no_two_archetypes_share_a_name_or_a_skill() {
        for (i, a) in EnemyArchetype::ALL.into_iter().enumerate() {
            for b in &EnemyArchetype::ALL[i + 1..] {
                let (a, b) = (a.profile(), b.profile());
                assert_ne!(a.name, b.name);
                assert_ne!(a.ability, b.ability);
            }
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
            let profile = archetype.profile();
            assert_eq!(archetype.bar()[0], profile.ability);
            if profile.ability.kind() == crate::message::SkillKind::Blow {
                assert!(archetype.bar().iter().all(|ability| ability.kind() == crate::message::SkillKind::Blow), "{archetype:?} fights by its blows alone");
                continue;
            }
            let bar = crate::components::loadout::Loadout(std::array::from_fn(|key| archetype.bar().get(key).copied()));
            assert!(bar.fits(&crate::tuning::Tuning::DEFAULT, &high), "{archetype:?} carries its bar");
        }
    }
}
