//! What a build's commitments do to its skills
//! (`common_bevy::commitment`): each of the six, a rule to a rung.
//!
//! - **Exertion**: at an empty pool health pays for a skill, never its
//!   last ([`Abilities::pay`]); a skill so paid for is stronger; a strike
//!   so paid for drags the foes round its target's hex onto it
//!   ([`Abilities::gather`]).
//! - **Orchestration**: a skill is stronger for the load of its user's
//!   other skills recharging; that load counts a while after a skill comes
//!   ready; and it strengthens auto-attacks too.
//! - **Momentum**: a skill is stronger the longer it winds up; its user
//!   holds it past its length ([`Abilities::stretch`]); an interruption
//!   during the hold releases it (`Abilities::interrupt`).
//! - **Cadence**: a skill is queued behind the one under way
//!   ([`Abilities::queue`]) and activates faster; each queued skill in an
//!   unbroken chain is stronger than the last; auto-attacks land during
//!   activations.
//! - **Flow**: a step leaves an activation standing ([`Abilities::step`])
//!   and the strike arc is wider; a skill activated on the move is
//!   stronger; its user moves faster while activating
//!   ([`Abilities::quicken`]).
//! - **Grit**: part of every blow is held back in one wound, in equal
//!   shares on its coming ticks, and each hit its holder lands forgives
//!   the furthest tick that holds anything ([`Abilities::defer`],
//!   [`Abilities::wear`]); the wound never takes the last part of its
//!   health (`landing::tick_wounds`); what a hit forgives it lands
//!   harder by.
//!
//! A stronger skill is stronger in all it does, its damage and the size
//! of its effects ([`Abilities::strength`]); how long an effect lasts is
//! Grasp's (`ActorAttributes::grasp`).

use std::time::Duration;

use bevy::prelude::*;
use common_bevy::{
    commitment::{rung, Commitment},
    components::{
        activation::{Activation, Effort},
        status::Timed,
        ActorAttributes, Loc,
    },
    message::{AbilityType, Component as MessageComponent, Do, Event as GameEvent, Outcome},
};

use super::{Abilities, Cast};
use crate::landing::{self, Wound};

/// How lately its user must have stepped for a skill with no activation
/// to count as used on the move
const ON_THE_MOVE: Duration = Duration::from_millis(300);

impl Abilities<'_, '_> {
    /// How much of its own numbers `cast` lands with, as its user's
    /// commitments make it: the product of what each adds. `activation` is
    /// the one it ends, None for a skill with none; `forced` where an
    /// interruption released a hold.
    pub(super) fn strength(&self, cast: &Cast, activation: Option<&Activation>, effort: &Effort, forced: bool) -> f32 {
        let tuning = *self.tuning;
        let now = self.game_now();
        let attrs = &cast.attrs;
        let mut strength = 1.0;

        let momentum = attrs.rungs(Commitment::Momentum);
        if momentum.core > 0 {
            let held = activation.map_or(0.0, |activation| effort.hold(activation, now).as_secs_f32());
            let kept = if forced { rung(tuning.momentum_release, tuning.momentum_release_step, momentum.capstone).clamp(0.0, 1.0) } else { 1.0 };
            let wind = effort.natural.as_secs_f32() + held * kept;
            strength *= 1.0 + rung(tuning.momentum_wind, tuning.momentum_wind_step, momentum.core) * wind;
        }

        let orchestration = attrs.rungs(Commitment::Orchestration);
        if orchestration.core > 0 {
            let load = self.load_recharging(cast.ent, attrs, cast.ability);
            strength *= 1.0 + rung(tuning.orchestration_load, tuning.orchestration_load_step, orchestration.core) * load;
        }

        let flow = attrs.rungs(Commitment::Flow);
        let moving = effort.moved || effort.stepped.is_some_and(|stepped| activation.is_none() && now.since(stepped) <= ON_THE_MOVE);
        if flow.facet > 0 && moving {
            strength *= 1.0 + rung(tuning.flow_moving, tuning.flow_moving_step, flow.facet);
        }

        let cadence = attrs.rungs(Commitment::Cadence);
        if cadence.facet > 0 && effort.chain > 0 {
            let most = rung(tuning.cadence_chain, tuning.cadence_chain_step, cadence.facet);
            strength *= 1.0 + (tuning.cadence_link * effort.chain as f32).min(most);
        }

        let exertion = attrs.rungs(Commitment::Exertion);
        if exertion.facet > 0 && effort.paid > 0.0 {
            strength *= 1.0 + rung(tuning.exertion_strength, tuning.exertion_strength_step, exertion.facet) * effort.paid.clamp(0.0, 1.0);
        }
        strength
    }

    /// How much of its damage an auto-attack of `cast`'s lands with: more
    /// by the load its user has recharging, by Orchestration's capstone,
    /// and as Cadence's capstone has it for one swung while its user is
    /// `busy` activating a skill
    pub(super) fn swing_strength(&self, cast: &Cast, busy: bool) -> f32 {
        let tuning = *self.tuning;
        let mut strength = 1.0;
        let orchestration = cast.attrs.rungs(Commitment::Orchestration);
        if orchestration.capstone > 0 {
            let load = self.load_recharging(cast.ent, &cast.attrs, AbilityType::AutoAttack);
            let skills = rung(tuning.orchestration_load, tuning.orchestration_load_step, orchestration.core) * load;
            strength *= 1.0 + rung(tuning.orchestration_auto, tuning.orchestration_auto_step, orchestration.capstone) * skills;
        }
        let cadence = cast.attrs.rungs(Commitment::Cadence);
        if busy && cadence.capstone > 0 {
            strength *= rung(tuning.cadence_auto, tuning.cadence_auto_step, cadence.capstone);
        }
        strength
    }

    /// The skills `ent` holds: a player's bar, an NPC's
    pub(super) fn bar(&self, ent: Entity) -> Vec<AbilityType> {
        match self.loadouts.get(ent) {
            Ok(loadout) => loadout.skills().collect(),
            Err(_) => self.npcs.get(ent).map_or_else(|_| Vec::new(), |(_, _, bar)| bar.0.clone()),
        }
    }

    /// The load of `ent`'s skills recharging now, all but `except`: each
    /// skill on its bar whose recharge runs, or ran out no longer ago
    /// than Orchestration's facet keeps it counting
    fn load_recharging(&self, ent: Entity, attrs: &ActorAttributes, except: AbilityType) -> f32 {
        let tuning = *self.tuning;
        let linger = rung(tuning.orchestration_linger, tuning.orchestration_linger_step, attrs.rungs(Commitment::Orchestration).facet).max(0.0);
        let bar = self.bar(ent);
        let Ok((_, _, recharges)) = self.skills.get(ent) else { return 0.0 };
        recharges.counting(self.game_now(), Duration::from_secs_f32(linger))
            .filter(|ability| *ability != except && bar.contains(ability))
            .map(|ability| tuning.load(ability))
            .sum()
    }

    /// Takes `cost` from `ent` and tells its clients: from its pool, and
    /// what the pool falls short from its health at Exertion's price,
    /// never its last. Returns the share of the cost its health paid.
    pub(super) fn pay(&mut self, ent: Entity, attrs: &ActorAttributes, cost: f32) -> f32 {
        if cost <= 0.0 {
            return 0.0;
        }
        let tuning = *self.tuning;
        let Ok(mut endurance) = self.endurance.get_mut(ent) else { return 0.0 };
        let pooled = endurance.state.min(cost);
        endurance.state -= pooled;
        self.writer.write(Do { event: GameEvent::Incremental { ent, component: MessageComponent::Endurance(*endurance) } });
        let short = cost - pooled;
        let Some(price) = attrs.exertion_price(&tuning).filter(|_| short > 0.0) else { return 0.0 };
        if let Ok(mut health) = self.health.get_mut(ent) {
            health.state -= (short * price).min((health.state - 1.0).max(0.0));
            self.writer.write(Do { event: GameEvent::Incremental { ent, component: MessageComponent::Health(*health) } });
        }
        short / cost
    }

    /// Sets `ent` moving faster for the `length` of the skill it began,
    /// by Flow's capstone
    pub(super) fn quicken(&mut self, ent: Entity, attrs: &ActorAttributes, length: Duration) {
        let tuning = *self.tuning;
        let capstone = attrs.rungs(Commitment::Flow).capstone;
        if capstone == 0 {
            return;
        }
        let pace = 1.0 + rung(tuning.flow_pace, tuning.flow_pace_step, capstone);
        landing::update(ent, &mut self.statuses, &mut self.writer, |status| {
            status.flow = Some(Timed { pace, remaining: length.as_secs_f32() });
        });
    }

    /// Runs `activation`, at its end, on to the limit of its user's hold
    /// where it still holds the key: told to its clients as the same
    /// activation, longer. Returns whether it runs on.
    pub(super) fn stretch(&mut self, ent: Entity, activation: &Activation) -> bool {
        let tuning = *self.tuning;
        let now = self.game_now();
        let Ok(effort) = self.efforts.get(ent).map(|effort| *effort) else { return false };
        let limit = self.actors.get(ent).map_or(1.0, |(_, attrs, ..)| attrs.hold_limit(&tuning));
        if !effort.held || effort.stretched || limit <= 1.0 {
            return false;
        }
        let held = Activation { length: effort.natural.mul_f32(limit) + effort.setback, ..*activation };
        if held.ends() <= now {
            return false;
        }
        if let Ok(mut own) = self.efforts.get_mut(ent) {
            own.stretched = true;
        }
        if let Ok((_, mut activating, _)) = self.skills.get_mut(ent) {
            activating.0 = Some(held);
        }
        self.writer.write(Do { event: GameEvent::Activate { ent, activation: held } });
        true
    }

    /// `ent` holds the skill it is activating past its length, or not, as
    /// an NPC's mind has it: a player's key does the same
    /// ([`Abilities::let_go`]). Nothing for one that cannot hold.
    pub(super) fn hold(&mut self, ent: Entity, held: bool) {
        let tuning = *self.tuning;
        if self.actors.get(ent).is_ok_and(|(_, attrs, ..)| attrs.hold_limit(&tuning) <= 1.0) {
            return;
        }
        if !held {
            return self.let_go(ent);
        }
        if let Ok(mut effort) = self.efforts.get_mut(ent) {
            effort.held |= !effort.natural.is_zero();
        }
    }

    /// `ent` abandons the skill it is activating, by asking for it again
    /// or by a step: cancelled once it has settled
    /// (`Activation::settled`), its price paid and its recharge begun. One
    /// held past its length lands instead: past there it is no longer
    /// its user's to take back.
    pub fn abandon(&mut self, ent: Entity) {
        let now = self.game_now();
        if !self.activation_of(ent).is_some_and(|activation| activation.settled(now)) {
            return;
        }
        if self.efforts.get(ent).is_ok_and(|effort| effort.stretched) {
            self.land_activation(ent, false);
        } else {
            self.end(ent, Outcome::Cancelled);
        }
    }

    /// `ent` let go of the key of the skill it is activating: a hold ends
    /// here, and one not yet begun never does
    pub(super) fn let_go(&mut self, ent: Entity) {
        let now = self.game_now();
        let Ok(mut effort) = self.efforts.get_mut(ent) else { return };
        effort.held = false;
        if !effort.stretched {
            return;
        }
        if let Ok((_, mut activating, _)) = self.skills.get_mut(ent) {
            if let Some(activation) = activating.0.as_mut() {
                activation.length = now.since(activation.began).min(activation.length);
            }
        }
    }

    /// Sets the skill `ent` is activating back `seconds`, where it has one
    /// under way: later to land before its natural end, told to its
    /// clients; time off the hold after it. No more in all than its own
    /// length.
    pub(super) fn set_back(&mut self, ent: Entity, seconds: f32) {
        if seconds <= 0.0 {
            return;
        }
        let Some(activation) = self.activation_of(ent) else { return };
        let Ok(mut effort) = self.efforts.get_mut(ent) else { return };
        let delay = Duration::from_secs_f32(seconds).min(effort.natural.saturating_sub(effort.setback));
        if delay.is_zero() {
            return;
        }
        effort.setback += delay;
        if effort.stretched {
            return;
        }
        let later = Activation { length: activation.length + delay, ..activation };
        if let Ok((_, mut activating, _)) = self.skills.get_mut(ent) {
            activating.0 = Some(later);
        }
        self.writer.write(Do { event: GameEvent::Activate { ent, activation: later } });
    }

    /// Queues `ability` on `target` behind the skill `ent` is activating,
    /// in place of what it had queued; asked for again, it is taken back.
    pub(super) fn queue(&mut self, ent: Entity, ability: AbilityType, target: Option<Entity>) {
        let Ok(mut effort) = self.efforts.get_mut(ent) else { return };
        // A blow asked for again is the same swing kept up
        let again = !ability.mobile() && effort.queued.is_some_and(|(queued, _)| queued == ability);
        effort.queued = (!again).then_some((ability, target));
        let queued = effort.queued.map(|(queued, _)| queued);
        self.tell_queued(ent, queued);
    }

    /// Tells `ent`'s client what it has queued
    pub(super) fn tell_queued(&mut self, ent: Entity, ability: Option<AbilityType>) {
        self.writer.write(Do { event: GameEvent::Queued { ent, ability } });
    }

    /// Ends `ent`'s chain of queued skills
    pub(super) fn break_run(&mut self, ent: Entity) {
        if let Ok(mut effort) = self.efforts.get_mut(ent) {
            effort.run = 0;
        }
    }

    /// `ent` stepped of its own (`crate::Stepped`): what it had queued is
    /// let go and its chain ends; the skill it is activating is abandoned
    /// ([`Abilities::abandon`]), or, for a build that moves through its
    /// activations, counted as used on the move. A blow and a parry are
    /// made on the move, and a step does nothing to them.
    pub fn step(&mut self, ent: Entity) {
        if self.activation_of(ent).is_some_and(|activation| activation.ability.mobile()) {
            return;
        }
        let now = self.game_now();
        let settled = self.activation_of(ent).is_none_or(|activation| activation.settled(now));
        if !settled {
            return;
        }
        let through = self.actors.get(ent).is_ok_and(|(_, attrs, ..)| attrs.moves_through());
        let mut unqueued = false;
        if let Ok(mut effort) = self.efforts.get_mut(ent) {
            effort.stepped = Some(now);
            effort.run = 0;
            unqueued = effort.queued.take().is_some();
            effort.moved |= through;
        }
        if unqueued {
            self.tell_queued(ent, None);
        }
        if !through {
            self.abandon(ent);
        }
    }

    /// `ent` dashed (`crate::Dashed`): the skill it has under way ends with
    /// nothing done
    pub fn dash(&mut self, ent: Entity) {
        self.end(ent, Outcome::Cancelled);
    }

    /// The part of `damage` from `source`'s `ability` that `target` holds
    /// back, by Grit's core, to take over the coming ticks of the one
    /// wound Grit keeps (`landing::Deferred`). None of it for one without
    /// Grit.
    pub(super) fn defer(&mut self, source: Entity, target: Entity, ability: AbilityType, damage: f32) -> f32 {
        let tuning = *self.tuning;
        let core = self.actors.get(target).map_or(0, |(_, attrs, ..)| attrs.rungs(Commitment::Grit).core);
        if core == 0 || damage <= 0.0 {
            return 0.0;
        }
        let deferred = damage * rung(tuning.grit_part, tuning.grit_part_step, core).clamp(0.0, 1.0);
        let now = self.game_now();
        let every = Duration::from_secs_f32(tuning.grit_tick.max(0.1));
        let Ok(mut held) = self.deferred.get_mut(target) else { return 0.0 };
        held.hold(source, ability, deferred, now, every);
        deferred
    }

    /// Lays `stacks` of bleed on `target` as `source`'s `ability`, each
    /// dealing `tick` a second for `secs`. They tick with the bleeds
    /// already on `target`, whose status counts them.
    pub(super) fn bleed(&mut self, source: Entity, target: Entity, ability: AbilityType, stacks: u32, tick: f32, secs: f32) {
        if stacks == 0 || tick <= 0.0 {
            return;
        }
        let fresh = self.game_now() + Duration::from_secs(1);
        let next = self.wounds.get(target).ok().and_then(|wounds| wounds.0.iter().map(|wound| wound.next).min()).unwrap_or(fresh);
        let wound = Wound {
            source,
            ability,
            damage: tick,
            stacks,
            next,
            ticks: secs.round().clamp(1.0, u8::MAX as f32) as u8,
        };
        let Ok(mut wounds) = self.wounds.get_mut(target) else { return };
        wounds.0.push(wound);
        let shown = wounds.shown();
        landing::update(target, &mut self.statuses, &mut self.writer, |status| status.bleeds = shown);
    }

    /// A hit `source` lands on `target` forgives the furthest tick of what
    /// its Grit holds back that holds anything, and says what the hit
    /// lands harder by: by its capstone, a share of what was forgiven.
    pub(super) fn wear(&mut self, source: Entity, target: Entity) -> f32 {
        let tuning = *self.tuning;
        let Ok((_, &attrs, ..)) = self.actors.get(source) else { return 0.0 };
        let grit = attrs.rungs(Commitment::Grit);
        if grit.core == 0 || source == target {
            return 0.0;
        }
        let worn = self.deferred.get_mut(source).map_or(0.0, |mut held| held.forgive());
        worn * rung(tuning.grit_return, tuning.grit_return_step, grit.capstone)
    }

    /// Drags every foe of `cast`'s user standing round `hex`, as far off
    /// as Exertion's capstone reaches, onto it: each slides there as a
    /// drag slides it (`Abilities::drag`). Nothing without the capstone.
    pub(super) fn gather(&mut self, cast: &Cast, hex: Loc) {
        let tuning = *self.tuning;
        let reach = rung(tuning.exertion_pull, tuning.exertion_pull_step, cast.attrs.rungs(Commitment::Exertion).capstone).round() as i64;
        if reach <= 0 {
            return;
        }
        let near: Vec<Entity> = self.nntree.within_tiles(hex, reach)
            .map(|nn| nn.ent)
            .filter(|&other| other != cast.ent)
            .filter(|&other| self.actors.get(other).is_ok_and(|(&at, _, _, side, ..)| {
                (at.q, at.r) != (hex.q, hex.r) && cast.side.zip(side.copied()).is_some_and(|(own, theirs)| own.is_hostile_to(theirs))
            }))
            .collect();
        for foe in near {
            let Some((at, leash)) = self.dragged(foe) else { continue };
            if let Some(landing) = crate::leap::onto(&self.map, *at, *hex, reach as usize, leash) {
                self.slide(foe, at, landing);
            }
        }
    }
}
