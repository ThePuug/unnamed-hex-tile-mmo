//! When an NPC uses a skill: its skills channel ([`skills`]) weighs what
//! it perceives ([`perception`]), and it asks the gate for the best
//! decision that beats waiting, as a player's key press would. The skill
//! it has under way stays a decision: weighed each time as landing where
//! things now stand, it is held while that does not beat waiting, and
//! abandoned for a skill that beats it by the mind's momentum. A creature
//! with blows of its own has no such channel: it strikes them in their one
//! order (`activation::Cycle`), each as its foe comes into its sweep.
//!
//! [`perception`]: crate::behaviour::perception

use bevy::prelude::*;
use common_bevy::{
    components::{activation::{Activation, Effort}, entity_type::EntityType, Loc},
    message::{AbilityType, SkillKind},
    moment::Moment,
    systems::{combat::damage, movement::left_to_hang, targeting},
};

use super::{strike, Abilities};
use crate::leap::{away, toward};
use common_bevy::archetype::EnemyArchetype;
use crate::behaviour::{
    perception::Skill,
    skills::{self, Foe, View},
};

impl Abilities<'_, '_> {
    /// Asks, for each NPC, the skill its skills channel chooses, if any:
    /// mid-activation the gate leaves it its stances, and near enough the
    /// end a skill to queue. It holds the skill under way or lets it go,
    /// and abandons it for a better.
    pub(super) fn skills(&mut self) {
        let npcs: Vec<(Entity, EnemyArchetype, Vec<AbilityType>)> = self.npcs.iter()
            .filter_map(|(ent, entity_type, bar)| match entity_type {
                EntityType::Actor(actor) => Some((ent, actor.identity.fights_as()?, bar.0.clone())),
                _ => None,
            })
            .collect();
        let mut asks: Vec<(Entity, AbilityType, Option<Entity>)> = Vec::new();
        let mut holds: Vec<(Entity, bool)> = Vec::new();
        let mut abandons: Vec<Entity> = Vec::new();
        for (ent, archetype, bar) in npcs {
            let Some(&ability) = bar.first() else { continue };
            let skill = self.minds.get(ent).map_or(Skill::SHARP, |(skill, _)| *skill);
            let target = self.targets.get(ent).ok().and_then(|(_, target)| target.entity);
            let foe = self.foe_of(ent, target);
            let now = Moment::ZERO + self.time.elapsed();
            let foe = match self.minds.get_mut(ent) {
                Ok((_, mut sight)) => sight.look(&self.dice, ent, &skill, now, target.zip(foe)),
                Err(_) => foe,
            };
            // One with blows of its own strikes them in their order, and
            // weighs nothing
            if let Some(blow) = self.blow_due(ent, foe, target) {
                asks.extend(blow.map(|blow| (ent, blow, target)));
                continue;
            }
            let mind = self.mind_set.mind(Some(archetype));
            let Some(mut view) = self.view(ent, ability, &skill, foe, target) else { continue };
            let Ok(mut rolls) = self.rolls.get_mut(ent) else { continue };
            let dice = *self.dice;
            let mut stray = |decision: &skills::Decision| skill.error * dice.draw(&mut rolls, ("stray", ent, decision.ability, decision.reason)).signed();
            let under_way = self.skills.get(ent).ok().and_then(|(_, activating, _)| activating.0);
            let bar: Vec<AbilityType> = bar.into_iter().filter(|ability| under_way.is_none_or(|activation| activation.ability != *ability)).collect();
            let mut better = None;
            if let Some(activation) = under_way {
                // As landing now: free to act, its price already paid
                let mut free = View { activating: false, funds: f32::INFINITY, endurance: view.endurance + self.tuning.cost(activation.ability), ..view.clone() };
                let standing = skills::weigh(&mut free, &[activation.ability], &mind).first().map_or(0.0, |decision| decision.score);
                holds.push((ent, standing <= mind.wait));
                let stretched = self.efforts.get(ent).is_ok_and(|effort| effort.stretched);
                if !stretched && activation.settled(view.now) {
                    let mut free = View { activating: false, ..view.clone() };
                    let others: Vec<AbilityType> = bar.iter().copied().filter(|ability| ability.kind() != SkillKind::Stance).collect();
                    better = skills::choose(&mut free, &others, &mind, &mut stray).filter(|decision| decision.score > standing + mind.momentum);
                }
            }
            if better.is_some() {
                abandons.push(ent);
            }
            let chosen = match better {
                Some(decision) => Some(decision),
                None => skills::choose(&mut view, &bar, &mind, &mut stray),
            };
            if let (Some(decision), Some(decisions)) = (&chosen, self.decisions.as_mut()) {
                let mut ranked = skills::weigh(&mut view, &bar, &mind);
                ranked.sort_by(|a, b| b.score.total_cmp(&a.score));
                let line = ranked.iter().take(3).map(|weighed| {
                    let responses: Vec<String> = weighed.responses.iter().map(|(name, response)| format!("{name} {response:.2}")).collect();
                    format!("{:?} {} {:.2} [{}]", weighed.ability, weighed.reason, weighed.score, responses.join(", "))
                }).collect::<Vec<_>>().join(" | ");
                decisions.0.push(format!("{ent} uses {:?} to {} at {:.2}: {line}", decision.ability, decision.reason, decision.score));
            }
            let Some(decision) = chosen else { continue };
            // A block and a stance are its own; every other skill is used
            // on its target
            let at = match decision.ability {
                ability if ability.blocks() || ability.kind() == SkillKind::Stance => None,
                _ => target,
            };
            debug!("npc {ent} {:?} to {}: {:.2} {:?}", decision.ability, decision.reason, decision.score, decision.responses);
            asks.push((ent, decision.ability, at));
        }
        for (ent, held) in holds {
            self.hold(ent, held);
        }
        for ent in abandons {
            self.abandon(ent);
        }
        for (ent, ability, at) in asks {
            self.ask(ent, ability, at);
        }
    }

    /// The next blow of `ent`'s cycle, where it strikes it now at `foe`, its
    /// target as it sees it: rested behind the last, activating nothing, with
    /// room in its pack's attack capacity, and that one in the blow's sweep. A
    /// burst, and any blow of a body longer than a tile, comes in its turn with
    /// that one beside any part of it, whether or not it will land there: such
    /// a body cannot turn on the spot, and would never strike one behind it.
    /// On a face over that one it strikes none until it is down over it. None
    /// for one with no blows of its own.
    fn blow_due(&self, ent: Entity, foe: Option<Foe>, target: Option<Entity>) -> Option<Option<AbilityType>> {
        let pattern = self.pattern(ent);
        let now = self.game_now();
        let cycle = self.cycles.get(ent).copied().unwrap_or_default();
        let (_, blow) = cycle.next(&pattern, now, None)?;
        let (&at, _, heading, ..) = self.actors.get(ent).ok()?;
        let body: Vec<Loc> = self.lain.get(ent).map_or(vec![at], |body| body.tiles().collect());
        let ground = targeting::Ground::of(blow, body.iter().copied(), heading, &self.tuning)?;
        let long = self.lain.get(ent).is_ok_and(|body| body.is_long());
        let beside = |foe: Loc| (blow.bursts() || long) && body.iter().any(|tile| tile.distance(&foe) <= 1);
        let comes_down = long && foe.is_some_and(|foe| at.flat_distance(&foe.at) == 0)
            && self.positions.get(ent).is_ok_and(|&position| left_to_hang(position, &self.map).is_some());
        let due = now >= cycle.rested(&pattern, &self.tuning)
            && !comes_down
            && self.activation_of(ent).is_none()
            && foe.is_some_and(|foe| ground.covers(foe.at) || beside(foe.at))
            && !self.capacity_taken(ent, target);
        Some(due.then_some(blow))
    }

    /// How `target` stands as `ent` would see it now
    fn foe_of(&self, ent: Entity, target: Option<Entity>) -> Option<Foe> {
        let tuning = *self.tuning;
        let target = target?;
        let (&loc, attrs, heading, ..) = self.actors.get(ent).ok()?;
        let (&target_loc, target_attrs, target_heading, ..) = self.actors.get(target).ok()?;
        let health = self.health.get(target).ok()?;
        let level = damage::level_factor(&tuning, target_attrs.total_level(), attrs.total_level());
        let activation = self.activation_of(target);
        // What the strike it is activating at this one would land
        let strike = activation
            .filter(|activation| activation.target == Some(ent) && activation.ability.strikes())
            .map_or(0.0, |activation| {
                let lost = 1.0 - health.state / health.max.max(f32::EPSILON);
                target_attrs.base_potency(&tuning) * target_attrs.force(&tuning) * strike::share(&tuning, activation.ability, self.activation_of(ent).is_some(), lost) * level
            });
        // The swing clock runs on the server's own time, the game clock
        // an offset from it
        let elapsed = Moment::ZERO + self.time.elapsed();
        let swing = self.swings.get(target).ok().filter(|_| !self.loadouts.contains(target)).and_then(|swing| swing.due)
            .map(|due| self.game_now() + elapsed.until(due) - due.until(elapsed));
        Some(Foe {
            at: target_loc,
            heading: target_heading.copied(),
            distance: loc.distance(&target_loc),
            health: health.state,
            in_arc: targeting::faces_within(heading, &loc, &target_loc, attrs.strike_arc(&tuning)),
            flanked: targeting::flanked(target_heading, &target_loc, &loc),
            activation,
            strike,
            drags: activation.is_some_and(|activation| activation.target == Some(ent) && matches!(activation.ability, AbilityType::Kick | AbilityType::Yank)),
            swing,
            auto: target_attrs.auto_damage(&tuning) * level,
            status: self.statuses.get(target).ok().copied().unwrap_or_default(),
        })
    }

    /// Share of `ent`'s leash left where a Leap from `loc` lands, clear of
    /// `target` within `reach` or onto it beyond, as the Leap's own rule
    /// has it: 1 with no leash or no target, 0 with nowhere to land
    fn leap_room(&self, ent: Entity, loc: Loc, reach: i32, target: Option<Entity>) -> f32 {
        let tuning = *self.tuning;
        let Some(leash) = self.leash(ent) else { return 1.0 };
        let Some((&target_loc, ..)) = target.and_then(|target| self.actors.get(target).ok()) else { return 1.0 };
        let distance = tuning.leap_distance;
        let landing = if loc.distance(&target_loc) <= reach {
            away(&self.map, *loc, *target_loc, distance, Some(leash))
        } else {
            toward(&self.map, *loc, *target_loc, distance, Some(leash))
        };
        landing.map_or(0.0, |landing| (leash.reach - landing.flat_distance(&leash.den)) as f32 / leash.reach.max(1) as f32)
    }

    /// Whether as many others of `ent`'s engagement as it lets attack at
    /// once are activating a skill at `target`: a member holds its slot
    /// from its skill's use until it lands.
    fn capacity_taken(&self, ent: Entity, target: Option<Entity>) -> bool {
        let Some(engagement) = self.leashed.get(ent).ok().map(|(_, member)| member.0) else { return false };
        let Some(capacity) = self.engagements.get(engagement).ok().map(|engagement| engagement.attack_capacity) else { return false };
        let Some(target) = target else { return false };
        let holders = self.skills.iter()
            .filter(|(other, activating, _)| *other != ent && activating.0.is_some_and(|activation| activation.target == Some(target)))
            .filter(|(other, ..)| self.leashed.get(*other).is_ok_and(|(_, member)| member.0 == engagement))
            .count();
        holders >= capacity as usize
    }

    /// How much of its own numbers `ability` would land with if `ent` used
    /// it now, or as it stands for the one `under_way`: what
    /// [`Abilities::strength`] makes of the effort it would be given,
    /// `queued` behind another where the gate would queue it.
    fn prospect(&self, ent: Entity, ability: AbilityType, target: Option<Entity>, under_way: Option<Activation>, effort: &Effort, queued: bool) -> f32 {
        let tuning = *self.tuning;
        let Some(cast) = self.caster(ent, ability, target) else { return 1.0 };
        if let Some(activation) = under_way.filter(|activation| activation.ability == ability) {
            return self.strength(&cast, Some(&activation), effort, false);
        }
        let cost = tuning.cost(ability);
        let pool = self.endurance.get(ent).map_or(0.0, |endurance| endurance.state);
        let paid = if cost > 0.0 && cast.attrs.exertion_price(&tuning).is_some() { ((cost - pool) / cost).clamp(0.0, 1.0) } else { 0.0 };
        let fresh = Effort {
            paid,
            chain: if queued { effort.run.saturating_add(1) } else { 0 },
            ..effort.begun(std::time::Duration::from_secs_f32(tuning.activation(ability)))
        };
        self.strength(&cast, None, &fresh, false)
    }

    /// What `ent`, perceiving with `skill`, knows as it weighs `ability`
    /// against `foe`, its target as it perceives it; None for the dead. Its
    /// own state it knows at once.
    fn view(&self, ent: Entity, ability: AbilityType, skill: &Skill, foe: Option<Foe>, target: Option<Entity>) -> Option<View> {
        let tuning = *self.tuning;
        let (&loc, &attrs, _, _, range, _) = self.actors.get(ent).ok()?;
        if !self.lives(ent) {
            return None;
        }
        let now = self.game_now();
        let health = self.health.get(ent).ok()?;
        let reach = range.copied().unwrap_or_default().0;
        let (under_way, recharges) = self.skills.get(ent).map_or_else(|_| (None, default()), |(_, activating, recharges)| (activating.0, recharges.clone()));
        let effort = self.efforts.get(ent).map_or_else(|_| default(), |effort| *effort);
        // Near enough the end of the skill under way, with nothing queued,
        // the gate takes another behind it
        let queues = effort.queued.is_none() && under_way.is_some_and(|activation| now.until(activation.ends()).as_secs_f32() <= attrs.queue_window(&tuning));
        let activating = under_way.is_some() && !queues;
        let bar = self.bar(ent);
        let no_room = bar.iter().copied()
            .filter(|&ability| self.caster(ent, ability, target).is_some_and(|cast| self.room(&cast).is_err()))
            .collect();
        let strengths = bar.into_iter().map(|ability| (ability, self.prospect(ent, ability, target, under_way, &effort, queues))).collect();
        let lands_in = foe.and_then(|foe| foe.activation)
            .map(|activation| now.until(skill.judged(&self.dice, ent, &activation)).as_secs_f32());
        let status = self.statuses.get(ent).ok().copied().unwrap_or_default();
        Some(View {
            tuning,
            ability,
            attrs,
            health: health.state,
            health_max: health.max,
            endurance: self.endurance.get(ent).map_or(0.0, |endurance| endurance.state),
            funds: attrs.funds(&tuning, self.endurance.get(ent).map_or(0.0, |endurance| endurance.state), health.state),
            endurance_max: self.endurance.get(ent).map_or(0.0, |endurance| endurance.max),
            now,
            activating,
            strengths,
            no_room,
            recharges,
            swimming: self.swims(ent, &status),
            status,
            reach,
            leap: tuning.leap_distance as i32,
            leap_room: self.leap_room(ent, loc, reach, target),
            capacity_taken: self.capacity_taken(ent, target),
            lands_in,
            foe,
            runes: self.runes.iter().filter(|(_, _, stone)| stone.caster == ent).map(|(_, _, stone)| stone.rune.kind()).collect(),
        })
    }
}
