//! Where an NPC knows its foe to stand, and how late it knows it.
//!
//! Each change reaches it a reaction delay after it happens, drawn afresh for
//! each from its [`Skill`]: a foe quick enough round it is faced, and struck
//! at, where it stood. A change's delay is a [`Dice`] roll for the change
//! itself, so no draw needs keeping.

use std::{collections::VecDeque, hash::Hash, time::Duration};

use bevy::prelude::*;
use common_bevy::{components::Loc, moment::Moment};

use crate::dice::Dice;

/// How soon an NPC sees what its foe does: the least and the most a change
/// takes to reach it.
#[derive(Clone, Component, Copy, Debug)]
pub struct Skill {
    pub fastest: Duration,
    pub slowest: Duration,
}

impl Skill {
    /// A quick human's reactions
    pub const SHARP: Skill = Skill { fastest: Duration::from_millis(170), slowest: Duration::from_millis(270) };

    /// A steady player's
    pub const STEADY: Skill = Skill { fastest: Duration::from_millis(300), slowest: Duration::from_millis(450) };

    /// A slow one's
    pub const SLOPPY: Skill = Skill { fastest: Duration::from_millis(500), slowest: Duration::from_millis(800) };

    /// The skill `text` names: `sharp`, `steady` or `sloppy`, or
    /// `fastest-slowest` in milliseconds
    pub fn named(text: &str) -> Result<Skill, String> {
        match text {
            "sharp" => return Ok(Self::SHARP),
            "steady" => return Ok(Self::STEADY),
            "sloppy" => return Ok(Self::SLOPPY),
            _ => {}
        }
        let wrong = || format!("a skill is sharp, steady, sloppy or fastest-slowest, not {text}");
        let (fastest, slowest) = text.split_once('-').ok_or_else(wrong)?;
        let millis = |ms: &str| ms.parse::<u64>().map(Duration::from_millis).map_err(|_| wrong());
        Ok(Skill { fastest: millis(fastest)?, slowest: millis(slowest)? })
    }

    /// The delay the change `key` reaches it after
    pub fn delay(&self, dice: &Dice, key: impl Hash) -> Duration {
        self.fastest + (self.slowest.saturating_sub(self.fastest)).mul_f32(dice.roll(("delay", key)).share())
    }

}

impl Default for Skill {
    fn default() -> Self {
        Self::SHARP
    }
}

/// Where an NPC has seen its target stand: each tile as it came to it, newest
/// last, back to the one it perceives.
#[derive(Clone, Component, Debug, Default)]
pub struct Sight {
    seen: VecDeque<(Moment, Entity, Loc)>,
}

impl Sight {
    /// Takes in where its target `target` stands at `now`, and returns where
    /// the NPC `ent` perceives it: the newest change whose delay has run.
    /// A new target is unseen until its first change reaches it.
    pub fn look(&mut self, dice: &Dice, ent: Entity, skill: &Skill, now: Moment, target: Option<(Entity, Loc)>) -> Option<Loc> {
        let Some((target, at)) = target else {
            self.seen.clear();
            return None;
        };
        if self.seen.back().is_some_and(|&(_, seen, _)| seen != target) {
            self.seen.clear();
        }
        if self.seen.back().is_none_or(|&(_, _, last)| last != at) {
            self.seen.push_back((now, target, at));
        }
        let reached = |&(since, _, _): &(Moment, Entity, Loc)| since + skill.delay(dice, (ent, since)) <= now;
        let newest = self.seen.iter().rposition(reached)?;
        self.seen.drain(..newest);
        self.seen.front().map(|&(_, _, at)| at)
    }

    /// Where it last perceived `target`, as [`Sight::look`] returned it;
    /// nothing while `target` is unseen
    pub fn seen(&self, target: Entity) -> Option<Loc> {
        self.seen.front().filter(|&&(_, seen, _)| seen == target).map(|&(_, _, at)| at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DICE: Dice = Dice::seeded(0);

    fn stood(q: i32) -> Loc {
        Loc::new(qrz::Qrz { q, r: 0, z: 1 })
    }

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn at(millis: u64) -> Moment {
        Moment::from_millis(millis)
    }

    #[test]
    fn a_skill_is_named_or_spelled_out() {
        assert_eq!(Skill::named("steady").unwrap().fastest, Skill::STEADY.fastest);
        let spelled = Skill::named("200-300").unwrap();
        assert_eq!((spelled.fastest, spelled.slowest), (ms(200), ms(300)));
        assert!(Skill::named("quick").is_err());
    }

    #[test]
    fn every_delay_falls_within_its_skill() {
        let skill = Skill::SHARP;
        for key in 0..500 {
            let delay = skill.delay(&DICE, key);
            assert!(delay >= skill.fastest && delay <= skill.slowest);
        }
    }

    #[test]
    fn a_change_reaches_it_only_after_its_delay_and_the_newest_one_reached_wins() {
        let (ent, target) = (Entity::from_raw_u32(1).unwrap(), Entity::from_raw_u32(2).unwrap());
        let skill = Skill::SHARP;
        let mut sight = Sight::default();
        assert_eq!(sight.look(&DICE, ent, &skill, at(0), Some((target, stood(5)))), None, "nothing has reached it yet");
        assert_eq!(sight.look(&DICE, ent, &skill, at(300), Some((target, stood(4)))), Some(stood(5)), "the first change has, the second not");
        assert_eq!(sight.look(&DICE, ent, &skill, at(600), Some((target, stood(4)))), Some(stood(4)));
        let other = Entity::from_raw_u32(3).unwrap();
        assert_eq!(sight.look(&DICE, ent, &skill, at(610), Some((other, stood(1)))), None, "a new target starts unseen");
    }
}
