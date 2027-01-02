//! What a skill is, said plainly enough to stand alone: what it does with
//! each of its numbers, the same in every build, damage before its
//! holder's Force and its spread and a wound's seconds before its holder's
//! Grasp, then what it costs, how long it takes to land and how long to
//! recharge. How it plays against other skills is
//! left for the player to find. The help on a skill's key, the skills tab
//! and the arena's skills reference all say it.

use crate::{
    components::{tiles, ActorAttributes},
    message::AbilityType,
    systems::combat::gate::AbilityFailReason,
    tuning::Tuning,
};

/// What `ability` is for an actor with `attrs`, by `tuning`'s numbers:
/// its name, what it does, then its cost, activation and recharge on a
/// line of their own.
pub fn describe(ability: AbilityType, attrs: &ActorAttributes, tuning: &Tuning) -> String {
    format!(
        "{}: {}.\n{:.0} endurance, {}, {} recharge",
        name(ability), does(ability, attrs, tuning), tuning.cost(ability), activation(tuning.activation(ability)), seconds(tuning.recharge(ability)),
    )
}

/// [`describe`], ending with why the gate would refuse the skill now where
/// it would.
pub fn describe_now(ability: AbilityType, attrs: &ActorAttributes, tuning: &Tuning, refused: Option<AbilityFailReason>) -> String {
    let said = describe(ability, attrs, tuning);
    match refused {
        Some(reason) => format!("{said}\nNot now: {}.", why(reason)),
        None => said,
    }
}

/// The word for why the gate refused a skill, short enough to rise over
/// its user.
pub fn word(reason: AbilityFailReason) -> &'static str {
    match reason {
        AbilityFailReason::NoTargets => "No target",
        AbilityFailReason::Held => "Stunned",
        AbilityFailReason::Swimming => "Swimming",
        AbilityFailReason::Gliding => "Gliding",
        AbilityFailReason::Activating => "Busy",
        AbilityFailReason::Recharging => "Recharging",
        AbilityFailReason::NoEndurance => "No endurance",
        AbilityFailReason::OutOfRange => "Out of range",
        AbilityFailReason::NotFacing => "Not facing",
        AbilityFailReason::NotHeld => "Not on your bar",
        AbilityFailReason::TooHeavy => "Too heavy",
        AbilityFailReason::Pinned => "Pinned",
        AbilityFailReason::NoRoom => "No room",
    }
}

/// Why the gate refuses a skill, as a clause said to its user
fn why(reason: AbilityFailReason) -> &'static str {
    match reason {
        AbilityFailReason::NoTargets => "you have no target",
        AbilityFailReason::Held => "you are stunned",
        AbilityFailReason::Swimming => "you are swimming",
        AbilityFailReason::Gliding => "you are gliding",
        AbilityFailReason::Activating => "you are busy with another skill",
        AbilityFailReason::Recharging => "it is recharging",
        AbilityFailReason::NoEndurance => "you have too little endurance",
        AbilityFailReason::OutOfRange => "your target is out of range",
        AbilityFailReason::NotFacing => "you are not facing your target",
        AbilityFailReason::NotHeld => "it is not on your bar",
        AbilityFailReason::TooHeavy => "your bar is heavier than your Repertoire carries, and this is past it",
        AbilityFailReason::Pinned => "you are pinned, and it is a move",
        AbilityFailReason::NoRoom => "it has nowhere to go",
    }
}

/// A skill's activation as it is said: its seconds, or that it has none
pub fn activation(secs: f32) -> String {
    if secs > 0.0 { format!("{} activation", seconds(secs)) } else { "no activation".to_string() }
}

/// A clause of [`does`] as a sentence of its own
pub fn sentence(clause: &str) -> String {
    let mut letters = clause.chars();
    match letters.next() {
        Some(first) => format!("{}{}.", first.to_ascii_uppercase(), letters.as_str()),
        None => String::new(),
    }
}

/// What `ability`, a skill, does, as a clause following its name ("bite
/// your target in reach for 140"): potency is `attrs`', which every actor
/// holds alike.
pub fn does(ability: AbilityType, attrs: &ActorAttributes, tuning: &Tuning) -> String {
    let say = Say { ability, attrs, tuning };
    let block = format!("block the next attack on you within {}", seconds(tuning.block_secs));
    const ENDS: &str = "ending the skill it is activating";
    match ability {
        AbilityType::Frenzy => format!("bite your target in reach for {}", say.strike()),
        AbilityType::Overpower => format!("strike your target in reach with one heavy blow for {}", say.strike()),
        AbilityType::Lunge => format!("strike your target in reach with one quick, heavy blow for {}", say.strike()),
        AbilityType::Punish => format!(
            "strike your target in reach for {}, plus {} if it is activating a skill",
            damage(say.potency() * tuning.punish_base),
            damage(say.potency() * tuning.punish_caught),
        ),
        AbilityType::Backstab => format!("strike your target in reach for {}. It misses from in front of its target", say.strike()),
        AbilityType::Kick => format!(
            "kick your target in reach for {}, knocking it back {} and {ENDS}",
            damage(say.potency() * tuning.kick_damage), count(tiles(tuning.kick_tiles)),
        ),
        AbilityType::Defy => format!(
            "strike your target in reach for {}, and up to {} more the less health you have left",
            damage(say.potency() * tuning.defy_damage),
            damage(say.potency() * tuning.defy_low),
        ),
        AbilityType::Leap => format!(
            "leap {} clear of your target in reach, or onto one beyond it, striking it for {}",
            count(tuning.leap_distance), say.strike(),
        ),
        AbilityType::Counter => format!("{block}, and strike its striker for {} of what it stopped", percent(tuning.counter_reflect)),
        AbilityType::Clash => format!("{block}, and stun its striker for {}", seconds(tuning.clash_stun)),
        AbilityType::Sidestep => format!("step {} round your target, toward its back", count(tiles(tuning.sidestep_steps))),
        AbilityType::Yank => format!(
            "drag a target up to {} beyond your reach to you, slowed for {}, {ENDS}",
            count(tiles(tuning.yank_tiles)), seconds(tuning.yank_slow_secs),
        ),
        AbilityType::Pounce => format!("lunge up to {} toward your target", count(tiles(tuning.pounce_tiles))),
        AbilityType::PerfectStride => format!("for {}, run {} faster", seconds(tuning.stride_secs), percent(tuning.stride_speed)),
        AbilityType::Bloodlust => format!(
            "for {}, heal for {} of the damage your attacks land",
            seconds(tuning.bloodlust_secs), percent(tuning.bloodlust_share),
        ),
        AbilityType::Brace => format!("for {}, nothing a foe does stuns, slows, pins or drags you", seconds(tuning.brace_secs)),
        AbilityType::Surge => format!(
            "for {}, each tile you move makes your next skill strike {} harder",
            seconds(tuning.surge_secs), percent(tuning.surge_per_tile),
        ),
        AbilityType::Vigil => format!("for {}, every attack from outside your arc is blocked", seconds(tuning.vigil_secs)),
        AbilityType::Rend => say.wound(),
        AbilityType::Shiv => format!("{}, or {} from its flank or back", say.wound(), say.deep(tuning.shiv_flank)),
        AbilityType::Skewer => format!("{}, or {} if it is activating a skill", say.wound(), say.deep(tuning.skewer_caught)),
        AbilityType::Reprisal => format!(
            "{}, or {} if it last hurt you within {}",
            say.wound(), say.deep(tuning.reprisal_answer), seconds(tuning.reprisal_secs),
        ),
        AbilityType::Maul => format!("{}, or {} if it is stunned, rooted or slowed", say.wound(), say.deep(tuning.maul_bound)),
        AbilityType::Graze => format!("{}, springing {} clear of it", say.wound(), count(tiles(tuning.graze_tiles))),
        AbilityType::Drag => format!("{} it drags in each foe that stays {}", say.pulses(tuning.drag_distance, tuning.drag_secs), say.caught(tuning.drag_reach)),
        AbilityType::Push => format!(
            "{} it pushes {} away any foe that stays {}",
            say.pulses(tuning.push_distance, tuning.push_secs), count(tiles(tuning.push_tiles)), say.caught(tuning.push_reach),
        ),
        AbilityType::Distract => format!(
            "{} it turns to face it each foe that stays {}",
            say.pulses(tuning.distract_distance, tuning.distract_secs), say.caught(tuning.distract_reach),
        ),
        AbilityType::Empower => format!(
            "{} blows your side strikes from within {} of it land {} harder",
            cut(tuning.empower_distance, tuning.empower_secs), count(tiles(tuning.empower_reach)), percent(tuning.empower_share),
        ),
        AbilityType::SharpenedBlades => format!(
            "{} each hit your side lands from within {} of it leaves {}",
            cut(tuning.blades_distance, tuning.blades_secs), count(tiles(tuning.blades_reach)), bleeds(tuning.blades_bleeds),
        ),
        AbilityType::Ward => format!(
            "{} the next skill to hit your side within {} of it lands {} lighter",
            cut(tuning.ward_distance, tuning.ward_secs), count(tiles(tuning.ward_reach)), percent(tuning.ward_share),
        ),
        AbilityType::Lurk => format!(
            "for {}, no foe beyond your reach sees you until you attack. A skill struck from hiding lands {} harder",
            seconds(tuning.lurk_secs), percent(tuning.lurk_ambush),
        ),
        AbilityType::Cut | AbilityType::Backcut | AbilityType::Cleave => format!(
            "swing at every foe before you, going as you will: three blows close behind each other for {}, {} and {}",
            damage(say.potency() * tuning.cut.damage), damage(say.potency() * tuning.backcut.damage), damage(say.potency() * tuning.cleave.damage),
        ),
        AbilityType::Bite => format!("bite every foe before it for {}", say.strike()),
        AbilityType::Flurry => format!("bite every foe before it and to either side for {}", say.strike()),
        AbilityType::Snap => format!("snap its jaws shut on what it faces for {}", say.strike()),
        AbilityType::Swipe => format!("swing its tail round into every foe behind it for {}", say.strike()),
        AbilityType::Slash => format!("cut across every foe before it for {}", say.strike()),
        AbilityType::Riposte => format!("raise its guard, which stops what is struck at it from ahead, and strike out of it for {}", say.strike()),
        AbilityType::Slam => format!(
            "strike the ground ahead, hitting every foe on it for {} and slowing it for {}",
            say.strike(), seconds(tuning.slam_slow_secs),
        ),
        AbilityType::Slip => format!("cut every foe before it for {}, and go {} round its target", say.strike(), count(tiles(tuning.slip_steps))),
        AbilityType::Nick => format!("cut every foe before it for {}, and spring {} clear", say.strike(), count(tiles(tuning.spring_clear))),
        AbilityType::Fade => format!("cut every foe before it for {}, spring {} clear and hide", say.strike(), count(tiles(tuning.spring_clear))),
        AbilityType::Smash => format!("strike every foe before it with one heavy blow for {}", say.strike()),
        AbilityType::Rush => format!("rush ahead, striking every foe in its way for {}", say.strike()),
        AbilityType::Parry => format!(
            "stop every blow from ahead that lands on you or a friend beside you within {}, and break its striker's guard. Stop none, and you are open for {}",
            seconds(tuning.parry_secs), seconds(tuning.parry_open_secs),
        ),
    }
}

/// How a rune's skill begins: where it is cut, `distance` tiles ahead,
/// and the seconds it stands
fn cut(distance: f32, secs: f32) -> String {
    format!("cut a rune {} ahead. For {},", count(tiles(distance)), seconds(secs))
}

/// A count of bleeds as it is said: 1 bleed, 3 bleeds
fn bleeds(stacks: f32) -> String {
    match stacks.round() as u32 {
        1 => "1 bleed".to_string(),
        n => format!("{n} bleeds"),
    }
}

/// A count of tiles as it is said: 1 tile, 3 tiles
fn count(tiles: usize) -> String {
    match tiles {
        1 => "1 tile".to_string(),
        n => format!("{n} tiles"),
    }
}

/// A skill's name as a player reads it: `PerfectStride` as Perfect Stride
pub fn name(ability: AbilityType) -> String {
    let mut name = String::new();
    for (i, c) in format!("{ability:?}").chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            name.push(' ');
        }
        name.push(c);
    }
    name
}

/// One skill said for one holder.
struct Say<'a> {
    ability: AbilityType,
    attrs: &'a ActorAttributes,
    tuning: &'a Tuning,
}

impl Say<'_> {
    fn potency(&self) -> f32 {
        self.attrs.base_potency(self.tuning)
    }

    /// The damage its own strike deals
    fn strike(&self) -> String {
        damage(self.potency() * self.tuning.damage(self.ability))
    }

    /// How many bleeds its skill leaves on a foe it catches, `more` than
    /// on any other
    fn deep(&self, more: f32) -> u32 {
        (self.tuning.bleeds(self.ability).0 + more).round() as u32
    }

    /// A wounding skill's blow and the bleeds it leaves on any foe: how
    /// many, what each deals a second, and for how long
    fn wound(&self) -> String {
        let (stacks, secs) = self.tuning.bleeds(self.ability);
        format!(
            "strike your target in reach for {}, leaving {} of {} for {}",
            self.strike(), bleeds(stacks), damage(self.potency() * self.tuning.bleed_tick), seconds(secs),
        )
    }

    /// How a control rune's skill begins ([`cut`]), and how often it pulses
    fn pulses(&self, distance: f32, secs: f32) -> String {
        format!("{} every {}", cut(distance, secs), seconds(self.tuning.rune_pulse))
    }

    /// Where a foe must stay for a control rune's pulse to work on it:
    /// within `reach` tiles, for the pulse's wind-up
    fn caught(&self, reach: f32) -> String {
        format!("within {} for {}", count(tiles(reach)), seconds(self.tuning.rune_windup))
    }
}

/// Damage as it stands before its spread rolls, whole
fn damage(damage: f32) -> String {
    format!("{damage:.0}")
}

fn percent(share: f32) -> String {
    format!("{:.0}%", share * 100.0)
}

/// Whole seconds as whole, else to a tenth: 3s, 5.8s
pub fn seconds(secs: f32) -> String {
    let tenths = (secs * 10.0).round() / 10.0;
    if tenths.fract() == 0.0 { format!("{tenths:.0}s") } else { format!("{tenths:.1}s") }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a skill does fits the skills tab's card: four lines of its
    /// text box, the most the longest of the rest takes
    const CARD_CHARS: usize = 106;

    #[test]
    fn what_every_skill_does_fits_its_card() {
        let tuning = Tuning::DEFAULT;
        for ability in crate::components::loadout::Loadout::pool() {
            let said = does(ability, &ActorAttributes::default(), &tuning);
            assert!(said.len() <= CARD_CHARS, "{ability:?} takes {} characters: {said}", said.len());
        }
    }

    #[test]
    fn every_skill_says_what_it_does_then_its_cost_with_no_aside() {
        let tuning = Tuning::DEFAULT;
        let attrs = ActorAttributes::default();
        for ability in AbilityType::ALL.into_iter().filter(|ability| ability.pooled()) {
            let said = describe(ability, &attrs, &tuning);
            assert!(said.starts_with(&format!("{}: ", name(ability))), "{said}");
            assert!(said.lines().last().is_some_and(|last| last.contains("endurance") && last.contains("activation") && last.ends_with("recharge")), "{said}");
            assert!(!said.contains('('), "{ability:?} says it plainly: {said}");
            assert!(said.chars().all(|c| c == '\n' || c.is_ascii_graphic() || c == ' '), "{ability:?} says nothing the UI's font lacks: {said}");
        }
        assert_eq!(name(AbilityType::PerfectStride), "Perfect Stride");
        assert_eq!((seconds(3.0), seconds(5.8)), ("3s".to_string(), "5.8s".to_string()));
    }

    #[test]
    fn a_wound_says_its_blow_its_bleeds_their_seconds_and_what_adds_to_them() {
        use crate::message::SkillKind;
        let tuning = Tuning::DEFAULT;
        let attrs = ActorAttributes::default();
        let potency = attrs.base_potency(&tuning);
        let wounds: Vec<AbilityType> = AbilityType::ALL.into_iter().filter(|ability| ability.kind() == SkillKind::Wound).collect();
        assert_eq!(wounds.len(), 6);
        for &ability in &wounds {
            let said = does(ability, &attrs, &tuning);
            let (stacks, secs) = tuning.bleeds(ability);
            for number in [damage(potency * tuning.damage(ability)), bleeds(stacks), seconds(secs), damage(potency * tuning.bleed_tick)] {
                assert!(said.contains(&number), "{ability:?} says {number}: {said}");
            }
        }
        let deeper = [
            (AbilityType::Shiv, tuning.shiv_flank), (AbilityType::Skewer, tuning.skewer_caught),
            (AbilityType::Reprisal, tuning.reprisal_answer), (AbilityType::Maul, tuning.maul_bound),
        ];
        for (ability, share) in deeper {
            let said = does(ability, &attrs, &tuning);
            assert!(said.contains(&format!(", or {} ", (tuning.bleeds(ability).0 + share).round() as u32)), "{ability:?}: {said}");
        }
        assert!(does(AbilityType::Reprisal, &attrs, &tuning).contains(&seconds(tuning.reprisal_secs)));
        assert!(does(AbilityType::Graze, &attrs, &tuning).contains(&count(tiles(tuning.graze_tiles))));
        let all: std::collections::HashSet<String> = wounds.iter().map(|&ability| does(ability, &attrs, &tuning)).collect();
        assert_eq!(all.len(), wounds.len(), "no two wounds say the same");
    }

    #[test]
    fn a_rune_says_where_it_is_cut_how_long_it_stands_how_far_it_reaches_and_what_it_does() {
        use crate::components::rune::Rune;
        let tuning = Tuning::DEFAULT;
        let attrs = ActorAttributes::default();
        let numbers = |rune| match rune {
            Rune::Empower => (tuning.empower_distance, tuning.empower_reach, tuning.empower_secs, percent(tuning.empower_share)),
            Rune::Distract => (tuning.distract_distance, tuning.distract_reach, tuning.distract_secs, "turns".to_string()),
            Rune::Drag => (tuning.drag_distance, tuning.drag_reach, tuning.drag_secs, "drags".to_string()),
            Rune::Push => (tuning.push_distance, tuning.push_reach, tuning.push_secs, count(tiles(tuning.push_tiles))),
            Rune::SharpenedBlades => (tuning.blades_distance, tuning.blades_reach, tuning.blades_secs, bleeds(tuning.blades_bleeds)),
            Rune::Ward => (tuning.ward_distance, tuning.ward_reach, tuning.ward_secs, percent(tuning.ward_share)),
        };
        let mut all = std::collections::HashSet::new();
        for rune in Rune::ALL {
            let said = does(rune.ability(), &attrs, &tuning);
            let (distance, reach, secs, its_own) = numbers(rune);
            assert!(said.starts_with(&format!("cut a rune {} ahead. For {},", count(tiles(distance)), seconds(secs))), "{rune:?}: {said}");
            assert!(said.contains(&format!("within {}", count(tiles(reach)))), "{rune:?}: {said}");
            assert!(said.contains(&its_own), "{rune:?} says {its_own}: {said}");
            assert!(all.insert(said), "{rune:?} says what no other rune does");
        }
    }

    #[test]
    fn a_skill_the_gate_would_refuse_ends_with_why_and_one_it_would_not_says_no_more() {
        let tuning = Tuning::DEFAULT;
        let attrs = ActorAttributes::default();
        let plain = describe(AbilityType::Frenzy, &attrs, &tuning);
        assert_eq!(describe_now(AbilityType::Frenzy, &attrs, &tuning, None), plain);
        let reasons = [
            AbilityFailReason::NoTargets, AbilityFailReason::Held, AbilityFailReason::Activating, AbilityFailReason::Recharging,
            AbilityFailReason::NoEndurance, AbilityFailReason::OutOfRange, AbilityFailReason::NotFacing, AbilityFailReason::NotHeld,
            AbilityFailReason::TooHeavy, AbilityFailReason::Pinned, AbilityFailReason::NoRoom,
        ];
        let mut said = std::collections::HashSet::new();
        for reason in reasons {
            let now = describe_now(AbilityType::Frenzy, &attrs, &tuning, Some(reason));
            let ending = now.strip_prefix(&plain).expect("it says the skill first");
            assert!(ending.len() > 1 && ending.is_ascii(), "{reason:?}: {now}");
            assert!(said.insert(ending.to_string()) && said.insert(word(reason).to_string()), "{reason:?} is told apart from the rest");
        }
    }

    #[test]
    fn a_skill_says_the_same_in_every_build_as_a_sentence_of_its_own() {
        use crate::components::Attribute;
        let tuning = Tuning::DEFAULT;
        let plain = ActorAttributes::default();
        for ability in AbilityType::ALL {
            for attribute in Attribute::ALL {
                let built = ActorAttributes::in_one(attribute, ActorAttributes::STEPS as i8);
                assert_eq!(does(ability, &built, &tuning), does(ability, &plain, &tuning), "{ability:?} with all in {attribute:?}");
            }
        }
        let kick = sentence(&does(AbilityType::Kick, &plain, &tuning));
        assert!(kick.starts_with('K') && kick.ends_with('.') && !kick.ends_with(".."), "{kick}");
        assert_eq!(sentence(""), "");
    }
}
