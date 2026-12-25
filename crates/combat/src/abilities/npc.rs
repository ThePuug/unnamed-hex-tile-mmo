//! What an NPC strikes: the next blow of its cycle, as soon as that is due.
//! Nothing is chosen and nothing weighed. Where it goes to strike it is its
//! chase's (`behaviour::chase`).

use bevy::prelude::*;
use common_bevy::{
    components::Loc,
    message::AbilityType,
    moment::Moment,
    systems::{movement::left_to_hang, targeting},
};

use super::Abilities;
use crate::behaviour;

impl Abilities<'_, '_> {
    /// Has each NPC see where its target stands (`perception::Sight`) and
    /// strike its next blow there, where that is due.
    pub(super) fn creatures(&mut self) {
        let npcs: Vec<Entity> = self.npcs.iter().map(|(ent, _)| ent).collect();
        let now = Moment::ZERO + self.time.elapsed();
        let mut asks: Vec<(Entity, AbilityType, Option<Entity>)> = Vec::new();
        for ent in npcs {
            let target = self.targets.get(ent).ok().and_then(|(_, target)| target.entity);
            let stands = target.and_then(|target| Some((target, *self.actors.get(target).ok()?.0)));
            let seen = match self.sights.get_mut(ent) {
                Ok((skill, mut sight)) => sight.look(&self.dice, ent, skill, now, stands),
                Err(_) => stands.map(|(_, at)| at),
            };
            asks.extend(seen.and_then(|at| self.blow_due(ent, at, target)).map(|blow| (ent, blow, target)));
        }
        for (ent, ability, at) in asks {
            self.ask(ent, ability, at);
        }
    }

    /// The next blow of `ent`'s cycle, where it strikes it now at its
    /// `target`, which it sees at `foe`: rested behind the last, activating
    /// nothing, with room in its pack's attack capacity, and that one in the
    /// blow's sweep, or for a burst, which is struck at no one, anyone. On a
    /// face over that one a body longer than a tile strikes none until it is
    /// down over it.
    fn blow_due(&self, ent: Entity, foe: Loc, target: Option<Entity>) -> Option<AbilityType> {
        let pattern = self.pattern(ent);
        let now = self.game_now();
        let cycle = self.cycles.get(ent).copied().unwrap_or_default();
        let (_, blow) = cycle.next(pattern, now, None)?;
        let (&at, _, heading, side, ..) = self.actors.get(ent).ok()?;
        let body: Vec<Loc> = self.lain.get(ent).map_or(vec![at], |body| body.tiles().collect());
        let ground = targeting::Ground::of(blow, body.iter().copied(), heading, &self.tuning)?;
        let long = self.lain.get(ent).is_ok_and(|body| body.is_long());
        let catches = || side.is_some_and(|&side| behaviour::catches(&self.nntree, ent, &ground, side, |other| {
            Some((*self.actors.get(other).ok()?.3?, self.health.get(other).ok()?.state))
        }));
        let comes_down = long && at.flat_distance(&foe) == 0
            && self.positions.get(ent).is_ok_and(|&position| left_to_hang(position, &self.map).is_some());
        let due = now >= cycle.rested(pattern, &self.tuning)
            && !comes_down
            && self.activation_of(ent).is_none()
            && (ground.covers(foe) || blow.bursts() && catches())
            && !self.capacity_taken(ent, target);
        due.then_some(blow)
    }

    /// Whether as many others of `ent`'s engagement as it lets attack at
    /// once are winding up a blow at `target`: a member holds its slot
    /// from its blow's start until that lands.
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
}
