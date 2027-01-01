pub mod activation;
pub mod ally_target;
pub mod behaviour;
pub mod behind;
pub mod entity_type;
pub mod equipment;
pub mod heading;
pub mod keybits;
pub mod loadout;
pub mod look;
pub mod movement_intent_state;
pub mod name;
pub mod position;
pub mod resources;
pub mod rune;
pub mod status;
pub mod target;

use bevy::prelude::*;
use qrz::Qrz;
use serde::{Deserialize, Serialize};
use crate::{gear::{Gear, Stat}, tuning::Tuning};

#[derive(Clone, Component, Copy, Debug, Default, Deref, DerefMut, Deserialize, Eq, PartialEq, Serialize)]
pub struct Loc(Qrz);

/// Where a player stands again when it falls: at the hearth it last
/// claimed. One with none returns to the haven.
#[derive(Clone, Component, Copy, Debug, Eq, PartialEq)]
pub struct Home(pub Qrz);

/// Where a player lives: the home it last claimed in a hub, which makes it
/// one of that hub's residents. Not where it returns ([`Home`]).
#[derive(Clone, Component, Copy, Debug, Eq, PartialEq)]
pub struct Lives(pub Qrz);

impl Loc {
    pub fn from_qrz(q: i32, r: i32, z: i32) -> Self {
        Loc(Qrz { q, r, z })
    }

    pub fn new(qrz: Qrz) -> Self {
        Loc(qrz)
    }

    /// Combat distance accounting for elevation.
    /// Single z-level differences are slopes (free), 2+ z-levels are cliffs
    /// that add their excess height to the distance.
    pub fn distance(&self, other: &Loc) -> i32 {
        let z_diff = (self.z - other.z).abs();
        self.flat_distance(other) + (z_diff - 1).max(0)
    }
}

#[cfg(test)]
mod loc_tests {
    use super::*;

    #[test]
    fn test_distance_slope_is_free() {
        // Single z-level = slope, no extra distance
        let a = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let b = Loc::new(Qrz { q: 5, r: 0, z: 1 });
        assert_eq!(a.distance(&b), 5, "slope adds no distance");
    }

    #[test]
    fn test_distance_cliff_adds_excess() {
        // z_diff=3, excess=2 above slope threshold
        let a = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let b = Loc::new(Qrz { q: 5, r: 0, z: 3 });
        assert_eq!(a.distance(&b), 7, "5 flat + (3-1) cliff = 7");
    }

    #[test]
    fn test_distance_symmetric() {
        let a = Loc::new(Qrz { q: 2, r: -1, z: 5 });
        let b = Loc::new(Qrz { q: -3, r: 4, z: 1 });
        assert_eq!(a.distance(&b), b.distance(&a));
    }
}

/// Whether an actor stands on what holds it up, and what it is doing if
/// not. A glide is a kind of being in the air, so landing ends one with
/// nothing to clear.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Air {
    #[default]
    Grounded,
    /// On the ground, winding up to jump: it goes on as on the ground, at
    /// `pace` hundredths of its pace, for the milliseconds `left`, and then,
    /// or at the edge it runs off before, rises for `rises`.
    Crouching { left: i16, pace: u8, rises: i16 },
    /// A jump's ascent, with the milliseconds of it left.
    Rising(i16),
    /// A fall, with its age in milliseconds, which its speed is read from:
    /// under nought it is on its way up from a bouncer, that long before
    /// its top ([`Air::thrown`]).
    Falling(i16),
    /// Under a glider: sinking at one rate and carried ahead.
    Gliding,
    /// On the ground, dashing along the bearing `way` for the milliseconds
    /// `left`, whatever its keys and whichever way it faces, until that is
    /// up or the ground is.
    Dashing { left: i16, way: heading::Heading },
    /// Stretched across a gap it is too long to have to jump: it goes on as
    /// on the ground to the edge, and from there, `over` it, as level as
    /// before but for the thousandths of a unit it `rises` in each it goes,
    /// until there is ground under it a walk from there.
    Striding { rises: i16, over: bool },
}

impl Air {
    /// Whether it is on the ground with no jump begun.
    pub fn grounded(self) -> bool {
        matches!(self, Air::Grounded | Air::Dashing { .. })
    }

    /// Whether it is off the ground, or bound to leave it: a jump is gone
    /// through with from its crouch on.
    pub fn airborne(self) -> bool {
        !self.grounded()
    }

    /// Whether the ground holds it up, a jump begun or not.
    pub fn held_up(self) -> bool {
        matches!(self, Air::Grounded | Air::Crouching { .. } | Air::Dashing { .. } | Air::Striding { over: false, .. })
    }

    /// Whether a bouncer has thrown it and it is still on its way up.
    pub fn thrown(self) -> bool {
        matches!(self, Air::Falling(..0))
    }

    /// The same of one that holds itself up no more, struck down: under no
    /// glider, winding up no jump and dashing nowhere.
    pub fn let_go(self) -> Air {
        match self {
            Air::Gliding => Air::Falling(0),
            Air::Crouching { .. } | Air::Dashing { .. } => Air::Grounded,
            air => air,
        }
    }

    /// Whether `other` is the same kind of state, whatever its clock reads.
    pub fn same_kind(self, other: Air) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

/// An actor's air state: `state` the authority's, `step` what is drawn,
/// which for the local player has its open inputs played.
#[derive(Clone, Component, Copy, Debug, Default)]
pub struct AirTime {
    pub state: Air,
    pub step: Air,
}

/// A player's turn state, confirmed with the position: the heading, the
/// milliseconds since it last stepped, saturating at `movement::TURN_RESTED_MS`,
/// the bearing its trunk lies along behind it (`movement::trailed`), in
/// radians clockwise from north, the heading's own for a body on two legs,
/// and the milliseconds the sprint it is at outlasts having no way to go
/// (`movement::SPRINT_LAPSE_MS`), none for one that does not sprint; and the
/// speed it carries (`common::mount`), none where what it rides has no momentum.
/// Server authority, mirrored into `Heading` for everything that reads the
/// facing; the local player replays its open inputs from it into `Heading`.
#[derive(Clone, Component, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Turn {
    pub heading: heading::Heading,
    pub since_step_ms: u16,
    pub trunk: f32,
    pub sprint_ms: u16,
    pub carry: common::mount::Carry,
}

impl Default for Turn {
    /// Rested: the first press steps at once, at any pace.
    fn default() -> Self {
        Turn { heading: heading::Heading::default(), since_step_ms: crate::systems::movement::TURN_RESTED_MS, trunk: 0.0, sprint_ms: 0, carry: default() }
    }
}

/// The mounts a player's character has unlocked, in the order it did. Server
/// authority, sent to its owner alone.
#[derive(Clone, Component, Debug, Deserialize, PartialEq, Serialize)]
pub struct Mounts(pub Vec<common::mount::Kind>);

impl Default for Mounts {
    /// What every character begins with.
    fn default() -> Self {
        Mounts(vec![common::mount::Kind::Horse, common::mount::Kind::Glider])
    }
}

/// The experience a player has toward its next level, in points: what its last
/// level took is spent. Server authority, sent to its owner alone.
#[derive(Clone, Component, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Experience(pub u32);

impl Experience {
    /// The level a player's rise ends at
    pub const CAP: u32 = 30;

    /// The points the level after `level` takes, by its square
    /// (`Setting::LevelExperience`): what a kill pays grows with its level too, so
    /// each level is so many kills more than the last. None at the last.
    pub fn needed(level: u32, settings: &crate::settings::Settings) -> Option<u32> {
        (level < Self::CAP).then(|| (level * level).max(1) * settings.get(common::settings::Setting::LevelExperience) as u32)
    }
}

#[derive(Clone, Component, Copy, Default)]
#[require(status::Status)]
pub struct Actor;

/// The six attributes, two to an axis: the innate one on the left, the
/// trained one on the right. Each is read three ways
/// ([`ActorAttributes`]): an absolute from its reach, a contest from its
/// share, and a commitment from its share in tiers
/// (`crate::commitment`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Attribute {
    Vitality,
    Knowledge,
    Power,
    Technique,
    Talent,
    Resolve,
}

impl Attribute {
    /// Each, in the order the axes pair them
    pub const ALL: [Attribute; 6] = [
        Attribute::Vitality, Attribute::Knowledge, Attribute::Power,
        Attribute::Technique, Attribute::Talent, Attribute::Resolve,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Attribute::Vitality => "Vitality",
            Attribute::Knowledge => "Knowledge",
            Attribute::Power => "Power",
            Attribute::Technique => "Technique",
            Attribute::Talent => "Talent",
            Attribute::Resolve => "Resolve",
        }
    }

    /// The name of its absolute, the stat that reads its reach
    pub fn absolute(self) -> &'static str {
        match self {
            Attribute::Vitality => "Constitution",
            Attribute::Knowledge => "Repertoire",
            Attribute::Power => "Force",
            Attribute::Technique => "Grasp",
            Attribute::Talent => "Reserve",
            Attribute::Resolve => "Composure",
        }
    }

    /// The name of its contest, the stat that weighs its share against a
    /// foe's [`Attribute::contests`]
    pub fn contest(self) -> &'static str {
        match self {
            Attribute::Vitality => "Toughness",
            Attribute::Knowledge => "Study",
            Attribute::Power => "Impact",
            Attribute::Technique => "Practice",
            Attribute::Talent => "Intuition",
            Attribute::Resolve => "Focus",
        }
    }

    /// The attribute its contest is weighed against: Practice against
    /// Toughness, Impact against Focus, Intuition against Study
    pub fn contests(self) -> Attribute {
        match self {
            Attribute::Vitality => Attribute::Technique,
            Attribute::Technique => Attribute::Vitality,
            Attribute::Power => Attribute::Resolve,
            Attribute::Resolve => Attribute::Power,
            Attribute::Talent => Attribute::Knowledge,
            Attribute::Knowledge => Attribute::Talent,
        }
    }
}

/// One axis of opposed attributes, as the steps of the build put into it.
/// `axis` commits to one of the two: negative the left, positive the right.
/// `spectrum` reaches both. `shift` leans the spectrum from the side the
/// axis committed to toward the other, as far as the spectrum goes; a pair
/// with no axis has no side to lean from, so it never shifts.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Pair {
    pub axis: i8,
    pub spectrum: i8,
    pub shift: i8,
}

/// Which attribute of a [`Pair`]: the one a negative axis commits to, or
/// the one a positive axis does
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum End {
    Left = -1,
    Right = 1,
}

impl Pair {
    /// What a step of axis gives the attribute it commits to, in halves of
    /// a percent of the whole build: 4%
    pub const AXIS: i16 = 8;
    /// What a step of spectrum gives the committed attribute, and what a
    /// step of shift moves from it to the other: 3%
    const SPECTRUM: i16 = 6;
    /// What a step of spectrum gives each attribute of a pair with no axis: 1.5%
    const BALANCED: i16 = 3;

    pub fn new(axis: i8, spectrum: i8, shift: i8) -> Self {
        Self { axis, spectrum: spectrum.max(0), shift }
    }

    /// The steps put into the pair; a shift costs none
    pub fn steps(self) -> u32 {
        self.axis.unsigned_abs() as u32 + self.spectrum.max(0) as u32
    }

    fn committed_to(self, side: End) -> bool {
        self.axis.signum() == side as i8
    }

    /// What the attribute on `side` is worth now: on the committed side the
    /// axis and the spectrum, less what is shifted away; on the other, what
    /// is shifted to it; with no axis, the spectrum at its balanced rate.
    fn value(self, side: End) -> u16 {
        let spectrum = self.spectrum.max(0) as i16;
        let shifted = self.shift as i16 * side as i16 * Self::SPECTRUM;
        if self.axis == 0 {
            (spectrum * Self::BALANCED) as u16
        } else if self.committed_to(side) {
            (self.axis.unsigned_abs() as i16 * Self::AXIS + spectrum * Self::SPECTRUM + shifted).max(0) as u16
        } else {
            shifted.max(0) as u16
        }
    }

    /// The most the attribute on `side` can be worth under any shift
    fn reach(self, side: End) -> u16 {
        let spectrum = self.spectrum.max(0) as u16;
        if self.axis == 0 {
            spectrum * Self::BALANCED as u16
        } else if self.committed_to(side) {
            self.axis.unsigned_abs() as u16 * Self::AXIS as u16 + spectrum * Self::SPECTRUM as u16
        } else {
            spectrum * Self::SPECTRUM as u16
        }
    }

    /// Shifts as far toward `shift` as the pair allows: away from the
    /// committed side only, no further than the spectrum, and not at all
    /// with no axis.
    pub fn set_shift(&mut self, shift: i8) {
        let most = self.spectrum.max(0);
        self.shift = match self.axis.signum() {
            0 => 0,
            1 => shift.clamp(-most, 0),
            _ => shift.clamp(0, most),
        };
    }
}

/// What an actor has put its build's steps into: three axes of opposed
/// attributes, Vitality and Knowledge, Power and Technique, Talent and
/// Resolve. Every value an actor fights with is read from these through
/// the methods here, each out of the whole build ([`Self::ceiling`]),
/// never of the level:
///
/// - an **absolute** reads the attribute's reach, its share with the shift
///   turned fully its way, so a shift never moves it and both ends of a
///   spectrum hold theirs at once;
/// - a **contest** reads the attribute's share as it is shifted now
///   (`damage::contest`);
/// - a **commitment** reads that share in tiers (`crate::commitment`).
///
/// What its actor wears adds to its stats here and to no share ([`Gear`]), so a
/// piece neither reaches a rung nor fills a build out.
#[derive(Clone, Component, Copy, Debug, Default, Deserialize, Serialize)]
#[require(status::Status, activation::Activating, activation::Recharges, activation::Effort)]
pub struct ActorAttributes {
    vitality_knowledge: Pair,
    power_technique: Pair,
    talent_resolve: Pair,
    /// The actor's level, which a respec never changes: it holds a step of
    /// the build for each, up to [`Self::STEPS`]
    level: u32,
    /// What its actor wears gives it, worked out as that or its level changes
    /// ([`Self::geared`]) and kept nowhere
    #[serde(default)]
    gear: Gear,
}

impl ActorAttributes {
    /// The steps a whole build holds: a character gains one a level up to
    /// it, and from then on a level leaves every share as it was
    pub const STEPS: u32 = 25;

    /// An actor's attributes from the steps in each axis: axis, spectrum
    /// and shift of Vitality ↔ Knowledge, of Power ↔ Technique, then of
    /// Talent ↔ Resolve. A shift is taken as given, unclamped. Its level
    /// is the steps these put in ([`Self::at_level`] for a higher one).
    pub fn new(
        vitality_knowledge_axis: i8,
        vitality_knowledge_spectrum: i8,
        vitality_knowledge_shift: i8,
        power_technique_axis: i8,
        power_technique_spectrum: i8,
        power_technique_shift: i8,
        talent_resolve_axis: i8,
        talent_resolve_spectrum: i8,
        talent_resolve_shift: i8,
    ) -> Self {
        let pairs = [
            Pair::new(vitality_knowledge_axis, vitality_knowledge_spectrum, vitality_knowledge_shift),
            Pair::new(power_technique_axis, power_technique_spectrum, power_technique_shift),
            Pair::new(talent_resolve_axis, talent_resolve_spectrum, talent_resolve_shift),
        ];
        let [vitality_knowledge, power_technique, talent_resolve] = pairs;
        Self { vitality_knowledge, power_technique, talent_resolve, level: Self::invested(&pairs), gear: Gear::default() }
    }

    /// A build of `steps` axis steps in `attribute` and nothing else, at
    /// the level those steps make
    pub fn in_one(attribute: Attribute, steps: i8) -> Self {
        let (index, sign) = match attribute {
            Attribute::Vitality => (0, -1),
            Attribute::Knowledge => (0, 1),
            Attribute::Power => (1, -1),
            Attribute::Technique => (1, 1),
            Attribute::Talent => (2, -1),
            Attribute::Resolve => (2, 1),
        };
        let mut axes = [0i8; 3];
        axes[index] = sign * steps.max(0);
        Self::new(axes[0], 0, 0, axes[1], 0, 0, axes[2], 0, 0)
    }

    /// The same build at `level`, never below the steps it places
    pub fn at_level(self, level: u32) -> Self {
        Self { level: level.max(Self::invested(&self.pairs())), ..self }
    }

    /// The same build in `worn`, or in nothing
    pub fn geared(self, tuning: &Tuning, worn: Option<&equipment::Equipment>) -> Self {
        self.with_gear(worn.map_or(Gear::default(), |worn| Gear::of(tuning, worn, self.level)))
    }

    /// The same build given `gear` by what it wears
    pub fn with_gear(self, gear: Gear) -> Self {
        Self { gear, ..self }
    }

    /// What its actor wears gives it
    pub fn gear(&self) -> &Gear {
        &self.gear
    }

    /// The steps an actor of `level` holds: one a level, up to [`Self::STEPS`]
    pub fn held(level: u32) -> u32 {
        level.min(Self::STEPS)
    }

    pub fn vitality_knowledge_axis(&self) -> i8 { self.vitality_knowledge.axis }
    pub fn vitality_knowledge_spectrum(&self) -> i8 { self.vitality_knowledge.spectrum }
    pub fn vitality_knowledge_shift(&self) -> i8 { self.vitality_knowledge.shift }

    pub fn power_technique_axis(&self) -> i8 { self.power_technique.axis }
    pub fn power_technique_spectrum(&self) -> i8 { self.power_technique.spectrum }
    pub fn power_technique_shift(&self) -> i8 { self.power_technique.shift }

    pub fn talent_resolve_axis(&self) -> i8 { self.talent_resolve.axis }
    pub fn talent_resolve_spectrum(&self) -> i8 { self.talent_resolve.spectrum }
    pub fn talent_resolve_shift(&self) -> i8 { self.talent_resolve.shift }

    pub fn set_vitality_knowledge_shift(&mut self, shift: i8) { self.vitality_knowledge.set_shift(shift) }
    pub fn set_power_technique_shift(&mut self, shift: i8) { self.power_technique.set_shift(shift) }
    pub fn set_talent_resolve_shift(&mut self, shift: i8) { self.talent_resolve.set_shift(shift) }

    /// The three axes: Vitality ↔ Knowledge, Power ↔ Technique, Talent ↔ Resolve
    pub fn pairs(&self) -> [Pair; 3] {
        [self.vitality_knowledge, self.power_technique, self.talent_resolve]
    }

    /// The steps `pairs` put in
    pub fn invested(pairs: &[Pair; 3]) -> u32 {
        pairs.iter().map(|pair| pair.steps()).sum()
    }

    /// The steps an actor of `level` holds that `pairs` leaves unplaced
    pub fn unplaced(pairs: &[Pair; 3], level: u32) -> u32 {
        Self::held(level).saturating_sub(Self::invested(pairs))
    }

    /// Whether `pairs` is a draft an actor of `level` may hold: no more
    /// steps than it holds ([`Self::held`]), and no spectrum below nothing.
    /// A respec it takes has placed every one (`is_complete`).
    pub fn fits(pairs: &[Pair; 3], level: u32) -> bool {
        pairs.iter().all(|pair| pair.spectrum >= 0) && Self::invested(pairs) <= Self::held(level)
    }

    /// Whether `pairs` is a respec an actor of `level` may take: a draft
    /// that `fits` and places every step it holds.
    pub fn is_complete(pairs: &[Pair; 3], level: u32) -> bool {
        Self::fits(pairs, level) && Self::invested(pairs) == Self::held(level)
    }

    /// Takes a whole respec, or lays a draft over a copy to show it: each
    /// pair's axis and spectrum as given, its shift as far as the pair
    /// allows, and the level as it was.
    pub fn apply_respec(&mut self, pairs: [Pair; 3]) {
        for (own, respec) in [&mut self.vitality_knowledge, &mut self.power_technique, &mut self.talent_resolve].into_iter().zip(pairs) {
            *own = Pair::new(respec.axis, respec.spectrum, 0);
            own.set_shift(respec.shift);
        }
    }

    fn pair(&self, attribute: Attribute) -> (Pair, End) {
        match attribute {
            Attribute::Vitality => (self.vitality_knowledge, End::Left),
            Attribute::Knowledge => (self.vitality_knowledge, End::Right),
            Attribute::Power => (self.power_technique, End::Left),
            Attribute::Technique => (self.power_technique, End::Right),
            Attribute::Talent => (self.talent_resolve, End::Left),
            Attribute::Resolve => (self.talent_resolve, End::Right),
        }
    }

    /// What `attribute` is worth as it is shifted now, in halves of a
    /// percent of the whole build
    pub fn value(&self, attribute: Attribute) -> u16 {
        let (pair, end) = self.pair(attribute);
        pair.value(end)
    }

    /// The most `attribute` can be worth under any shift
    pub fn reach(&self, attribute: Attribute) -> u16 {
        let (pair, end) = self.pair(attribute);
        pair.reach(end)
    }

    /// The whole build, every step in one axis: what every share is out of,
    /// the same at every level
    pub fn ceiling(&self) -> u32 {
        Self::STEPS * Pair::AXIS as u32
    }

    /// `attribute`'s share of the whole build as it is shifted now, 0 to
    /// 1: what its commitment reads, and its contest beside what is worn
    /// ([`Self::contest`])
    pub fn share(&self, attribute: Attribute) -> f32 {
        (self.value(attribute) as f32 / self.ceiling() as f32).min(1.0)
    }

    /// What `attribute` brings to its contest: its share, and what is worn for
    /// that contest as so much more of one
    pub fn contest(&self, tuning: &Tuning, attribute: Attribute) -> f32 {
        self.share(attribute) + self.gear.adds(tuning, Stat::contest_of(attribute))
    }

    /// `attribute`'s reach as a share of the whole build, 0 to 1: what its
    /// absolute reads, the same wherever the shift sits
    pub fn reach_share(&self, attribute: Attribute) -> f32 {
        (self.reach(attribute) as f32 / self.ceiling() as f32).min(1.0)
    }

    // Each attribute by name, and the most any shift could make it

    pub fn vitality(&self) -> u16 { self.value(Attribute::Vitality) }
    pub fn knowledge(&self) -> u16 { self.value(Attribute::Knowledge) }
    pub fn power(&self) -> u16 { self.value(Attribute::Power) }
    pub fn technique(&self) -> u16 { self.value(Attribute::Technique) }
    pub fn talent(&self) -> u16 { self.value(Attribute::Talent) }
    pub fn resolve(&self) -> u16 { self.value(Attribute::Resolve) }

    pub fn vitality_reach(&self) -> u16 { self.reach(Attribute::Vitality) }
    pub fn knowledge_reach(&self) -> u16 { self.reach(Attribute::Knowledge) }
    pub fn power_reach(&self) -> u16 { self.reach(Attribute::Power) }
    pub fn technique_reach(&self) -> u16 { self.reach(Attribute::Technique) }
    pub fn talent_reach(&self) -> u16 { self.reach(Attribute::Talent) }
    pub fn resolve_reach(&self) -> u16 { self.reach(Attribute::Resolve) }

    // The six absolutes, each a base every build has and what its
    // attribute's reach adds, the same at every level

    /// Constitution, Vitality's, which is max health: `Tuning::base_health`,
    /// up to `Tuning::health_depth` more for a build whose whole reach is
    /// Vitality
    pub fn constitution(&self, tuning: &Tuning) -> f32 {
        tuning.base_health * (1.0 + tuning.health_depth * self.reach_share(Attribute::Vitality)) + self.gear.adds(tuning, Stat::Constitution)
    }

    pub fn max_health(&self, tuning: &Tuning) -> f32 {
        self.constitution(tuning)
    }

    /// Repertoire, Knowledge's: the load of skills a bar may hold
    /// (`Tuning::load`), `Tuning::repertoire_base` and up to
    /// `Tuning::repertoire_depth` more
    pub fn repertoire(&self, tuning: &Tuning) -> f32 {
        tuning.repertoire_base + tuning.repertoire_depth * self.reach_share(Attribute::Knowledge) + self.gear.adds(tuning, Stat::Repertoire)
    }

    /// Force, Power's: what every hit's damage is multiplied by, up to
    /// `Tuning::force` more
    pub fn force(&self, tuning: &Tuning) -> f32 {
        1.0 + tuning.force * self.reach_share(Attribute::Power) + self.gear.adds(tuning, Stat::Force)
    }

    /// Grasp, Technique's: what the length of every effect its hits lay on
    /// a foe is multiplied by, up to `Tuning::grasp` longer
    pub fn grasp(&self, tuning: &Tuning) -> f32 {
        1.0 + tuning.grasp * self.reach_share(Attribute::Technique) + self.gear.adds(tuning, Stat::Grasp)
    }

    /// Reserve, Talent's, which is the endurance pool:
    /// `Tuning::endurance_pool`, up to `Tuning::endurance_depth` deeper
    pub fn reserve(&self, tuning: &Tuning) -> f32 {
        tuning.endurance_pool * (1.0 + tuning.endurance_depth * self.reach_share(Attribute::Talent)) + self.gear.adds(tuning, Stat::Reserve)
    }

    pub fn max_endurance(&self, tuning: &Tuning) -> f32 {
        self.reserve(tuning)
    }

    /// Composure, Resolve's: the share of every blow's and every wound
    /// tick's damage it is spared with its pool `fullness` full, 0 to 1,
    /// evenly less as the pool empties: up to `Tuning::composure` of it, and
    /// of what that lets by, less the more is worn for it: each piece so much
    /// longer to live, as health is, or the last of them would be worth all the
    /// others
    pub fn composure(&self, tuning: &Tuning, fullness: f32) -> f32 {
        let fullness = fullness.clamp(0.0, 1.0);
        let built = tuning.composure * self.reach_share(Attribute::Resolve) * fullness;
        1.0 - (1.0 - built) / (1.0 + self.gear.adds(tuning, Stat::Composure) * fullness)
    }

    // The three no build gives, each nothing with nothing worn

    /// Haste: how many times as quickly its blows and skills complete, and it
    /// is ready again behind a blow
    pub fn haste(&self, tuning: &Tuning) -> f32 {
        1.0 + self.gear.adds(tuning, Stat::Haste)
    }

    /// Precision: the chance a hit of its is critical (`Tuning::critical`)
    pub fn precision(&self, tuning: &Tuning) -> f32 {
        self.gear.adds(tuning, Stat::Precision).min(1.0)
    }

    /// Recovery: how many times as fast its pool refills
    pub fn recovery(&self, tuning: &Tuning) -> f32 {
        1.0 + self.gear.adds(tuning, Stat::Recovery)
    }

    /// Seconds `ability` takes it to complete: what it is authored at, sooner by
    /// Haste. A parry is no quicker over: that is how long it is up.
    pub fn activation(&self, tuning: &Tuning, ability: crate::message::AbilityType) -> f32 {
        let authored = tuning.activation(ability);
        if ability == crate::message::AbilityType::Parry { authored } else { authored / self.haste(tuning) }
    }

    /// The share of its rest a blow is rested from, where Intuition against
    /// Study went `edge` its way, sooner by Haste
    pub fn rests(&self, tuning: &Tuning, edge: f32) -> f32 {
        crate::systems::combat::damage::rests(tuning, edge) / self.haste(tuning)
    }

    /// The actor's level, whether or not a draft laid over it has placed
    /// every step it holds
    pub fn total_level(&self) -> u32 {
        self.level
    }

    /// Movement speed: the same for every actor, no attribute governing it
    pub fn movement_speed(&self) -> f32 {
        crate::systems::movement::MOVEMENT_SPEED
    }

    /// The potency every actor has, the same at every level: what a skill's
    /// damage is a share of. Level counts where a blow
    /// lands (`damage::level_factor`).
    pub fn base_potency(&self, tuning: &Tuning) -> f32 {
        tuning.potency_base
    }
}

/// `whole` tiles as a count a move or a drag covers, never less than one
pub fn tiles(whole: f32) -> usize {
    whole.round().max(1.0) as usize
}

/// How near an actor comes to its foe to strike, in hex tiles: 2, so a
/// player's lands on a target a step away as well as one beside it, and
/// [`AttackRange::CREATURE`] for a wild creature, which stops for a blow that
/// reaches further.
#[derive(Clone, Component, Copy, Debug)]
pub struct AttackRange(pub i32);

impl AttackRange {
    /// A wild creature comes up to beside its foe
    pub const CREATURE: Self = Self(1);
}

impl Default for AttackRange {
    fn default() -> Self {
        Self(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_in(attribute: Attribute, steps: i8) -> ActorAttributes {
        ActorAttributes::in_one(attribute, steps)
    }

    #[test]
    fn a_share_rises_evenly_to_whole() {
        let share = |steps: i8| all_in(Attribute::Power, steps).share(Attribute::Power);
        assert_eq!(share(0), 0.0, "none invested, none of the build");
        assert_eq!(share(10) - share(5), share(5) - share(0), "each step adds as much as the last");
        assert_eq!(share(ActorAttributes::STEPS as i8), 1.0, "the whole build in the attribute is whole");
    }

    #[test]
    fn each_absolute_grows_with_its_own_attribute_and_no_other() {
        let tuning = Tuning::DEFAULT;
        let plain = ActorAttributes::default();
        let reads: [(Attribute, fn(&ActorAttributes, &Tuning) -> f32); 6] = [
            (Attribute::Vitality, |attrs, tuning| attrs.max_health(tuning)),
            (Attribute::Knowledge, |attrs, tuning| attrs.repertoire(tuning)),
            (Attribute::Power, |attrs, tuning| attrs.force(tuning)),
            (Attribute::Technique, |attrs, tuning| attrs.grasp(tuning)),
            (Attribute::Talent, |attrs, tuning| attrs.max_endurance(tuning)),
            (Attribute::Resolve, |attrs, tuning| attrs.composure(tuning, 1.0)),
        ];
        for (own, read) in reads {
            for other in Attribute::ALL {
                let built = all_in(other, 10);
                if other == own {
                    assert!(read(&built, &tuning) > read(&plain, &tuning), "{own:?} raises its absolute");
                } else {
                    assert_eq!(read(&built, &tuning), read(&plain, &tuning), "{other:?} leaves {own:?}'s alone");
                }
            }
        }
        assert_eq!(plain.max_health(&tuning), tuning.base_health, "nothing invested, the base");
        assert_eq!(plain.max_endurance(&tuning), tuning.endurance_pool);
        assert_eq!(plain.repertoire(&tuning), tuning.repertoire_base);
    }

    #[test]
    fn an_absolute_reads_the_reach_and_a_shift_never_moves_it() {
        let tuning = Tuning::DEFAULT;
        let mut swung = ActorAttributes::new(-1, 6, 0, 0, 0, 0, 0, 0, 0);
        let (health, load) = (swung.max_health(&tuning), swung.repertoire(&tuning));
        assert!(load > ActorAttributes::default().repertoire(&tuning), "the far end holds its absolute unshifted");
        let near = swung.share(Attribute::Vitality);
        swung.set_vitality_knowledge_shift(6);
        assert!(swung.share(Attribute::Vitality) < near && swung.share(Attribute::Knowledge) > 0.0, "the shift moves the share");
        assert_eq!((swung.max_health(&tuning), swung.repertoire(&tuning)), (health, load), "and neither absolute");
    }

    #[test]
    fn composure_spares_less_as_the_pool_empties() {
        let tuning = Tuning::DEFAULT;
        let resolute = all_in(Attribute::Resolve, 10);
        assert!(resolute.composure(&tuning, 1.0) > resolute.composure(&tuning, 0.5));
        assert_eq!(resolute.composure(&tuning, 0.0), 0.0, "an empty pool guards nothing");
    }

    #[test]
    fn force_strengthens_every_hit_of_the_powerful_alone() {
        let tuning = Tuning::DEFAULT;
        assert!(all_in(Attribute::Power, 10).force(&tuning) > 1.0);
        assert_eq!(all_in(Attribute::Vitality, 10).force(&tuning), 1.0);
    }

    /// Every stat a piece may give moves one number of its wearer's and moves no
    /// share, so gear neither reaches a rung nor fills a build out.
    #[test]
    fn what_is_worn_moves_its_own_stat_and_no_attribute() {
        let tuning = Tuning::DEFAULT;
        let reads: [(Stat, fn(&ActorAttributes, &Tuning) -> f32); 15] = [
            (Stat::Constitution, |attrs, tuning| attrs.constitution(tuning)),
            (Stat::Toughness, |attrs, tuning| attrs.contest(tuning, Attribute::Vitality)),
            (Stat::Repertoire, |attrs, tuning| attrs.repertoire(tuning)),
            (Stat::Study, |attrs, tuning| attrs.contest(tuning, Attribute::Knowledge)),
            (Stat::Force, |attrs, tuning| attrs.force(tuning)),
            (Stat::Impact, |attrs, tuning| attrs.contest(tuning, Attribute::Power)),
            (Stat::Grasp, |attrs, tuning| attrs.grasp(tuning)),
            (Stat::Practice, |attrs, tuning| attrs.contest(tuning, Attribute::Technique)),
            (Stat::Reserve, |attrs, tuning| attrs.reserve(tuning)),
            (Stat::Intuition, |attrs, tuning| attrs.contest(tuning, Attribute::Talent)),
            (Stat::Composure, |attrs, tuning| attrs.composure(tuning, 1.0)),
            (Stat::Focus, |attrs, tuning| attrs.contest(tuning, Attribute::Resolve)),
            (Stat::Haste, |attrs, tuning| attrs.haste(tuning)),
            (Stat::Precision, |attrs, tuning| attrs.precision(tuning)),
            (Stat::Recovery, |attrs, tuning| attrs.recovery(tuning)),
        ];
        let bare = all_in(Attribute::Power, 4).at_level(20);
        for own in Stat::ALL {
            let geared = bare.with_gear([(own, 1.0)].into_iter().collect());
            for (stat, read) in reads {
                let (with, without) = (read(&geared, &tuning), read(&bare, &tuning));
                assert!(if stat == own { with > without } else { with == without }, "{own:?} worn, {stat:?} goes from {without} to {with}");
            }
            assert!(Attribute::ALL.into_iter().all(|attribute| geared.share(attribute) == bare.share(attribute) && geared.tier(attribute) == bare.tier(attribute)));
            assert_eq!(geared.geared(&tuning, None).gear(), bare.gear(), "taken off, nothing of it is left");
        }
    }

    /// Haste has a blow over sooner, and the rest behind it, and a parry up no
    /// less long.
    #[test]
    fn haste_quickens_a_blow_and_no_parry() {
        use crate::message::AbilityType;
        let tuning = Tuning::DEFAULT;
        let (bare, quick) = (ActorAttributes::default(), ActorAttributes::default().with_gear([(Stat::Haste, 1.0)].into_iter().collect()));
        assert!(quick.activation(&tuning, AbilityType::Cut) < bare.activation(&tuning, AbilityType::Cut));
        assert!(quick.rests(&tuning, 0.0) < bare.rests(&tuning, 0.0));
        assert_eq!(quick.activation(&tuning, AbilityType::Parry), bare.activation(&tuning, AbilityType::Parry));
    }

    #[test]
    fn a_character_holds_a_step_a_level_up_to_a_whole_build() {
        assert_eq!(ActorAttributes::held(10), 10);
        assert_eq!(ActorAttributes::held(30), ActorAttributes::STEPS);
        let pure = |level: u32| all_in(Attribute::Power, ActorAttributes::held(level) as i8).at_level(level);
        assert_eq!(pure(30).power(), pure(25).power(), "past 25 a level leaves every share as it was");
        assert!(pure(25).power() > pure(10).power(), "and up to it each level adds a step");
        assert_eq!(pure(30).total_level(), 30);
        assert!(ActorAttributes::is_complete(&pure(30).pairs(), 30), "a whole build is all a level-30 places");
    }

    // Shift is constrained by axis direction: only toward the side without the axis

    #[test]
    fn test_shift_constrained_when_axis_on_right() {
        let mut attrs = ActorAttributes::new(0, 0, 0, 5, 5, 0, 0, 0, 0);
        attrs.set_power_technique_shift(3);
        assert_eq!(attrs.power_technique_shift(), 0, "Positive shift should clamp to 0 when axis on right");
        attrs.set_power_technique_shift(-3);
        assert_eq!(attrs.power_technique_shift(), -3, "Negative shift should work when axis on right");
        attrs.set_power_technique_shift(-10);
        assert_eq!(attrs.power_technique_shift(), -5, "Shift should clamp to -spectrum");
    }

    #[test]
    fn test_shift_constrained_when_axis_on_left() {
        let mut attrs = ActorAttributes::new(0, 0, 0, -5, 5, 0, 0, 0, 0);
        attrs.set_power_technique_shift(-3);
        assert_eq!(attrs.power_technique_shift(), 0, "Negative shift should clamp to 0 when axis on left");
        attrs.set_power_technique_shift(3);
        assert_eq!(attrs.power_technique_shift(), 3, "Positive shift should work when axis on left");
        attrs.set_power_technique_shift(10);
        assert_eq!(attrs.power_technique_shift(), 5, "Shift should clamp to +spectrum");
    }

    #[test]
    fn a_respec_fits_within_the_level_and_leans_no_further_than_its_pair_allows() {
        let level = 10;
        let spent = [Pair::new(-6, 2, 0), Pair::new(0, 1, 0), Pair::new(1, 0, 0)];
        assert!(ActorAttributes::fits(&spent, level));
        assert!(!ActorAttributes::fits(&[Pair::new(-6, 2, 0), Pair::new(0, 2, 0), Pair::new(1, 0, 0)], level), "a level too many");
        assert!(!ActorAttributes::fits(&[Pair { axis: 0, spectrum: -1, shift: 0 }, Pair::default(), Pair::default()], level), "a spectrum below nothing");

        assert!(ActorAttributes::is_complete(&spent, level));
        assert!(!ActorAttributes::is_complete(&[Pair::new(-6, 1, 0), Pair::new(0, 1, 0), Pair::new(1, 0, 0)], level), "a level left unplaced");

        let mut attrs = ActorAttributes::new(10, 0, 0, 0, 0, 0, 0, 0, 0);
        attrs.apply_respec([Pair::new(-6, 2, 5), Pair::new(0, 1, 1), Pair::new(1, 0, -3)]);
        assert_eq!(attrs.pairs(), [Pair::new(-6, 2, 2), Pair::new(0, 1, 0), Pair::new(1, 0, 0)], "each shift as far as its pair allows");
        assert_eq!(attrs.total_level(), level);
    }

    #[test]
    fn a_draft_keeps_the_level_whatever_it_takes_out_of_a_pair() {
        let attrs = ActorAttributes::new(-3, 0, 0, 7, 0, 0, 0, 0, 0);
        let mut draft = attrs;
        draft.apply_respec([Pair::new(-3, 0, 0), Pair::new(2, 0, 0), Pair::default()]);
        assert_eq!(draft.total_level(), attrs.total_level(), "levels taken out of one pair are still the actor's");
        assert_eq!(draft.vitality(), attrs.vitality(), "Vitality untouched, its value holds");
    }
}
