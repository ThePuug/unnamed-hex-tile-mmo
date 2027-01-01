//! Damage arithmetic: the level gap, the spread, and the contest that
//! weighs one actor's stat against another's.

use crate::tuning::Tuning;

/// What a blow from a striker of `striker_level` on a target of
/// `target_level` is multiplied by: `Tuning::level_gap` for each level the
/// striker stands above, divided by it for each below, 1 between equals.
/// It reads only the gap, so ten levels weigh the same at any height. Every
/// attack takes it once, as it resolves.
pub fn level_factor(tuning: &Tuning, striker_level: u32, target_level: u32) -> f32 {
    tuning.level_gap.powi(striker_level as i32 - target_level as i32)
}

/// An attack's damage within its range: `spread` of `damage` either side of
/// it, where `draw`, from -1 to 1, falls. Every attack's damage is a range,
/// so two near-even actors trade wins instead of one winning by a sliver
/// every time.
pub fn spread(damage: f32, spread: f32, draw: f32) -> f32 {
    damage * (1.0 + spread * draw.clamp(-1.0, 1.0))
}

/// A contest: whose way it goes and how far, from -1, wholly the
/// defender's, to 1, wholly the attacker's, and 0 between equals.
/// `attack` and `defence` are the two attributes' shares of their builds
/// (`ActorAttributes::share`), and `gap` the attacker's level less the
/// defender's: each level is worth `Tuning::contest_level` of a build, so
/// only the gap counts, as in `level_factor`.
pub fn contest(tuning: &Tuning, attack: f32, defence: f32, gap: i32) -> f32 {
    (attack - defence + tuning.contest_level * gap as f32).clamp(-1.0, 1.0)
}

/// The share of its rest a blow is rested from, where Intuition against Study
/// went `edge` its striker's way: less for one that won, more for one that
/// lost. A player's swing names no foe, so its edge is its own Intuition, which
/// its client knows too and rests by the same.
pub fn rests(tuning: &Tuning, edge: f32) -> f32 {
    1.0 - tuning.rest_band.clamp(0.0, 0.9) * edge.clamp(-1.0, 1.0)
}

/// Where a damage roll falls once a contest has leaned it: `draw`, from
/// -1 to 1, drawn evenly, and `edge` the contest's. With the whole edge
/// every roll is the top of the range, against it the bottom, and with
/// none the draw as it fell.
pub fn leaned(draw: f32, edge: f32) -> f32 {
    let edge = edge.clamp(-1.0, 1.0);
    draw.clamp(-1.0, 1.0) * (1.0 - edge.abs()) + edge
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spread_is_a_range_about_the_damage() {
        assert_eq!(spread(100.0, 0.2, 0.0), 100.0, "the middle of the range is the damage");
        assert!((spread(100.0, 0.2, -1.0) - 80.0).abs() < 1e-3, "the low end");
        assert!((spread(100.0, 0.2, 1.0) - 120.0).abs() < 1e-3, "the high end");
        assert!(spread(100.0, 0.2, 0.5) > spread(100.0, 0.2, -0.5), "a higher draw hits harder");
        assert_eq!(spread(100.0, 0.0, 1.0), 100.0, "no spread, no range");
    }

    #[test]
    fn a_level_gap_weighs_the_same_at_any_height() {
        let tuning = Tuning::DEFAULT;
        assert_eq!(level_factor(&tuning, 10, 10), 1.0, "equals, as struck");
        assert!(level_factor(&tuning, 10, 6) > 1.0 && level_factor(&tuning, 6, 10) < 1.0, "harder down, lighter up");
        assert_eq!(level_factor(&tuning, 14, 10), level_factor(&tuning, 34, 30), "only the gap counts");
    }

    #[test]
    fn a_contest_reads_the_two_shares_and_only_the_gap_in_level() {
        let tuning = Tuning::DEFAULT;
        assert_eq!(contest(&tuning, 0.4, 0.4, 0), 0.0, "equals, even");
        assert!(contest(&tuning, 0.6, 0.2, 0) > 0.0 && contest(&tuning, 0.2, 0.6, 0) < 0.0);
        assert!(contest(&tuning, 0.4, 0.4, 3) > 0.0, "a level's edge leans it");
        assert_eq!(contest(&tuning, 0.4, 0.4, 4), contest(&tuning, 0.9, 0.9, 4), "only the difference counts");
        assert_eq!(contest(&tuning, 1.0, 0.0, 30), 1.0, "never past whole");
    }

    #[test]
    fn a_roll_leans_with_the_contest_and_stays_in_its_range() {
        assert_eq!(leaned(0.3, 0.0), 0.3, "no edge, the draw as it fell");
        assert!(leaned(-0.5, 0.5) > -0.5 && leaned(0.5, -0.5) < 0.5);
        assert_eq!((leaned(-1.0, 1.0), leaned(1.0, -1.0)), (1.0, -1.0), "the whole edge takes the whole roll");
        for draw in [-1.0, 0.0, 1.0] {
            assert!((-1.0..=1.0).contains(&leaned(draw, 0.7)));
        }
    }
}
