//! Commitment: what an attribute's share of the build gives beyond its
//! absolute and its contest, a ladder of eight tiers marked in steps into
//! the attribute ([`MARKS`]). Three tiers are rungs, each a rule of its
//! own: the core, the facet and the capstone. Every other tier strengthens
//! the rung last reached and that one alone, so a rung's strength is how
//! many of its own tiers are held ([`Rungs`]).
//!
//! A commitment reads its attribute's share as it is shifted now
//! (`ActorAttributes::share`), so a shift moves it. What each rung does
//! lives where it acts; this is the one rule for which are held.

use crate::{
    components::{ActorAttributes, Attribute, Pair},
    tuning::Tuning,
};

/// The six commitments, one to an attribute.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Commitment {
    /// Vitality's: at an empty pool, health pays for skills
    Exertion,
    /// Knowledge's: skills are stronger the more skill load is recharging
    Orchestration,
    /// Power's: the longer a skill winds up, the stronger it is
    Momentum,
    /// Technique's: a skill is queued behind the one under way
    Cadence,
    /// Talent's: skills are activated on the move
    Flow,
    /// Resolve's: part of a heavy hit becomes a wound its own hits wear away
    Grit,
}

impl Commitment {
    pub const ALL: [Commitment; 6] = [
        Commitment::Exertion, Commitment::Orchestration, Commitment::Momentum,
        Commitment::Cadence, Commitment::Flow, Commitment::Grit,
    ];

    /// The attribute whose share it reads
    pub fn attribute(self) -> Attribute {
        match self {
            Commitment::Exertion => Attribute::Vitality,
            Commitment::Orchestration => Attribute::Knowledge,
            Commitment::Momentum => Attribute::Power,
            Commitment::Cadence => Attribute::Technique,
            Commitment::Flow => Attribute::Talent,
            Commitment::Grit => Attribute::Resolve,
        }
    }

    /// The commitment `attribute` gives
    pub fn of(attribute: Attribute) -> Commitment {
        match attribute {
            Attribute::Vitality => Commitment::Exertion,
            Attribute::Knowledge => Commitment::Orchestration,
            Attribute::Power => Commitment::Momentum,
            Attribute::Technique => Commitment::Cadence,
            Attribute::Talent => Commitment::Flow,
            Attribute::Resolve => Commitment::Grit,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Commitment::Exertion => "Exertion",
            Commitment::Orchestration => "Orchestration",
            Commitment::Momentum => "Momentum",
            Commitment::Cadence => "Cadence",
            Commitment::Flow => "Flow",
            Commitment::Grit => "Grit",
        }
    }
}

/// The steps into an attribute each tier is reached at: the core, its two
/// strengthenings, the facet, its two, the capstone and its one. Spaced so
/// a build holds one capstone or two facets and no more, a capstone with a
/// core or a strong facet with a weak one fits only across two axes, and
/// no build holds every core.
pub const MARKS: [u32; 8] = [4, 6, 8, 11, 14, 17, 21, 25];

/// How much of each rung of one commitment an actor holds: 0 for a rung
/// not reached, 1 for it bare, one more for each tier that strengthens it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rungs {
    /// 0 to 3
    pub core: u8,
    /// 0 to 3
    pub facet: u8,
    /// 0 to 2
    pub capstone: u8,
}

impl Rungs {
    /// The rungs held at `tier` of the ladder, 0 to 8
    pub fn at(tier: u8) -> Self {
        Self { core: tier.min(3), facet: tier.saturating_sub(3).min(3), capstone: tier.saturating_sub(6).min(2) }
    }
}

/// What a rung held at `rank` is worth: nothing unheld, `bare` as it is
/// reached, and `step` more for each tier that strengthens it.
pub fn rung(bare: f32, step: f32, rank: u8) -> f32 {
    if rank == 0 { 0.0 } else { bare + step * (rank - 1) as f32 }
}

impl ActorAttributes {
    /// The tier of its commitment `attribute` holds now, 0 to 8: how many
    /// of the ladder's [`MARKS`] its share has reached
    pub fn tier(&self, attribute: Attribute) -> u8 {
        let value = self.value(attribute) as u32;
        MARKS.iter().filter(|&&mark| value >= mark * Pair::AXIS as u32).count() as u8
    }

    /// The rungs of `commitment` it holds now
    pub fn rungs(&self, commitment: Commitment) -> Rungs {
        Rungs::at(self.tier(commitment.attribute()))
    }

    /// The half-angle either side of its heading it strikes within, in
    /// degrees: the facing cone every actor has
    /// (`targeting::FACING_ARC`), wider by Flow's core a heading step at a
    /// time. Targeting keeps the cone.
    pub fn strike_arc(&self, tuning: &Tuning) -> f32 {
        let steps = rung(tuning.flow_arc, tuning.flow_arc_step, self.rungs(Commitment::Flow).core).round();
        crate::systems::targeting::FACING_ARC + steps * crate::components::heading::SLOT_DEGREES
    }

    /// Health one point of endurance costs it past an empty pool, by
    /// Exertion's core; None without it, where a skill it cannot pay for
    /// is refused
    pub fn exertion_price(&self, tuning: &Tuning) -> Option<f32> {
        let core = self.rungs(Commitment::Exertion).core;
        (core > 0).then(|| rung(tuning.exertion_price, tuning.exertion_price_step, core).max(0.0))
    }

    /// The endurance it may spend on a skill holding `endurance` of it
    /// and `health`: its pool, and by Exertion what its health pays for
    /// past it, never its last
    pub fn funds(&self, tuning: &Tuning, endurance: f32, health: f32) -> f32 {
        match self.exertion_price(tuning) {
            Some(price) if price > 0.0 => endurance + (health - 1.0).max(0.0) / price,
            Some(_) => f32::INFINITY,
            None => endurance,
        }
    }

    /// Whether its auto-attacks land while it activates a skill: Cadence's
    /// capstone
    pub fn swings_through(&self) -> bool {
        self.rungs(Commitment::Cadence).capstone > 0
    }

    /// Whether a step of its own leaves the skill it is activating
    /// standing: Flow's core
    pub fn moves_through(&self) -> bool {
        self.rungs(Commitment::Flow).core > 0
    }

    /// How long before the activation it has under way ends it may queue
    /// a skill behind it, in seconds: every actor's, longer by Cadence's
    /// core
    pub fn queue_window(&self, tuning: &Tuning) -> f32 {
        if self.rungs(Commitment::Cadence).core > 0 { tuning.cadence_window } else { tuning.queue_window }
    }

    /// How many times its length it may hold an activation, by Momentum's
    /// facet; 1 without it
    pub fn hold_limit(&self, tuning: &Tuning) -> f32 {
        rung(tuning.momentum_hold, tuning.momentum_hold_step, self.rungs(Commitment::Momentum).facet).max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tier(steps: i8) -> u8 {
        ActorAttributes::in_one(Attribute::Power, steps).tier(Attribute::Power)
    }

    #[test]
    fn a_tier_is_reached_at_its_mark_and_not_a_step_before() {
        assert_eq!(tier(0), 0);
        for (reached, &mark) in MARKS.iter().enumerate() {
            assert_eq!(tier(mark as i8 - 1), reached as u8, "a step short of {mark}");
            assert_eq!(tier(mark as i8), reached as u8 + 1, "at {mark}");
        }
    }

    #[test]
    fn a_tier_strengthens_the_rung_last_reached_and_no_other() {
        let held: Vec<Rungs> = (0..=8).map(Rungs::at).collect();
        assert_eq!(held[0], Rungs::default());
        assert_eq!(held[3], Rungs { core: 3, facet: 0, capstone: 0 }, "two tiers strengthen the core");
        assert_eq!(held[4], Rungs { core: 3, facet: 1, capstone: 0 }, "the facet arrives bare, the core as it was");
        assert_eq!(held[6], Rungs { core: 3, facet: 3, capstone: 0 });
        assert_eq!(held[7], Rungs { core: 3, facet: 3, capstone: 1 });
        assert_eq!(held[8], Rungs { core: 3, facet: 3, capstone: 2 }, "one tier strengthens the capstone");
        assert_eq!(rung(1.0, 0.5, 0), 0.0, "a rung not held is worth nothing");
        assert!(rung(1.0, 0.5, 2) > rung(1.0, 0.5, 1));
    }

    #[test]
    fn a_build_holds_one_capstone_or_two_facets_and_never_every_core() {
        let steps = ActorAttributes::STEPS;
        assert!(MARKS[6] * 2 > steps, "two capstones");
        assert!(MARKS[3] * 3 > steps, "three facets");
        assert!(MARKS[3] * 2 <= steps && MARKS[6] + MARKS[0] <= steps && MARKS[4] + MARKS[3] <= steps);
        // A core on the far end of an axis is bought in spectrum, a step
        // worth three quarters of an axis step
        let far = (MARKS[0] * 4).div_ceil(3);
        assert!((MARKS[0] + far) * 3 > steps, "six cores, both ends of every axis");
    }

    #[test]
    fn a_shift_moves_the_commitment_with_the_share() {
        let mut swung = ActorAttributes::new(0, 0, 0, 0, 0, 0, -1, 6, 0);
        assert_eq!((swung.rungs(Commitment::Flow).core, swung.rungs(Commitment::Grit).core), (1, 0));
        swung.set_talent_resolve_shift(6);
        assert_eq!((swung.rungs(Commitment::Flow).core, swung.rungs(Commitment::Grit).core), (0, 1), "the core swings to the far end");
    }

    #[test]
    fn flow_widens_the_strike_arc_and_nothing_else_does() {
        let tuning = Tuning::DEFAULT;
        let plain = ActorAttributes::default().strike_arc(&tuning);
        assert_eq!(plain, crate::systems::targeting::FACING_ARC);
        assert!(ActorAttributes::in_one(Attribute::Talent, 4).strike_arc(&tuning) > plain);
        assert_eq!(ActorAttributes::in_one(Attribute::Power, 25).strike_arc(&tuning), plain);
    }
}
