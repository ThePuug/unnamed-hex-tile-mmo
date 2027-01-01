//! Every ability an actor uses goes through one gate, [`Abilities::cast`].
//! The gate asks, in order and the same of every ability: is the caster
//! alive; is it on the bar, for a player (`Loadout`); is the caster unheld,
//! and neither swimming nor gliding; is it activating nothing, which a
//! stance alone need not wait for; is the skill recharged; does the caster
//! hold its endurance; does a pin hold it, for a skill that is only a move;
//! is its target a living hostile within the skill's reach and the caster's
//! arc, for one with a reach (`AbilityType::reach`); and has it room, a move
//! its landing and a rune its tile ahead.
//!
//! Let through, a skill is paid for and its activation starts
//! (`Activating`), told to every client once. It lands when the activation
//! ends ([`Abilities::finish`]): one with a reach on the target it named,
//! if that one lives and stands within reach and arc then, else it misses.
//! A skill with no activation lands as it is used. Its user stands until it
//! lands (`Activation::roots`), which whatever walks it sees to. However an
//! activation
//! ends, landed, missed, interrupted ([`Abilities::interrupt`]) or
//! cancelled (`crate::Dashed`), the skill's recharge starts there.
//!
//! Every attack lands through
//! [`Abilities::attack`]: the one place a block stops it, damage is dealt
//! and what it carries takes hold. A hit lands on its target's whole hex:
//! whatever names one hostile strikes every hostile standing on its tile
//! ([`Abilities::on_hex`]), each an attack of its own.
//!
//! A blow alone names no one: it lands on every foe its sweep covers as it
//! ends ([`blow`]). No body takes an attack for another.
//!
//! What each ability costs, how long it activates and recharges and how
//! far it reaches are the ability's own to say (`Tuning::cost`,
//! `Tuning::activation`, `Tuning::recharge`, `AbilityType::reach`), the
//! same in every build. Its module here holds only what it does. What a
//! build adds is here: its contests where two actors meet
//! (`damage::contest`), and its commitments ([`commitment`]).
//!
//! One system, [`use_abilities`], runs all of it in a stated order: the
//! activations that have ended land, soonest first; then what
//! players asked for; then each NPC strikes the next blow of
//! its cycle where that is due ([`npc`]).

pub mod block;
pub mod blow;
pub mod commitment;
pub mod leap;
pub mod npc;
pub mod pounce;
pub mod sidestep;
pub mod stance;
pub mod strike;
pub mod wound;
pub mod yank;

use std::time::Duration;

use bevy::{ecs::system::SystemParam, prelude::*};
use common_bevy::{
    commitment::{rung, Commitment},
    components::{
        activation::{Activating, Activation, Cycle, Effort, Recharge, Recharges},
        behaviour::Side,
        entity_type::EntityType,
        heading::Heading,
        resources::{CombatState, Endurance, Guard, Health, RespawnTimer},
        status::{Stance, Status},
        target::Target,
        ActorAttributes, AttackRange, Attribute, Loc,
    },
    message::{AbilityType, Component as MessageComponent, Do, Event as GameEvent, Outcome, SkillKind, Try},
    moment::{lasting, Moment},
    resources::map::Map,
    systems::{bodies, combat::damage, targeting},
    tuning::Tuning,
};

use crate::{
    behaviour::{chase::Chase, perception::{Sight, Skill}, Bar},
    engagement::{Engagement, EngagementMember},
    landing::{self, How},
};

pub use common_bevy::systems::combat::gate::{admits, AbilityFailReason, Standing};

/// What an attack carries to its target: its damage, and what lands with
/// it, a wound's damage in all, seconds of stun and tiles of drag (toward
/// its striker where positive).
#[derive(Clone, Copy, Debug, Default)]
pub struct Blow {
    pub damage: f32,
    pub stun: f32,
    pub drag: i8,
    /// Stacks of bleed it leaves, what each deals a tick, and the
    /// seconds they run before its striker's Grasp lengthens them
    pub bleeds: u32,
    pub bleed_tick: f32,
    pub bleed_secs: f32,
    /// Whether a parry stops it, which is a blow's to say
    /// ([`blow::strike`]): its target's own, or one beside that
    pub parried: bool,
}

/// One use of an ability: who uses it, from where, facing which way, at
/// whom.
#[derive(Clone, Copy, Debug)]
pub struct Cast {
    pub ent: Entity,
    pub ability: AbilityType,
    pub loc: Loc,
    pub heading: Option<Heading>,
    pub attrs: ActorAttributes,
    pub side: Option<Side>,
    /// The caster's own reach, in tiles
    pub reach: i32,
    /// Whoever it is used on
    pub target: Option<Entity>,
    /// Where that one stands, for an ability with a reach whose target is
    /// a living hostile
    pub target_loc: Option<Loc>,
    /// What its user's commitments make of it as it lands
    /// ([`Abilities::strength`]): everything it does is this much of its
    /// own numbers, its damage and the size of its effects, never how
    /// long they last
    pub strength: f32,
}

impl Cast {
    /// The living hostile it is used on and where it stands
    pub fn struck(&self) -> Result<(Entity, Loc), AbilityFailReason> {
        self.target.zip(self.target_loc).ok_or(AbilityFailReason::NoTargets)
    }
}

/// Everything an ability reads or changes as it is used.
#[derive(SystemParam)]
pub struct Abilities<'w, 's> {
    pub commands: Commands<'w, 's>,
    pub writer: MessageWriter<'w, Do>,
    pub actors: Query<'w, 's, (
        &'static Loc,
        &'static ActorAttributes,
        Option<&'static Heading>,
        Option<&'static Side>,
        Option<&'static AttackRange>,
        Has<RespawnTimer>,
    )>,
    pub health: Query<'w, 's, &'static mut Health>,
    pub endurance: Query<'w, 's, &'static mut Endurance>,
    pub skills: Query<'w, 's, (Entity, &'static mut Activating, &'static mut Recharges)>,
    pub efforts: Query<'w, 's, &'static mut Effort>,
    pub wounds: Query<'w, 's, &'static mut landing::Wounds>,
    pub deferred: Query<'w, 's, &'static mut landing::Deferred>,
    pub hurts: Query<'w, 's, &'static mut landing::Hurt>,
    pub fought: Query<'w, 's, &'static mut landing::Fought>,
    pub turns: Query<'w, 's, &'static mut common_bevy::components::Turn>,
    pub statuses: Query<'w, 's, &'static mut Status>,
    pub combat: Query<'w, 's, &'static mut CombatState>,
    pub guards: Query<'w, 's, &'static mut Guard>,
    pub cycles: Query<'w, 's, &'static mut Cycle>,
    pub surges: Query<'w, 's, &'static stance::Surged>,
    pub targets: Query<'w, 's, (Entity, &'static Target)>,
    pub npcs: Query<'w, 's, (Entity, &'static Bar), With<Chase>>,
    pub sights: Query<'w, 's, (&'static Skill, &'static mut Sight)>,
    pub leashed: Query<'w, 's, (&'static Chase, &'static EngagementMember)>,
    pub dens: Query<'w, 's, &'static Loc, With<Engagement>>,
    pub engagements: Query<'w, 's, &'static Engagement>,
    pub loadouts: Query<'w, 's, &'static common_bevy::components::loadout::Loadout>,
    pub positions: Query<'w, 's, &'static common_bevy::components::position::Position>,
    pub airs: Query<'w, 's, &'static common_bevy::components::AirTime>,
    /// Who each actor is, which with what it rides says how deep water
    /// floats it
    pub bodies: Query<'w, 's, &'static EntityType>,
    /// Every rune standing, where, and whose: a strike's target where it
    /// names one ([`Abilities::foe`]), and the tiles a rune is refused on
    pub runes: Query<'w, 's, (Entity, &'static Loc, &'static mut crate::runes::RuneStone)>,
    pub rune_sides: Query<'w, 's, &'static Side, With<crate::runes::RuneStone>>,
    pub nntree: Res<'w, common_bevy::plugins::nntree::NNTree>,
    /// Whose body shuts which tile
    pub held: Res<'w, bodies::Held>,
    /// Where each actor's body lies
    pub lain: Query<'w, 's, bodies::Lain>,
    pub map: Res<'w, Map>,
    pub time: Res<'w, Time>,
    pub runtime: Res<'w, crate::RunTime>,
    pub dice: Res<'w, crate::dice::Dice>,
    pub tuning: Res<'w, Tuning>,
    pub rolls: Query<'w, 's, &'static mut crate::dice::Rolls>,
}

/// A player's press, held until its moment on the game clock.
#[derive(Clone, Copy, Debug)]
pub struct Pressed {
    ent: Entity,
    ability: AbilityType,
    target: Option<Entity>,
    at: Moment,
}

/// The furthest ahead of the server's clock a press is taken at its word: a
/// client's runs ahead by its trip here and a margin (`Server::lead`).
const PRESSED_AHEAD: Duration = Duration::from_millis(500);

/// Lands every activation that has ended, then uses every ability due or
/// asked for this frame: what players asked, each at the moment it was pressed or as it arrived, whichever is
/// later, then each NPC's next blow. What lands and what is pressed go in
/// the order of their moments, so a parry pressed before a blow lands is up
/// for it, and one pressed after is not, whatever frame both fall in.
pub fn use_abilities(mut reader: MessageReader<Try>, mut held: Local<Vec<Pressed>>, mut abilities: Abilities) {
    let now = abilities.game_now();
    let mut let_go = Vec::new();
    for message in reader.read() {
        match message.event {
            GameEvent::UseAbility { ent, ability, target, at } => {
                held.push(Pressed { ent, ability, target, at: at.max(now).min(now + PRESSED_AHEAD) });
            }
            GameEvent::Release { ent } => let_go.push(ent),
            _ => {}
        }
    }
    held.sort_by_key(|pressed| pressed.at);
    let due = held.partition_point(|pressed| pressed.at <= now);
    for pressed in held.drain(..due) {
        abilities.finish(pressed.at);
        abilities.cast_as(pressed.ent, pressed.ability, pressed.target, false, pressed.at).ok();
    }
    abilities.finish(now);
    for ent in let_go {
        abilities.let_go(ent);
    }
    abilities.creatures();
}

/// What a dash of the actor a `crate::Dashed` names does to its skills
/// ([`Abilities::dash`]).
pub fn dashed(trigger: On<crate::Dashed>, mut abilities: Abilities) {
    abilities.dash(trigger.event().ent);
}

impl Abilities<'_, '_> {
    /// Uses `ability` for `ent` now if the gate lets it. Returns whether
    /// it was used; a refusal is told to no one.
    pub fn ask(&mut self, ent: Entity, ability: AbilityType, asked: Option<Entity>) -> bool {
        self.cast(ent, ability, asked).is_ok()
    }

    /// The blows `ent` strikes, in the order of its cycle: a player's swing,
    /// or an NPC's own. None for any other.
    fn pattern(&self, ent: Entity) -> &[AbilityType] {
        if self.loadouts.contains(ent) {
            return &AbilityType::SWING;
        }
        self.npcs.get(ent).map_or(&[], |(_, bar)| &bar.0)
    }

    /// Lands every activation whose time has run by `now`, the soonest ended first,
    /// and starts its skill's recharge. One a skill landing before it this
    /// frame interrupted lands nothing. An activation its user still holds
    /// at its end runs on to the hold's limit instead
    /// ([`commitment`]), and the skill queued behind one that landed
    /// starts as it does.
    fn finish(&mut self, now: Moment) {
        let mut due: Vec<(Moment, Entity)> = self.skills.iter()
            .filter_map(|(ent, activating, _)| activating.0.filter(|activation| activation.ends() <= now).map(|activation| (activation.ends(), ent)))
            .collect();
        due.sort();
        for (_, ent) in due {
            let Some(activation) = self.activation_of(ent) else { continue };
            if self.stretch(ent, &activation) {
                continue;
            }
            self.land_activation(ent, false);
        }
    }

    /// Ends the activation `ent` has under way by landing it: its recharge
    /// starts, it resolves from where its user and target stand, as strong
    /// as its user's commitments make it, and the skill queued behind it
    /// starts. `forced` where an interruption released a held one.
    fn land_activation(&mut self, ent: Entity, forced: bool) {
        let Some((activation, effort)) = self.conclude(ent) else { return };
        self.recharge(ent, activation.ability, activation.target);
        if let Some(mut cast) = self.caster(ent, activation.ability, activation.target) {
            cast.strength = self.strength(&cast, Some(&activation), &effort, forced);
            self.resolve(&cast, &effort);
        }
        if let Some((ability, target)) = effort.queued.filter(|_| !forced) {
            self.tell_queued(ent, None);
            if self.cast_as(ent, ability, target, true, activation.ends()).is_err() {
                self.break_run(ent);
            }
        }
    }

    /// The gate. `asked` is the actor the ability is used on. Errs with
    /// the reason it was refused, or with none where there is nothing to
    /// tell: a dead caster.
    pub fn cast(&mut self, ent: Entity, ability: AbilityType, asked: Option<Entity>) -> Result<(), Option<AbilityFailReason>> {
        let now = self.game_now();
        self.cast_as(ent, ability, asked, false, now)
    }

    /// [`Abilities::cast`] as of `now`, `queued` where the skill comes off
    /// its user's queue as the one before it lands
    fn cast_as(&mut self, ent: Entity, asked_for: AbilityType, asked: Option<Entity>, queued: bool, now: Moment) -> Result<(), Option<AbilityFailReason>> {
        let tuning = *self.tuning;
        // Which blow of its cycle an actor strikes is the server's to say,
        // whichever it asks for
        let player = self.loadouts.get(ent).ok();
        let pattern = if asked_for.kind() == SkillKind::Blow { self.pattern(ent).to_vec() } else { Vec::new() };
        let cycle = self.cycles.get(ent).copied().unwrap_or_default();
        let lapses = player.map(|_| lasting(tuning.chain_secs));
        let struck = cycle.next(&pattern, now, lapses);
        let ability = struck.map_or(asked_for, |(_, blow)| blow);
        let Some(mut cast) = self.caster(ent, ability, asked) else { return Err(None) };
        let status = self.statuses.get(ent).ok().copied().unwrap_or_default();

        // A player uses only what its bar holds, its swing and its parry
        if player.is_some_and(|loadout| !loadout.holds(asked_for) && !matches!(asked_for, AbilityType::Cut | AbilityType::Parry)) {
            return Err(Some(AbilityFailReason::NotHeld));
        }

        // A blow is rested from before the next
        if struck.is_some() && self.activation_of(ent).is_none() && now < cycle.rested(&pattern, &tuning) {
            return Err(Some(AbilityFailReason::Recharging));
        }

        // The skill under way asked for again is abandoned; another asked
        // for near enough its end waits its turn behind it
        let mut under_way = self.activation_of(ent);
        // A parry breaks off its user's own blow, but not another parry
        if ability == AbilityType::Parry && under_way.is_some_and(|activation| activation.ability.kind() == SkillKind::Blow) {
            self.end(ent, Outcome::Cancelled);
            under_way = None;
        }
        if let Some(activation) = under_way.filter(|_| ability.kind() != SkillKind::Stance) {
            if activation.ability == ability && ability.pooled() {
                self.abandon(ent);
                return Ok(());
            }
            if now.until(activation.ends()).as_secs_f32() <= cast.attrs.queue_window(&tuning) {
                self.queue(ent, asked_for, asked);
                return Ok(());
            }
        }

        // An NPC's strike lands on what stands nearest in front of it
        if ability.strikes() && self.npcs.contains(ent) {
            cast.target = self.in_front(&cast);
        }
        // The first level of height between is free
        if ability.reach(&tuning, cast.reach).is_some() {
            cast.target_loc = self.foe(&cast).ok().map(|(_, target_loc)| target_loc);
        }
        let foe = cast.target_loc.map(|target_loc| (cast.loc.distance(&target_loc), targeting::faces(cast.heading.as_ref(), &cast.loc, &target_loc)));
        let standing = self.standing(ent, ability, &status, now);
        admits(&tuning, ability, &standing, cast.reach, foe).map_err(Some)?;
        self.room(&cast).map_err(Some)?;

        // Its price is paid as the skill starts, however it ends
        let paid = self.pay(ent, &cast.attrs, tuning.cost(ability));
        let haste = if queued { rung(tuning.cadence_haste, tuning.cadence_haste_step, cast.attrs.rungs(Commitment::Cadence).core).clamp(0.0, 0.9) } else { 0.0 };
        let length = lasting(cast.attrs.activation(&tuning, ability) * (1.0 - haste));
        let run = match (queued, self.efforts.get(ent).map_or(0, |effort| effort.run)) {
            (true, run) => run.saturating_add(1),
            (false, _) => 0,
        };
        // A queued skill's key is not down, and a swing's stays down for the
        // blows behind it, so neither is ever held
        let held = !queued && ability.pooled() && !length.is_zero() && cast.attrs.hold_limit(&tuning) > 1.0 && self.loadouts.contains(ent);
        let effort = Effort { paid, chain: if queued { run } else { 0 }, held, run, ..self.efforts.get(ent).map_or_else(|_| Effort::default(), |effort| effort.begun(length)) };
        if let Ok(mut own) = self.efforts.get_mut(ent) {
            *own = effort;
        }
        let activation = Activation { ability, target: cast.target, began: now, length };
        self.writer.write(Do { event: GameEvent::Activate { ent, activation } });
        if activation.length.is_zero() {
            self.recharge(ent, ability, cast.target);
            cast.strength = self.strength(&cast, None, &effort, false);
            self.resolve(&cast, &effort);
        } else {
            if let Ok((_, mut activating, _)) = self.skills.get_mut(ent) {
                activating.0 = Some(activation);
            }
            self.quicken(ent, &cast.attrs, length);
        }
        // A player's swing names no one, whatever it was pressed at
        let against = cast.target.filter(|_| !self.loadouts.contains(ent));
        let rests = cast.attrs.rests(&tuning, self.quickness(ent, against));
        if let Some(((place, _), mut cycle)) = struck.zip(self.cycles.get_mut(ent).ok()) {
            cycle.strike(place, activation.ends(), rests);
        }
        match ability {
            AbilityType::Parry => blow::raise(self, ent),
            AbilityType::Riposte => blow::guard(self, ent, length),
            _ => {}
        }
        // A creature shows itself as it winds up, or its blow would warn no one
        if struck.is_some() && self.npcs.contains(ent) && status.is_lurking() {
            landing::update(ent, &mut self.statuses, &mut self.writer, |status| status.lurk = None);
        }
        Ok(())
    }

    /// `ent` using `ability` on `target` from where it stands now; None
    /// for one that is no actor, or dead
    fn caster(&self, ent: Entity, ability: AbilityType, target: Option<Entity>) -> Option<Cast> {
        let (&loc, &attrs, heading, side, range, _) = self.actors.get(ent).ok()?;
        self.lives(ent).then_some(Cast {
            ent,
            ability,
            loc,
            heading: heading.copied(),
            attrs,
            side: side.copied(),
            reach: range.copied().unwrap_or_default().0,
            target,
            target_loc: None,
            strength: 1.0,
        })
    }

    /// Whether `ent`, under `status`, is held up by the water where it
    /// stands
    pub fn swims(&self, ent: Entity, status: &Status) -> bool {
        let draft = common_bevy::components::entity_type::actor::ActorIdentity::draft_of(self.bodies.get(ent).ok(), Some(status));
        self.positions.get(ent).is_ok_and(|&position| common_bevy::systems::movement::swimming(position, draft, &self.map))
    }

    /// How `ent` stands as the gate asks `ability` of it at `now`
    pub fn standing(&self, ent: Entity, ability: AbilityType, status: &Status, now: Moment) -> Standing {
        let (activating, recharged) = self.skills.get(ent)
            .map_or((false, true), |(_, activating, recharges)| (activating.0.is_some(), recharges.is_ready(ability, now)));
        let endurance = self.endurance.get(ent).map_or(0.0, |endurance| endurance.state);
        let health = self.health.get(ent).map_or(0.0, |health| health.state);
        Standing {
            held: status.is_held(),
            swimming: self.swims(ent, status),
            gliding: self.airs.get(ent).is_ok_and(|air| air.state == common_bevy::components::Air::Gliding),
            pinned: status.is_pinned(),
            activating,
            recharged,
            endurance: self.actors.get(ent).map_or(endurance, |(_, attrs, ..)| attrs.funds(&self.tuning, endurance, health)),
        }
    }

    /// Whether `cast` has somewhere to go, asked before it is paid for: a
    /// move its landing, a rune its tile ahead
    fn room(&self, cast: &Cast) -> Result<(), AbilityFailReason> {
        match cast.ability {
            AbilityType::Leap => leap::landing(self, cast).map(|_| ()),
            AbilityType::Sidestep | AbilityType::Pounce => self.foe(cast).map(|_| ()),
            ability => match ability.rune() {
                Some(rune) => crate::runes::room(self, cast, rune).map(|_| ()),
                None => Ok(()),
            },
        }
    }

    /// Where the target `cast` named stands, for a blow from where its user
    /// now does to land on it: living, `within` reach and its user's arc
    /// (`targeting::faces`), and for one that lands only from a
    /// flank (`AbilityType::flanks`) with its user past the target's
    /// forward faces. None where it misses.
    fn lands(&self, cast: &Cast, within: std::ops::RangeInclusive<i32>) -> Option<Loc> {
        let (target, target_loc) = self.foe(cast).ok()?;
        let facing = self.actors.get(target).ok().and_then(|(_, _, heading, ..)| heading);
        let lands = within.contains(&cast.loc.distance(&target_loc))
            && targeting::faces(cast.heading.as_ref(), &cast.loc, &target_loc)
            && (!cast.ability.flanks() || targeting::flanked(facing, &target_loc, &cast.loc));
        lands.then_some(target_loc)
    }

    /// What `cast` does as its activation ends, from where its user and
    /// its target then stand. One with a reach lands on the target it
    /// named or misses ([`Abilities::lands`]). A strike its user paid for in
    /// health then pulls the foes round its target's hex onto it, by
    /// Exertion's capstone.
    fn resolve(&mut self, cast: &Cast, effort: &Effort) {
        let tuning = *self.tuning;
        let mut cast = *cast;
        if let Some(within) = cast.ability.reach(&tuning, cast.reach) {
            cast.target_loc = self.lands(&cast, within);
            if cast.target_loc.is_none() {
                self.told(cast.ent, cast.ability, cast.target, 0.0, Outcome::Missed);
                return;
            }
        }
        match cast.ability {
            AbilityType::Frenzy | AbilityType::Overpower | AbilityType::Punish
            | AbilityType::Backstab | AbilityType::Kick | AbilityType::Defy | AbilityType::Lunge => {
                strike::strike(self, &cast);
                if let Some(hex) = cast.target_loc.filter(|_| effort.paid > 0.0) {
                    self.gather(&cast, hex);
                }
            }
            AbilityType::Counter | AbilityType::Clash => block::take(self, &cast),
            AbilityType::Leap => leap::leap(self, &cast),
            AbilityType::Sidestep => sidestep::step(self, &cast),
            AbilityType::Pounce => pounce::lunge(self, &cast),
            AbilityType::Yank => yank::pull(self, &cast),
            AbilityType::PerfectStride | AbilityType::Bloodlust | AbilityType::Brace | AbilityType::Surge
            | AbilityType::Vigil | AbilityType::Lurk => stance::take(self, &cast),
            AbilityType::Rend | AbilityType::Shiv | AbilityType::Skewer | AbilityType::Reprisal
            | AbilityType::Maul | AbilityType::Graze => {
                wound::strike(self, &cast);
                if let Some(hex) = cast.target_loc.filter(|_| effort.paid > 0.0) {
                    self.gather(&cast, hex);
                }
            }
            AbilityType::Cut | AbilityType::Backcut | AbilityType::Cleave | AbilityType::Bite | AbilityType::Flurry
            | AbilityType::Rush | AbilityType::Snap | AbilityType::Swipe | AbilityType::Slash | AbilityType::Riposte
            | AbilityType::Slam | AbilityType::Slip | AbilityType::Nick | AbilityType::Fade | AbilityType::Smash => blow::strike(self, &cast),
            // It went by with nothing to stop: one that stops a blow ends there
            AbilityType::Parry => self.told(cast.ent, cast.ability, None, 0.0, Outcome::Missed),
            AbilityType::Drag | AbilityType::Empower | AbilityType::Distract | AbilityType::Push
            | AbilityType::SharpenedBlades | AbilityType::Ward => {
                let cut = cast.ability.rune().is_some_and(|rune| crate::runes::cut(self, &cast, rune).is_ok());
                self.told(cast.ent, cast.ability, None, 0.0, if cut { Outcome::Landed } else { Outcome::Missed });
            }
        }
    }

    /// Whether `ent` is alive: it has health left and waits on no respawn
    pub fn lives(&self, ent: Entity) -> bool {
        self.health.get(ent).is_ok_and(|health| health.state > 0.0)
            && self.actors.get(ent).is_ok_and(|(.., respawning)| !respawning)
    }

    /// The living hostile `cast` was asked about, and where it stands: an
    /// actor, or a hostile rune, which a blow strikes down
    pub fn foe(&self, cast: &Cast) -> Result<(Entity, Loc), AbilityFailReason> {
        let target = cast.target.ok_or(AbilityFailReason::NoTargets)?;
        if let (Ok((_, &loc, _)), Ok(side)) = (self.runes.get(target), self.rune_sides.get(target)) {
            let hostile = cast.side.is_some_and(|own| own.is_hostile_to(*side));
            return if hostile { Ok((target, loc)) } else { Err(AbilityFailReason::NoTargets) };
        }
        let Ok((&loc, _, _, side, range, _)) = self.actors.get(target) else {
            return Err(AbilityFailReason::NoTargets);
        };
        let hostile = cast.side.zip(side.copied()).is_some_and(|(own, theirs)| own.is_hostile_to(theirs));
        let hidden = targeting::unseen(self.statuses.get(target).ok(), range.copied().unwrap_or_default().0, cast.loc.flat_distance(&loc));
        if !self.lives(target) || !hostile || hidden {
            return Err(AbilityFailReason::NoTargets);
        }
        // A body longer than a tile is struck where it is nearest
        Ok((target, self.lain.get(target).map_or(loc, |body| body.nearest(cast.loc))))
    }

    /// Everyone a hit of `cast`'s on `target` lands on: `target`, and every
    /// other living actor hostile to its user standing on `target`'s tile.
    /// A rune is struck alone.
    pub fn on_hex(&self, cast: &Cast, target: Entity) -> Vec<Entity> {
        let Ok((&at, ..)) = self.actors.get(target) else { return vec![target] };
        let others = self.nntree.within_tiles(at, 0)
            .map(|nn| nn.ent)
            .filter(|&other| other != target && other != cast.ent && self.lives(other))
            .filter(|&other| self.actors.get(other).is_ok_and(|(&loc, _, _, side, ..)| {
                self.lies_on(other, loc, at) && cast.side.zip(side.copied()).is_some_and(|(own, theirs)| own.is_hostile_to(theirs))
            }));
        std::iter::once(target).chain(others).collect()
    }

    /// Whether the body of `ent`, which stands at `loc`, lies on the column of
    /// `at`
    fn lies_on(&self, ent: Entity, loc: Loc, at: Loc) -> bool {
        let on = |tile: Loc| (tile.q, tile.r) == (at.q, at.r);
        self.lain.get(ent).map_or(on(loc), |body| body.tiles().any(on))
    }

    /// What an NPC's swing or strike lands on: the hostile nearest in front
    /// of it by the one rule a player targets by
    /// (`targeting::select_target`), a rune among them, the target it
    /// chases holding a tie. A player's lands on what its client chose by
    /// the same rule.
    fn in_front(&self, cast: &Cast) -> Option<Entity> {
        let side_of = |other: Entity| self.actors.get(other).ok().and_then(|(_, _, _, side, ..)| side.copied())
            .or_else(|| self.rune_sides.get(other).ok().copied());
        let seen = |other: Entity| self.actors.get(other).map_or(true, |(&at, _, _, _, range, _)| {
            self.lives(other) && !targeting::unseen(self.statuses.get(other).ok(), range.copied().unwrap_or_default().0, cast.loc.flat_distance(&at))
        });
        let hostile = |other: Entity| cast.side.zip(side_of(other)).is_some_and(|(own, theirs)| own.is_hostile_to(theirs)) && seen(other);
        targeting::select_target(cast.ent, cast.loc, cast.heading.unwrap_or_default(), &self.nntree, hostile, cast.target)
    }

    /// Takes `points` of `ent`'s guard, which a parry of its blow does and
    /// nothing struck at it. Broken by it, `ent` stands open for
    /// `Tuning::guard_open_secs`, held as by a stun, which ends the skill it
    /// was activating.
    pub fn unguard(&mut self, ent: Entity, points: f32) {
        let (rest, open) = (self.tuning.guard_rest_secs, self.tuning.guard_open_secs);
        let Ok(mut guard) = self.guards.get_mut(ent) else { return };
        if guard.broken() || points <= 0.0 {
            return;
        }
        let broke = guard.drain(points, rest, open);
        self.writer.write(Do { event: GameEvent::Incremental { ent, component: MessageComponent::Guard(*guard) } });
        if broke {
            self.stun(ent, open);
        }
    }

    /// Ends `ability`, which `ent` has under way, as done to `target`: its user
    /// is free at once
    pub fn free(&mut self, ent: Entity, ability: AbilityType, target: Entity) {
        if self.activation_of(ent).is_some_and(|activation| activation.ability == ability) {
            self.conclude(ent);
            self.told(ent, ability, Some(target), 0.0, Outcome::Landed);
        }
    }

    /// The leash `ent`'s moves keep inside: an NPC's, round its
    /// engagement's place. A player has none.
    pub fn leash(&self, ent: Entity) -> Option<crate::leap::Leash> {
        crate::leap::Leash::of(ent, &self.leashed, &self.dens)
    }

    /// The skill `ent` is activating, if any
    pub fn activation_of(&self, ent: Entity) -> Option<Activation> {
        self.skills.get(ent).ok().and_then(|(_, activating, _)| activating.0)
    }

    /// Takes the activation `ent` has under way off it, with what was put
    /// into it, leaving it activating nothing; None with none under way
    fn conclude(&mut self, ent: Entity) -> Option<(Activation, Effort)> {
        let activation = self.activation_of(ent)?;
        if let Ok((_, mut activating, _)) = self.skills.get_mut(ent) {
            activating.0 = None;
        }
        let effort = self.efforts.get(ent).map_or_else(|_| Effort::default(), |effort| *effort);
        if let Ok(mut own) = self.efforts.get_mut(ent) {
            *own = Effort { run: own.run, parried: own.parried, ..Effort::default() };
        }
        if self.statuses.get(ent).is_ok_and(|status| status.flow.is_some()) {
            landing::update(ent, &mut self.statuses, &mut self.writer, |status| status.flow = None);
        }
        if activation.ability == AbilityType::Riposte {
            landing::update(ent, &mut self.statuses, &mut self.writer, |status| status.block = None);
        }
        Some((activation, effort))
    }

    /// How far Intuition against Study goes `ent`'s way, as it uses a skill or
    /// a blow on `target`: its Talent against that foe's Knowledge and the
    /// level between them; on no foe, its Talent alone.
    fn quickness(&self, ent: Entity, target: Option<Entity>) -> f32 {
        let tuning = &*self.tuning;
        self.actors.get(ent).map_or(0.0, |(_, attrs, _, side, ..)| {
            let foe = target.and_then(|target| self.actors.get(target).ok())
                .filter(|(.., theirs, _, _)| side.zip(*theirs).is_some_and(|(own, theirs)| own.is_hostile_to(*theirs)));
            match foe {
                Some((_, theirs, ..)) => damage::contest(tuning, attrs.contest(tuning, Attribute::Talent), theirs.contest(tuning, Attribute::Knowledge), attrs.total_level() as i32 - theirs.total_level() as i32),
                None => attrs.contest(tuning, Attribute::Talent).min(1.0),
            }
        })
    }

    /// Starts `ability`'s recharge for `ent` and tells its clients: its
    /// own length, as Intuition against Study has it ([`Abilities::quickness`]).
    fn recharge(&mut self, ent: Entity, ability: AbilityType, target: Option<Entity>) {
        let tuning = *self.tuning;
        // A blow is paced by its cycle, and a parry by its own length
        if !ability.pooled() {
            return;
        }
        let length = tuning.recharge(ability) * (1.0 - tuning.recharge_band.clamp(0.0, 0.9) * self.quickness(ent, target));
        let recharge = Recharge { began: self.game_now(), length: Duration::from_secs_f32(length.max(0.0)) };
        if let Ok((_, _, mut recharges)) = self.skills.get_mut(ent) {
            recharges.start(ability, recharge);
        }
        self.writer.write(Do { event: GameEvent::Recharge { ent, ability, began: recharge.began, length: recharge.length } });
    }

    /// Ends the skill `ent` is activating with `outcome` and nothing done:
    /// its price stays paid, its recharge starts, and the skill queued
    /// behind it is let go with its chain
    pub fn end(&mut self, ent: Entity, outcome: Outcome) {
        let Some((activation, effort)) = self.conclude(ent) else { return };
        self.recharge(ent, activation.ability, activation.target);
        // A creature's cycle goes on past a blow it lost, the next in its own
        // time, or a player that breaks one off learns no cycle but its start
        if let Some(mut cycle) = self.cycles.get_mut(ent).ok().filter(|_| self.loadouts.contains(ent)) {
            cycle.restart();
        }
        self.told(ent, activation.ability, activation.target, 0.0, outcome);
        if effort.queued.is_some() {
            self.tell_queued(ent, None);
        }
        self.break_run(ent);
    }

    /// Interrupts the skill `ent` is activating, if any. One held past
    /// its length is released by it instead, where its user has
    /// Momentum's capstone.
    pub fn interrupt(&mut self, ent: Entity) {
        let released = self.efforts.get(ent).is_ok_and(|effort| effort.stretched)
            && self.actors.get(ent).is_ok_and(|(_, attrs, ..)| attrs.rungs(Commitment::Momentum).capstone > 0);
        if released {
            self.land_activation(ent, true);
            self.break_run(ent);
        } else {
            self.end(ent, Outcome::Interrupted);
        }
    }

    /// Tells every client how `ent`'s use of `ability` on `target` ended
    pub fn told(&mut self, ent: Entity, ability: AbilityType, target: Option<Entity>, damage: f32, outcome: Outcome) {
        self.writer.write(Do { event: GameEvent::Resolved { ent, ability, target, damage, outcome, dot: false, critical: false } });
    }

    /// An attack of `cast`'s resolves on `target`, from where its user
    /// stands: its blow and all it carries. A rune is struck
    /// down. A skill struck out of a Lurk ends it and lands harder by it; a
    /// Surge is spent on a skill strike; the level gap weighs the blow
    /// (`damage::level_factor`) and its damage is rolled within its range
    /// (`Tuning::damage_spread`), leaned by Practice against Toughness. A
    /// parry stops a blow whole (`Blow::parried`), a Vigil what comes from
    /// outside its arc, and a block on the target whatever it is
    /// (`Status::stop`), and the
    /// skill that blocked answers its striker: a Clash stuns it, a Counter
    /// strikes it for its share of the blow. A rune standing over either
    /// changes it (`crate::runes::over`). Else its damage lands
    /// ([`Abilities::land`]), then what it carries: a wound as long as its
    /// striker's Grasp makes it, a setback to the skill its target is
    /// activating, by Impact against Focus, a stun, a drag.
    pub fn attack(&mut self, cast: &Cast, target: Entity, blow: Blow) -> Outcome {
        let tuning = *self.tuning;
        let Cast { ent: source, ability, loc: from, attrs, .. } = *cast;
        if self.runes.contains(target) {
            self.writer.write(Do { event: GameEvent::Despawn { ent: target, died: true } });
            self.told(source, ability, Some(target), 0.0, Outcome::Landed);
            return Outcome::Landed;
        }
        let struck = self.actors.get(target).ok().map(|(&at, &attrs, heading, ..)| (at, attrs, heading.copied()));
        let Some((at, target_attrs, facing)) = struck.filter(|_| self.lives(target)) else {
            self.told(source, ability, Some(target), 0.0, Outcome::Missed);
            return Outcome::Missed;
        };
        self.met(source, target);
        let gap = attrs.total_level() as i32 - target_attrs.total_level() as i32;
        let mut dealt = blow.damage;
        let mut how = How::Struck;

        // An attack gives a lurker away
        if let Some(lurk) = self.statuses.get(source).ok().and_then(|status| status.stance(Stance::Lurk)) {
            landing::update(source, &mut self.statuses, &mut self.writer, |status| status.lurk = None);
            dealt *= 1.0 + lurk.pace;
        }
        // A Surge spends what its user's moves built on its next skill strike
        let surge = self.statuses.get(source).map_or(0.0, |status| status.surging());
        if surge > 0.0 && ability.strikes() {
            let tiles = self.surges.get(source).map_or(0, |surged| surged.tiles);
            landing::update(source, &mut self.statuses, &mut self.writer, |status| status.surge = None);
            dealt *= 1.0 + surge * tiles as f32;
        }
        let level = damage::level_factor(&tuning, attrs.total_level(), target_attrs.total_level());
        dealt *= level;
        // What the runes standing over the two change of it
        let (empowered, sharpened, warded) = crate::runes::over(self, cast, target);
        if empowered {
            dealt *= 1.0 + tuning.empower_share;
        }
        if let Some(ward) = warded {
            dealt *= 1.0 - tuning.ward_share.clamp(0.0, 1.0);
            self.writer.write(Do { event: GameEvent::Despawn { ent: ward, died: false } });
        }
        if let Ok(mut rolls) = self.rolls.get_mut(source) {
            let practice = damage::contest(&tuning, attrs.contest(&tuning, Attribute::Technique), target_attrs.contest(&tuning, Attribute::Vitality), gap);
            let draw = damage::leaned(self.dice.draw(&mut rolls, ("spread", source)).signed(), practice);
            dealt = damage::spread(dealt, tuning.damage_spread, draw);
            if self.dice.draw(&mut rolls, ("critical", source)).share() < attrs.precision(&tuning) {
                (dealt, how) = (dealt * tuning.critical, How::Critical);
            }
        }

        // One stood open by its broken guard is struck the harder
        if self.guards.get(target).is_ok_and(|guard| guard.broken()) {
            dealt *= 1.0 + tuning.guard_open_share;
        }

        let flanked = targeting::flanked(facing.as_ref(), &at, &from);
        // Nothing stops what comes out of the ground
        let stops = !ability.bursts();
        let vigil = stops && flanked && self.statuses.get(target).is_ok_and(|status| status.is_vigilant());
        let mut block = None;
        // A raised guard stops what comes from ahead alone, and whether a parry
        // does is asked of all it lands on at once
        let up = self.statuses.get(target).ok().and_then(|status| status.blocking()).filter(|block| block.ability != AbilityType::Parry);
        if stops && !vigil && !blow.parried && up.is_some_and(|block| block.ability != AbilityType::Riposte || !flanked) {
            landing::update(target, &mut self.statuses, &mut self.writer, |status| block = status.stop());
        }
        if vigil || blow.parried || block.is_some() {
            self.told(source, ability, Some(target), 0.0, Outcome::Blocked);
            match block.map(|block| (block.ability, block.power)) {
                Some((AbilityType::Clash, seconds)) => self.stun(source, seconds * target_attrs.grasp(&tuning)),
                Some((AbilityType::Counter, share)) => self.land(target, source, AbilityType::Counter, dealt * share, How::Struck),
                _ => {}
            }
            return Outcome::Blocked;
        }

        self.land(source, target, ability, dealt, how);
        if self.lives(target) {
            let longer = attrs.grasp(&tuning);
            self.bleed(source, target, ability, blow.bleeds, blow.bleed_tick * level, blow.bleed_secs * longer);
            if sharpened {
                let tick = attrs.base_potency(&tuning) * tuning.bleed_tick * level;
                self.bleed(source, target, ability, tuning.blades_bleeds.round() as u32, tick, tuning.wound_secs * longer);
            }
        }
        let impact = damage::contest(&tuning, attrs.contest(&tuning, Attribute::Power), target_attrs.contest(&tuning, Attribute::Resolve), gap);
        self.set_back(target, tuning.impact_setback * impact);
        if blow.stun > 0.0 {
            self.stun(target, blow.stun * attrs.grasp(&tuning));
        }
        if blow.drag != 0 {
            self.drag(target, from, blow.drag);
        }
        Outcome::Landed
    }

    /// `damage` from `source`'s `ability` lands on `target`: less by the
    /// target's Composure as its pool stands, part of it held back
    /// by its Grit ([`commitment`]), the rest from its health, told
    /// to every client, and its target remembers who hurt it. A share of it
    /// comes back to a source in a Bloodlust (`Status::lifesteal`), a source
    /// with Grit is forgiven a tick of what it holds back and by its capstone
    /// lands harder by it, and both are in combat.
    pub fn land(&mut self, source: Entity, target: Entity, ability: AbilityType, damage: f32, how: How) {
        let tuning = *self.tuning;
        let fullness = self.endurance.get(target).map_or(0.0, |pool| pool.state / pool.max.max(f32::EPSILON));
        let spared = self.actors.get(target).map_or(0.0, |(_, attrs, ..)| attrs.composure(&tuning, fullness));
        let fought = if damage > 0.0 { self.wear(source, target) } else { 0.0 };
        let damage = (damage + fought) * (1.0 - spared);
        let deferred = self.defer(source, target, ability, damage);
        let Ok(mut health) = self.health.get_mut(target) else { return };
        landing::damage(source, target, ability, damage - deferred, how, &mut health, &mut self.writer);
        if damage > 0.0 {
            let now = self.runtime.now(&self.time);
            if let Ok(mut hurt) = self.hurts.get_mut(target) {
                hurt.0 = Some((source, now));
            }
        }
        let lifesteal = self.statuses.get(source).map_or(0.0, |status| status.lifesteal());
        if lifesteal > 0.0 && damage > 0.0 {
            if let Ok(mut own) = self.health.get_mut(source) {
                if own.state > 0.0 {
                    own.state = (own.state + damage * lifesteal).min(own.max);
                    self.writer.write(Do { event: GameEvent::Incremental { ent: source, component: MessageComponent::Health(*own) } });
                }
            }
        }
        for ent in [source, target] {
            if let Ok(mut state) = self.combat.get_mut(ent) {
                crate::state::enter_combat(ent, &mut state, &self.time, &mut self.writer);
            }
        }
    }

    /// Notes that a blow passed between `one` and `other`, struck or parried,
    /// on whichever of them is a creature that met a player in it
    /// ([`landing::Fought`]).
    pub fn met(&mut self, one: Entity, other: Entity) {
        let now = self.game_now();
        for (creature, player) in [(one, other), (other, one)] {
            if self.loadouts.contains(player) && !self.loadouts.contains(creature) {
                if let Ok(mut fought) = self.fought.get_mut(creature) {
                    fought.with(player, now);
                }
            }
        }
    }

    /// Stuns `ent` for `seconds`, ending the skill it was activating. A
    /// braced actor takes none.
    pub fn stun(&mut self, ent: Entity, seconds: f32) {
        if seconds <= 0.0 || self.statuses.get(ent).is_ok_and(|status| status.is_braced()) {
            return;
        }
        landing::update(ent, &mut self.statuses, &mut self.writer, |status| {
            status.hold(seconds);
        });
        self.interrupt(ent);
    }

    /// Slows `ent` to `pace` of its own for `seconds`, over any slow it
    /// has (`Status::slow`). A braced actor takes none.
    pub fn slow(&mut self, ent: Entity, pace: f32, seconds: f32) {
        if seconds <= 0.0 || !self.lives(ent) {
            return;
        }
        let floor = self.tuning.slow_floor;
        landing::update(ent, &mut self.statuses, &mut self.writer, |status| {
            status.slow(pace, seconds, floor);
        });
    }

    /// Drags `ent` up to `tiles` over the ground, toward `from` where
    /// positive, stopping beside it, or away along the line from it,
    /// inside its leash. It slides there at `Tuning::drag_pace`, so a
    /// longer drag takes longer, held in place until it arrives, and the
    /// skill it was activating ends. A braced actor stands, one with
    /// nowhere to go is not moved, and neither is one with no heading: a
    /// nest, which stands where its den does.
    pub fn drag(&mut self, ent: Entity, from: Loc, tiles: i8) {
        if tiles == 0 {
            return;
        }
        let Some((at, leash)) = self.dragged(ent) else { return };
        let steps = tiles.unsigned_abs() as usize;
        let landing = if tiles > 0 { crate::leap::toward(&self.map, *at, *from, steps, leash) } else { crate::leap::away(&self.map, *at, *from, steps, leash) };
        if let Some(landing) = landing {
            self.slide(ent, at, landing);
        }
    }

    /// Where `ent` stands and its leash, where a drag may move it: alive,
    /// unbraced, and with a heading
    fn dragged(&self, ent: Entity) -> Option<(Loc, Option<crate::leap::Leash>)> {
        if !self.lives(ent) || self.statuses.get(ent).is_ok_and(|status| status.is_braced()) {
            return None;
        }
        let Ok((&at, _, Some(_), ..)) = self.actors.get(ent) else { return None };
        Some((at, self.leash(ent)))
    }

    /// Slides `ent` from `at` to `landing` at the drag's pace, held until
    /// it arrives, ending the skill it was activating
    fn slide(&mut self, ent: Entity, at: Loc, landing: qrz::Qrz) {
        let seconds = at.flat_distance(&landing) as f32 / self.tuning.drag_pace;
        landing::update(ent, &mut self.statuses, &mut self.writer, |status| {
            status.hold(seconds);
        });
        crate::leap::slide(ent, landing, (seconds * 1000.0).round().min(u16::MAX as f32) as u16, None, &mut self.commands, &mut self.writer);
        self.interrupt(ent);
    }

    /// The game's clock, the one an activation's and a recharge's moments
    /// are on
    pub fn game_now(&self) -> Moment {
        self.runtime.now(&self.time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::components::rune::Rune;
    use bevy::ecs::system::RunSystemOnce;
    use common_bevy::plugins::nntree::{NNTreePlugin, NearestNeighbor};
    use qrz::Qrz;

    /// Every `Do` the server has said, in order.
    #[derive(Resource, Default)]
    struct Said(Vec<GameEvent>);

    fn record(mut reader: MessageReader<Do>, mut said: ResMut<Said>) {
        said.0.extend(reader.read().map(|message| message.event.clone()));
    }

    fn arena() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, NNTreePlugin, crate::plugin::CombatPlugin));
        app.insert_resource(Tuning::DEFAULT);
        let tiles = Map::new(qrz::Map::new(1.0, 0.8));
        for q in -12..=12 {
            for r in -12..=12 {
                tiles.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(default()));
            }
        }
        app.insert_resource(tiles);
        app.insert_resource(common_bevy::components::resources::SpawnPoint(Qrz { q: 0, r: 0, z: 1 }));
        app.init_resource::<Said>();
        app.add_systems(PostUpdate, record);
        app
    }

    /// An actor on `side` standing at `(q, 0)`, facing up the q axis.
    fn actor(app: &mut App, side: Side, q: i32) -> Entity {
        let loc = Loc::new(Qrz { q, r: 0, z: 1 });
        let ent = app.world_mut().spawn((
            loc,
            ActorAttributes::default(),
            side,
            Health { state: 1000.0, max: 1000.0 },
            Endurance::full(100.0),
            Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }),
            CombatState::default(),
        )).id();
        app.world_mut().entity_mut(ent).insert(NearestNeighbor::new(ent, loc));
        ent
    }

    /// An NPC on the wild side at `(q, 0)`, facing up the q axis
    fn npc(app: &mut App, q: i32) -> Entity {
        let ent = actor(app, Side::WILD, q);
        app.world_mut().entity_mut(ent).insert((
            Chase { acquisition_range: 10, leash_distance: 30, roams: false },
            EntityType::default(),
            crate::behaviour::Bar::of(common_bevy::components::entity_type::actor::ActorIdentity::Npc(common_bevy::archetype::EnemyArchetype::Berserker)),
        ));
        ent
    }

    fn game_now(app: &App) -> Moment {
        app.world().resource::<crate::RunTime>().now(app.world().resource::<Time>())
    }

    /// Sets the game's clock in `app` on to `at`. The clock reads its
    /// `Time` in whole milliseconds (`RunTime::now`), so the offset is
    /// taken against that reading, or it lands a millisecond short.
    fn clock_to(app: &mut App, at: Moment) {
        let elapsed = app.world().resource::<Time>().elapsed().as_millis() as u64;
        app.world_mut().resource_mut::<crate::RunTime>().elapsed_offset = at.since(Moment::from_millis(elapsed)).as_millis();
    }

    /// Runs a frame and returns what the server said in it
    fn frame(app: &mut App) -> Vec<GameEvent> {
        app.world_mut().resource_mut::<Said>().0.clear();
        app.update();
        std::mem::take(&mut app.world_mut().resource_mut::<Said>().0)
    }

    fn ask(app: &mut App, ent: Entity, ability: AbilityType, target: Option<Entity>) -> Vec<GameEvent> {
        app.world_mut().write_message(Try { event: GameEvent::UseAbility { ent, ability, target, at: Moment::ZERO } });
        frame(app)
    }

    fn activating(app: &App, ent: Entity) -> Option<Activation> {
        app.world().get::<Activating>(ent).unwrap().0
    }

    /// Runs the clock to the end of the skill `ent` is activating and
    /// returns what the server said as it ended
    fn finish(app: &mut App, ent: Entity) -> Vec<GameEvent> {
        let ends = activating(app, ent).expect("activating").ends();
        clock_to(app, ends);
        frame(app)
    }

    /// [`ask`], then its activation run to its end
    fn used(app: &mut App, ent: Entity, ability: AbilityType, target: Option<Entity>) -> Vec<GameEvent> {
        let mut said = ask(app, ent, ability, target);
        if activating(app, ent).is_some() {
            said.extend(finish(app, ent));
        }
        said
    }

    /// Runs the clock on past `ability`'s recharge
    fn recharged(app: &mut App, ability: AbilityType) {
        let ready = game_now(app) + Duration::from_secs_f32(Tuning::DEFAULT.recharge(ability));
        clock_to(app, ready);
        app.update();
    }

    /// Why the gate refuses `ent` the use of `ability`, asked of the gate
    /// itself; None where it has nothing to say, or lets it through.
    fn refused(app: &mut App, ent: Entity, ability: AbilityType, target: Option<Entity>) -> Option<AbilityFailReason> {
        app.world_mut()
            .run_system_once(move |abilities: Abilities| {
                let now = abilities.game_now();
                let mut cast = abilities.caster(ent, ability, target)?;
                let status = abilities.statuses.get(ent).ok().copied().unwrap_or_default();
                cast.target_loc = abilities.foe(&cast).ok().map(|(_, loc)| loc);
                let foe = cast.target_loc.map(|loc| (cast.loc.distance(&loc), targeting::faces(cast.heading.as_ref(), &cast.loc, &loc)));
                admits(&abilities.tuning, ability, &abilities.standing(ent, ability, &status, now), cast.reach, foe)
                    .and_then(|_| abilities.room(&cast)).err()
            })
            .unwrap()
    }

    /// How `by`'s use of `with` ended in `said`, and for what damage
    fn ended(said: &[GameEvent], by: Entity, with: AbilityType) -> Option<(Outcome, f32)> {
        said.iter().find_map(|event| match event {
            GameEvent::Resolved { ent, ability, outcome, damage, .. } if (*ent, *ability) == (by, with) => Some((*outcome, *damage)),
            _ => None,
        })
    }

    fn outcome(said: &[GameEvent], by: Entity, with: AbilityType) -> Option<Outcome> {
        ended(said, by, with).map(|(outcome, _)| outcome)
    }

    fn health(app: &App, ent: Entity) -> f32 {
        app.world().get::<Health>(ent).unwrap().state
    }

    fn endurance(app: &App, ent: Entity) -> f32 {
        app.world().get::<Endurance>(ent).unwrap().state
    }

    fn status(app: &App, ent: Entity) -> Status {
        app.world().get::<Status>(ent).copied().unwrap_or_default()
    }

    fn q_of(app: &App, ent: Entity) -> i32 {
        app.world().get::<Loc>(ent).unwrap().q
    }

    fn turned_to(app: &mut App, ent: Entity, q: i32) {
        app.world_mut().entity_mut(ent).insert(Heading::from_hex(Qrz { q, r: 0, z: 0 }));
    }

    fn moved_to(app: &mut App, ent: Entity, q: i32) {
        app.world_mut().entity_mut(ent).insert(Loc::new(Qrz { q, r: 0, z: 1 }));
    }

    /// The rune standing at `(q, 0)`, if one does
    fn rune_at(app: &mut App, q: i32) -> Option<Entity> {
        let mut runes = app.world_mut().query::<(Entity, &Loc, &crate::runes::RuneStone)>();
        runes.iter(app.world()).find(|(_, loc, _)| loc.q == q && loc.r == 0).map(|(ent, ..)| ent)
    }

    /// A caster at the origin and a foe a tile ahead, each facing the other
    fn duel(app: &mut App) -> (Entity, Entity) {
        let caster = actor(app, Side::PLAYERS, 0);
        let foe = actor(app, Side::WILD, 1);
        turned_to(app, foe, -1);
        app.update();
        (caster, foe)
    }

    #[test]
    fn a_strike_needs_a_living_hostile_within_reach_and_arc_and_lands_when_its_activation_ends() {
        let mut app = arena();
        let caster = actor(&mut app, Side::PLAYERS, 0);
        let ally = actor(&mut app, Side::PLAYERS, 1);
        let far = actor(&mut app, Side::WILD, 3);
        let behind = actor(&mut app, Side::WILD, -1);
        let near = actor(&mut app, Side::WILD, 1);
        app.update();

        let bite = |app: &mut App, target| refused(app, caster, AbilityType::Frenzy, target);
        assert_eq!(bite(&mut app, None), Some(AbilityFailReason::NoTargets), "no target named");
        assert_eq!(bite(&mut app, Some(ally)), Some(AbilityFailReason::NoTargets), "an ally is no target");
        assert_eq!(bite(&mut app, Some(far)), Some(AbilityFailReason::OutOfRange));
        assert_eq!(bite(&mut app, Some(behind)), Some(AbilityFailReason::NotFacing));

        let said = ask(&mut app, caster, AbilityType::Frenzy, Some(near));
        let told = said.iter().any(|event| matches!(event, GameEvent::Activate { ent, activation } if *ent == caster && activation.ability == AbilityType::Frenzy && activation.target == Some(near)));
        assert!(told, "its activation is told once, whole");
        assert!(endurance(&app, caster) < 100.0, "it is paid for as it starts");
        assert_eq!(health(&app, near), 1000.0, "nothing lands while it activates");
        assert_eq!(ended(&said, caster, AbilityType::Frenzy), None);

        let said = finish(&mut app, caster);
        let (outcome, damage) = ended(&said, caster, AbilityType::Frenzy).expect("it ends");
        assert_eq!(outcome, Outcome::Landed);
        assert!(damage > 0.0 && health(&app, near) < 1000.0, "its blow lands at once as the activation ends");
        assert!(said.iter().any(|event| matches!(event, GameEvent::Recharge { ent, ability: AbilityType::Frenzy, .. } if *ent == caster)), "and its recharge is told");
        assert_eq!(activating(&app, caster), None);
    }

    #[test]
    fn a_strike_misses_a_target_that_left_reach_or_arc_before_its_activation_ended() {
        let mut app = arena();
        let caster = actor(&mut app, Side::PLAYERS, 0);
        let near = actor(&mut app, Side::WILD, 1);
        app.update();

        ask(&mut app, caster, AbilityType::Overpower, Some(near));
        let paid = endurance(&app, caster);
        moved_to(&mut app, near, 5);
        let said = finish(&mut app, caster);
        assert_eq!(outcome(&said, caster, AbilityType::Overpower), Some(Outcome::Missed), "out of reach as it ends");
        assert_eq!(health(&app, near), 1000.0);
        assert_eq!(endurance(&app, caster), paid, "a miss keeps its endurance spent");
        assert_eq!(refused(&mut app, caster, AbilityType::Overpower, Some(near)), Some(AbilityFailReason::Recharging), "and recharges as one that landed");

        moved_to(&mut app, near, 1);
        ask(&mut app, caster, AbilityType::Frenzy, Some(near));
        moved_to(&mut app, near, -1);
        let said = finish(&mut app, caster);
        assert_eq!(outcome(&said, caster, AbilityType::Frenzy), Some(Outcome::Missed), "round past its arc as it ends");
    }

    #[test]
    fn activating_commits_its_user_and_a_recharge_locks_its_own_skill_alone() {
        let mut app = arena();
        let (caster, near) = duel(&mut app);

        ask(&mut app, caster, AbilityType::Overpower, Some(near));
        assert_eq!(refused(&mut app, caster, AbilityType::Frenzy, Some(near)), Some(AbilityFailReason::Activating), "it uses no other skill");
        assert_eq!(refused(&mut app, caster, AbilityType::Brace, None), None, "a stance alone is taken mid-activation");
        ask(&mut app, caster, AbilityType::Brace, None);
        assert_eq!(refused(&mut app, caster, AbilityType::Brace, None), Some(AbilityFailReason::Recharging), "it took hold");
        assert_eq!(activating(&app, caster).map(|activation| activation.ability), Some(AbilityType::Overpower), "and leaves the skill running");

        finish(&mut app, caster);
        assert_eq!(refused(&mut app, caster, AbilityType::Overpower, Some(near)), Some(AbilityFailReason::Recharging));
        assert_eq!(refused(&mut app, caster, AbilityType::Frenzy, Some(near)), None, "another skill is free");

        recharged(&mut app, AbilityType::Overpower);
        assert_eq!(refused(&mut app, caster, AbilityType::Overpower, Some(near)), None, "recharged, it is ready again");
    }

    #[test]
    fn a_skill_is_refused_without_its_endurance() {
        let mut app = arena();
        let (caster, near) = duel(&mut app);
        let cost = Tuning::DEFAULT.cost(AbilityType::Frenzy);
        app.world_mut().get_mut::<Endurance>(caster).unwrap().state = cost / 2.0;
        assert_eq!(refused(&mut app, caster, AbilityType::Frenzy, Some(near)), Some(AbilityFailReason::NoEndurance));
        ask(&mut app, caster, AbilityType::Frenzy, Some(near));
        assert_eq!(activating(&app, caster), None, "nothing starts");
        assert_eq!(endurance(&app, caster), cost / 2.0, "and nothing is spent");

        app.world_mut().get_mut::<Endurance>(caster).unwrap().state = cost;
        ask(&mut app, caster, AbilityType::Frenzy, Some(near));
        assert!(activating(&app, caster).is_some(), "holding its price, it is used");
    }

    #[test]
    fn an_interrupt_ends_an_activation_and_starts_its_recharge() {
        let mut app = arena();
        let (heavy, quick) = duel(&mut app);

        ask(&mut app, heavy, AbilityType::Overpower, Some(quick));
        let paid = endurance(&app, heavy);
        ask(&mut app, quick, AbilityType::Kick, Some(heavy));
        let said = finish(&mut app, quick);
        assert_eq!(outcome(&said, quick, AbilityType::Kick), Some(Outcome::Landed));
        assert_eq!(ended(&said, heavy, AbilityType::Overpower), Some((Outcome::Interrupted, 0.0)), "the skill it was activating ends with nothing done");
        assert_eq!(activating(&app, heavy), None);
        assert_eq!(health(&app, quick), 1000.0, "and never lands");
        assert_eq!(endurance(&app, heavy), paid, "its endurance stays spent");
        assert!(!app.world().get::<Recharges>(heavy).unwrap().is_ready(AbilityType::Overpower, game_now(&app)), "and its recharge starts");

        // A plain blow never interrupts
        let mut app = arena();
        let (heavy, quick) = duel(&mut app);
        ask(&mut app, heavy, AbilityType::Defy, Some(quick));
        ask(&mut app, quick, AbilityType::Frenzy, Some(heavy));
        let said = finish(&mut app, quick);
        assert_eq!(outcome(&said, quick, AbilityType::Frenzy), Some(Outcome::Landed));
        assert!(activating(&app, heavy).is_some(), "a plain blow leaves it activating");
    }

    #[test]
    fn a_block_stops_the_next_attack_and_not_the_one_after() {
        let mut app = arena();
        let defender = actor(&mut app, Side::PLAYERS, 0);
        let first = actor(&mut app, Side::WILD, 1);
        let second = actor(&mut app, Side::WILD, 1);
        for attacker in [first, second] {
            turned_to(&mut app, attacker, -1);
        }
        app.update();

        ask(&mut app, defender, AbilityType::Counter, None);
        assert!(status(&app, defender).blocking().is_some(), "a block takes hold at once");
        let said = used(&mut app, first, AbilityType::Frenzy, Some(defender));
        assert_eq!(ended(&said, first, AbilityType::Frenzy), Some((Outcome::Blocked, 0.0)), "the next attack is stopped whole");
        assert_eq!(health(&app, defender), 1000.0);
        let said = used(&mut app, second, AbilityType::Frenzy, Some(defender));
        assert_eq!(outcome(&said, second, AbilityType::Frenzy), Some(Outcome::Landed), "the one after lands");
        assert!(health(&app, defender) < 1000.0);
    }

    #[test]
    fn a_block_stops_all_a_blow_carried() {
        let mut app = arena();
        let (defender, attacker) = duel(&mut app);

        ask(&mut app, defender, AbilityType::Counter, None);
        let said = used(&mut app, attacker, AbilityType::Kick, Some(defender));
        assert_eq!(ended(&said, attacker, AbilityType::Kick), Some((Outcome::Blocked, 0.0)));
        app.update();
        assert_eq!(q_of(&app, defender), 0, "its knockback is stopped with it");
    }

    #[test]
    fn a_clash_stuns_the_striker_it_blocks_and_a_counter_strikes_it() {
        let mut app = arena();
        let (defender, attacker) = duel(&mut app);

        ask(&mut app, defender, AbilityType::Clash, None);
        used(&mut app, attacker, AbilityType::Frenzy, Some(defender));
        assert!(status(&app, attacker).is_held(), "a Clash stuns its striker");
        assert_eq!(refused(&mut app, attacker, AbilityType::Overpower, Some(defender)), Some(AbilityFailReason::Held), "which uses no skill held");

        app.world_mut().entity_mut(attacker).remove::<Status>();
        ask(&mut app, defender, AbilityType::Counter, None);
        let said = used(&mut app, attacker, AbilityType::Overpower, Some(defender));
        assert_eq!(ended(&said, attacker, AbilityType::Overpower), Some((Outcome::Blocked, 0.0)));
        let (outcome, damage) = ended(&said, defender, AbilityType::Counter).expect("its return");
        assert_eq!(outcome, Outcome::Landed);
        assert!(damage > 0.0 && health(&app, attacker) < 1000.0, "a Counter strikes its striker at once");
        assert_eq!(health(&app, defender), 1000.0);
    }

    #[test]
    fn taking_a_stance_ends_the_one_before() {
        let mut app = arena();
        let caster = actor(&mut app, Side::PLAYERS, 0);
        app.update();
        let said = ask(&mut app, caster, AbilityType::Bloodlust, None);
        assert!(said.iter().any(|event| matches!(event, GameEvent::Activate { activation, .. } if activation.length.is_zero())), "a stance has no activation");
        assert_eq!(activating(&app, caster), None);
        assert_eq!(status(&app, caster).held_stance(), Some(Stance::Bloodlust), "and takes hold at once");
        assert_eq!(refused(&mut app, caster, AbilityType::Bloodlust, None), Some(AbilityFailReason::Recharging));
        ask(&mut app, caster, AbilityType::Brace, None);
        assert_eq!(status(&app, caster).held_stance(), Some(Stance::Brace));
        assert_eq!(status(&app, caster).lifesteal(), 0.0, "the Bloodlust is over");
    }

    #[test]
    fn a_backstab_lands_only_from_past_its_targets_forward_faces() {
        let mut app = arena();
        let (caster, target) = duel(&mut app);
        let said = used(&mut app, caster, AbilityType::Backstab, Some(target));
        assert_eq!(ended(&said, caster, AbilityType::Backstab), Some((Outcome::Missed, 0.0)), "from in front it misses");

        recharged(&mut app, AbilityType::Backstab);
        turned_to(&mut app, target, 1);
        let said = used(&mut app, caster, AbilityType::Backstab, Some(target));
        assert_eq!(outcome(&said, caster, AbilityType::Backstab), Some(Outcome::Landed), "from behind it lands");
    }

    #[test]
    fn a_vigil_blocks_every_attack_from_outside_its_arc_and_none_from_within() {
        let mut app = arena();
        let watcher = actor(&mut app, Side::PLAYERS, 0);
        let behind = actor(&mut app, Side::WILD, -1);
        let before = actor(&mut app, Side::WILD, 1);
        turned_to(&mut app, before, -1);
        app.update();
        ask(&mut app, watcher, AbilityType::Vigil, None);
        let said = used(&mut app, behind, AbilityType::Frenzy, Some(watcher));
        assert_eq!(ended(&said, behind, AbilityType::Frenzy), Some((Outcome::Blocked, 0.0)));
        let said = used(&mut app, behind, AbilityType::Backstab, Some(watcher));
        assert_eq!(ended(&said, behind, AbilityType::Backstab), Some((Outcome::Blocked, 0.0)), "as many as come");
        let said = used(&mut app, before, AbilityType::Frenzy, Some(watcher));
        assert_eq!(outcome(&said, before, AbilityType::Frenzy), Some(Outcome::Landed), "one from in front lands");
    }

    #[test]
    fn a_kick_knocks_its_target_back_and_ends_what_it_was_activating() {
        let mut app = arena();
        let (caster, target) = duel(&mut app);
        ask(&mut app, target, AbilityType::Overpower, Some(caster));
        let said = used(&mut app, caster, AbilityType::Kick, Some(target));
        app.update();
        assert!(q_of(&app, target) > 1, "knocked back along the line from its striker");
        assert_eq!(ended(&said, target, AbilityType::Overpower), Some((Outcome::Interrupted, 0.0)), "a drag interrupts");
        assert!(status(&app, target).is_held(), "held while it slides");

        let mut app = arena();
        let (caster, target) = duel(&mut app);
        ask(&mut app, target, AbilityType::Brace, None);
        ask(&mut app, target, AbilityType::Overpower, Some(caster));
        used(&mut app, caster, AbilityType::Kick, Some(target));
        app.update();
        assert_eq!(q_of(&app, target), 1, "a braced target stands");
        assert!(activating(&app, target).is_some(), "and is not interrupted");
    }

    #[test]
    fn a_longer_drag_holds_its_target_longer() {
        let held = |from: i32| {
            let mut app = arena();
            let source = actor(&mut app, Side::PLAYERS, 0);
            let target = actor(&mut app, Side::WILD, from);
            app.update();
            let at = *app.world().get::<Loc>(source).unwrap();
            app.world_mut().run_system_once(move |mut abilities: Abilities| abilities.drag(target, at, i8::MAX)).unwrap();
            app.update();
            status(&app, target).held.map_or(0.0, |held| held.remaining)
        };
        assert!(held(3) > 0.0, "held while it slides");
        assert!(held(9) > held(3), "and longer the further it is dragged");
    }

    #[test]
    fn a_yank_drags_a_target_beyond_reach_to_its_user() {
        let mut app = arena();
        let caster = actor(&mut app, Side::PLAYERS, 0);
        app.world_mut().entity_mut(caster).insert(ActorAttributes::new(0, 0, 0, -25, 0, 0, 0, 0, 0));
        let target = actor(&mut app, Side::WILD, 4);
        app.update();
        let said = used(&mut app, caster, AbilityType::Yank, Some(target));
        app.update();
        assert_eq!(outcome(&said, caster, AbilityType::Yank), Some(Outcome::Landed));
        assert_eq!(q_of(&app, target), 1, "beside its user");
    }

    #[test]
    fn a_punish_lands_harder_on_a_target_mid_activation() {
        let landed = |caught: bool| {
            let mut app = arena();
            let (caster, target) = duel(&mut app);
            if caught {
                ask(&mut app, target, AbilityType::Overpower, Some(caster));
            }
            let said = used(&mut app, caster, AbilityType::Punish, Some(target));
            ended(&said, caster, AbilityType::Punish).expect("it lands").1
        };
        let spread = 1.0 + 2.0 * Tuning::DEFAULT.damage_spread;
        assert!(landed(true) > landed(false) * spread, "past what its roll alone could add");
    }

    #[test]
    fn a_leap_clears_a_foe_in_reach_and_dives_onto_one_beyond_it() {
        let mut app = arena();
        let caster = actor(&mut app, Side::PLAYERS, 0);
        let near = actor(&mut app, Side::WILD, 1);
        app.update();
        let said = ask(&mut app, caster, AbilityType::Leap, Some(near));
        app.update();
        assert!((q_of(&app, caster) - q_of(&app, near)).abs() > 2, "clear of a foe in its reach");
        assert_eq!(ended(&said, caster, AbilityType::Leap), None, "striking nothing");

        let mut app = arena();
        let caster = actor(&mut app, Side::PLAYERS, 0);
        let far = actor(&mut app, Side::WILD, 4);
        app.update();
        let said = ask(&mut app, caster, AbilityType::Leap, Some(far));
        app.update();
        assert!(q_of(&app, caster) > 0 && q_of(&app, caster) < 4, "toward one beyond it, never onto its tile");
        assert_eq!(outcome(&said, caster, AbilityType::Leap), Some(Outcome::Landed), "striking as it arrives");
    }

    /// A dive is judged from where it lands: facing its foe there it
    /// strikes, whichever way the foe's Vigil guarded as it took off; its
    /// back to its foe it carries it there and strikes nothing.
    #[test]
    fn a_dive_strikes_from_where_it_lands() {
        let mut app = arena();
        let (caster, far) = (actor(&mut app, Side::PLAYERS, 0), actor(&mut app, Side::WILD, 4));
        turned_to(&mut app, caster, -4);
        app.update();
        let said = ask(&mut app, caster, AbilityType::Leap, Some(far));
        app.update();
        assert!(q_of(&app, caster) > 0, "carried there");
        assert_eq!(ended(&said, caster, AbilityType::Leap), None, "and striking nothing behind its back");
    }

    #[test]
    fn a_skill_out_of_a_lurk_lands_harder_and_ends_it() {
        let landed = |lurking: bool| {
            let mut app = arena();
            let caster = actor(&mut app, Side::PLAYERS, 0);
            app.world_mut().entity_mut(caster).insert(ActorAttributes::new(0, 0, 0, 0, 0, 0, -25, 0, 0));
            let target = actor(&mut app, Side::WILD, 1);
            app.update();
            if lurking {
                ask(&mut app, caster, AbilityType::Lurk, None);
            }
            let said = used(&mut app, caster, AbilityType::Frenzy, Some(target));
            assert!(!status(&app, caster).is_lurking(), "an attack gives it away");
            ended(&said, caster, AbilityType::Frenzy).expect("it lands").1
        };
        let spread = 1.0 + 2.0 * Tuning::DEFAULT.damage_spread;
        assert!(landed(true) > landed(false) * spread);
    }

    #[test]
    fn an_npc_strikes_what_stands_in_front_of_its_quarry_and_its_quarry_on_a_tie() {
        let mut app = arena();
        let hunter = npc(&mut app, 0);
        let quarry = actor(&mut app, Side::PLAYERS, 2);
        let guard = actor(&mut app, Side::PLAYERS, 1);
        app.update();
        used(&mut app, hunter, AbilityType::Frenzy, Some(quarry));
        assert!(health(&app, guard) < 1000.0, "the one standing in front takes it");
        assert_eq!(health(&app, quarry), 1000.0, "not the one it chases behind");

        let mut app = arena();
        let hunter = npc(&mut app, 0);
        let quarry = actor(&mut app, Side::PLAYERS, 1);
        let beside = actor(&mut app, Side::PLAYERS, 1);
        app.update();
        used(&mut app, hunter, AbilityType::Frenzy, Some(quarry));
        assert!(health(&app, quarry) < 1000.0, "of two on one tile, the one it chases");
        assert!(health(&app, beside) < 1000.0, "and the other with it, on its hex");
    }

    #[test]
    fn a_rune_between_takes_an_npcs_blow() {
        let mut app = arena();
        let ahead = Tuning::DEFAULT.drag_distance.round() as i32;
        let caster = actor(&mut app, Side::PLAYERS, 0);
        app.update();
        used(&mut app, caster, AbilityType::Drag, None);
        app.update();
        let rune = rune_at(&mut app, ahead).expect("the rune");
        // Facing back along the q axis, the rune between it and its quarry
        let hunter = npc(&mut app, ahead + 2);
        turned_to(&mut app, hunter, -1);
        app.update();
        let said = used(&mut app, hunter, AbilityType::Frenzy, Some(caster));
        assert!(said.iter().any(|event| matches!(event, GameEvent::Despawn { ent, died: true } if *ent == rune)), "the rune takes it and is struck down");
        assert_eq!(health(&app, caster), 1000.0, "not its caster beyond");
    }

    #[test]
    fn a_drag_rune_is_cut_ahead_and_each_pulse_winds_up_then_pulls_the_foes_still_inside() {
        let mut app = arena();
        let tuning = Tuning::DEFAULT;
        let caster = actor(&mut app, Side::PLAYERS, 0);
        let ahead = tuning.drag_distance.round() as i32;
        let reach = crate::runes::reach_of(&tuning, Rune::Drag);
        let caught = actor(&mut app, Side::WILD, ahead + reach);
        let leaver = actor(&mut app, Side::WILD, ahead - reach);
        let beyond = actor(&mut app, Side::WILD, ahead + reach + 1);
        app.update();
        let mut said = used(&mut app, caster, AbilityType::Drag, None);
        assert_eq!(outcome(&said, caster, AbilityType::Drag), Some(Outcome::Landed));
        said.extend(frame(&mut app));
        said.extend(frame(&mut app));
        let rune = rune_at(&mut app, ahead).expect("cut on the tile its distance ahead as its activation ends");
        let shown = |on: Entity| said.iter().any(|event| matches!(event, GameEvent::Activate { ent, activation } if *ent == rune && activation.target == Some(on) && !activation.length.is_zero()));
        assert!(shown(caught) && shown(leaver), "its pulse winds up on every foe then inside");
        assert!(!shown(beyond), "and on none beyond its reach");
        assert_eq!(q_of(&app, caught), ahead + reach, "nothing moves while it winds up");

        // One walks out of its reach before the wind-up ends
        app.world_mut().entity_mut(leaver).insert(Loc::new(Qrz { q: ahead, r: -10, z: 1 }));
        let ends = game_now(&app) + Duration::from_secs_f32(tuning.rune_windup);
        clock_to(&mut app, ends);
        let said = frame(&mut app);
        app.update();
        let distance = |app: &App, ent: Entity| app.world().get::<Loc>(ent).unwrap().flat_distance(app.world().get::<Loc>(rune).unwrap());
        assert_eq!(distance(&app, caught), 1, "the one still inside is pulled all the way in");
        assert_eq!(distance(&app, leaver), 10, "the one that left is let go");
        let ended_on = |on: Entity| said.iter().find_map(|event| match event {
            GameEvent::Resolved { ent, target, outcome, .. } if *ent == rune && *target == Some(on) => Some(*outcome),
            _ => None,
        });
        assert_eq!((ended_on(caught), ended_on(leaver)), (Some(Outcome::Landed), Some(Outcome::Missed)));
    }

    #[test]
    fn a_rune_takes_no_tile_a_rune_holds_and_one_of_a_kind_lifts_the_one_before() {
        let mut app = arena();
        let ahead = Tuning::DEFAULT.drag_distance.round() as i32;
        let caster = actor(&mut app, Side::PLAYERS, 0);
        app.update();
        used(&mut app, caster, AbilityType::Drag, None);
        app.update();
        let first = rune_at(&mut app, ahead).expect("the first rune");
        recharged(&mut app, AbilityType::Drag);
        assert_eq!(refused(&mut app, caster, AbilityType::Drag, None), Some(AbilityFailReason::NoRoom), "its tile holds a rune");

        moved_to(&mut app, caster, 1);
        let said = used(&mut app, caster, AbilityType::Drag, None);
        app.update();
        assert!(rune_at(&mut app, ahead + 1).is_some(), "cut a tile further on");
        assert!(said.iter().any(|event| matches!(event, GameEvent::Despawn { ent, died: false } if *ent == first)), "the control rune before is lifted");
    }

    #[test]
    fn a_blow_on_a_rune_strikes_it_down_as_it_lands() {
        let mut app = arena();
        let ahead = Tuning::DEFAULT.drag_distance.round() as i32;
        let caster = actor(&mut app, Side::PLAYERS, 0);
        let foe = actor(&mut app, Side::WILD, ahead + 1);
        turned_to(&mut app, foe, -1);
        app.update();
        used(&mut app, caster, AbilityType::Drag, None);
        app.update();
        let rune = rune_at(&mut app, ahead).expect("the rune");
        let said = used(&mut app, foe, AbilityType::Frenzy, Some(rune));
        assert!(said.iter().any(|event| matches!(event, GameEvent::Despawn { ent, died: true } if *ent == rune)), "struck down at once");
    }

    // ===== What a build adds: absolutes, contests, commitments =====

    use common_bevy::components::loadout::Loadout;

    /// The level every actor here stands at, so no gap weighs a meeting
    const LEVEL: u32 = 25;

    /// `ent` as an actor with `attrs`, at [`LEVEL`]
    fn built(app: &mut App, ent: Entity, attrs: ActorAttributes) {
        app.world_mut().entity_mut(ent).insert(attrs.at_level(LEVEL));
    }

    /// A [`duel`] between two of one level, neither with anything built
    fn peers(app: &mut App) -> (Entity, Entity) {
        let (caster, foe) = duel(app);
        for ent in [caster, foe] {
            built(app, ent, ActorAttributes::default());
        }
        (caster, foe)
    }

    /// The arena with no spread on a blow, so two blows compare
    fn level_ground() -> App {
        let mut app = arena();
        app.world_mut().resource_mut::<Tuning>().damage_spread = 0.0;
        app
    }

    /// The damage `caster`'s `ability` lands on a fresh foe, built as `attrs`
    fn dealt(attrs: ActorAttributes, ability: AbilityType, tune: impl Fn(&mut Tuning)) -> f32 {
        let mut app = level_ground();
        tune(&mut app.world_mut().resource_mut::<Tuning>());
        let (caster, foe) = peers(&mut app);
        built(&mut app, caster, attrs);
        let said = used(&mut app, caster, ability, Some(foe));
        ended(&said, caster, ability).expect("it landed").1
    }

    fn all_in(attribute: Attribute, steps: i8) -> ActorAttributes {
        ActorAttributes::in_one(attribute, steps)
    }

    fn player(app: &mut App, ent: Entity, bar: &[AbilityType]) {
        let mut loadout = Loadout([None; 8]);
        for (key, ability) in bar.iter().enumerate() {
            loadout.0[key] = Some(*ability);
        }
        app.world_mut().entity_mut(ent).insert(loadout);
    }

    #[test]
    fn a_hit_lands_on_every_hostile_on_its_targets_hex_and_no_one_else() {
        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        let stacked = actor(&mut app, Side::WILD, 1);
        let friend = actor(&mut app, Side::PLAYERS, 1);
        let apart = actor(&mut app, Side::WILD, 2);
        for ent in [stacked, friend, apart] {
            built(&mut app, ent, ActorAttributes::default());
        }
        app.update();
        used(&mut app, caster, AbilityType::Frenzy, Some(foe));
        assert!(health(&app, foe) < 1000.0);
        assert_eq!(health(&app, stacked), health(&app, foe), "the one beside it on the hex takes the whole hit");
        assert_eq!(health(&app, friend), 1000.0, "its user's own side stands untouched there");
        assert_eq!(health(&app, apart), 1000.0, "and a hex further is another hex");
    }

    #[test]
    fn force_hardens_a_strike_and_no_other_attribute_does() {
        let plain = dealt(ActorAttributes::default(), AbilityType::Frenzy, |_| {});
        assert!(dealt(all_in(Attribute::Power, 3), AbilityType::Frenzy, |_| {}) > plain);
        assert_eq!(dealt(all_in(Attribute::Vitality, 3), AbilityType::Frenzy, |_| {}), plain, "a skill is the same in every other build");
    }

    #[test]
    fn composure_spares_a_full_pool_more_than_an_empty_one() {
        let taken = |pool: f32| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            built(&mut app, foe, all_in(Attribute::Resolve, 3));
            app.world_mut().entity_mut(foe).insert(Endurance { state: pool, max: 100.0 });
            used(&mut app, caster, AbilityType::Frenzy, Some(foe));
            1000.0 - health(&app, foe)
        };
        assert!(taken(100.0) < taken(50.0) && taken(50.0) < taken(0.0), "the fuller the pool, the less lands");
    }

    #[test]
    fn practice_leans_the_roll_up_and_toughness_leans_it_down() {
        let spread = Tuning::DEFAULT.damage_spread;
        let rolled = |caster_attrs: ActorAttributes, foe_attrs: ActorAttributes| {
            let mut app = arena();
            app.world_mut().resource_mut::<Tuning>().force = 0.0;
            let (caster, foe) = peers(&mut app);
            built(&mut app, caster, caster_attrs);
            built(&mut app, foe, foe_attrs);
            let said = used(&mut app, caster, AbilityType::Frenzy, Some(foe));
            ended(&said, caster, AbilityType::Frenzy).unwrap().1
        };
        let middle = Tuning::DEFAULT.potency_base * Tuning::DEFAULT.frenzy_damage;
        let whole = ActorAttributes::STEPS as i8;
        let top = rolled(all_in(Attribute::Technique, whole), ActorAttributes::default());
        let bottom = rolled(ActorAttributes::default(), all_in(Attribute::Vitality, whole));
        assert!((top - middle * (1.0 + spread)).abs() < 1e-2, "the whole contest rolls the top of the range");
        assert!((bottom - middle * (1.0 - spread)).abs() < 1e-2, "and against it the bottom");
    }

    #[test]
    fn impact_sets_back_the_skill_its_target_is_activating_and_focus_holds_it() {
        let lands = |striker: ActorAttributes, target: ActorAttributes| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            built(&mut app, caster, striker);
            built(&mut app, foe, target);
            ask(&mut app, foe, AbilityType::Overpower, Some(caster));
            let before = activating(&app, foe).unwrap().ends();
            used(&mut app, caster, AbilityType::Frenzy, Some(foe));
            activating(&app, foe).expect("a plain blow never interrupts").ends().since(before)
        };
        let powerful = all_in(Attribute::Power, 10);
        assert!(lands(ActorAttributes::default(), ActorAttributes::default()).is_zero(), "with nothing of Impact, no setback");
        assert!(!lands(powerful, ActorAttributes::default()).is_zero(), "Impact sets it back");
        assert!(lands(powerful, all_in(Attribute::Resolve, 10)).is_zero(), "and as much Focus holds it");
    }

    /// By the chance Precision gives, a hit lands for `Tuning::critical` times
    /// its damage and is told as one.
    #[test]
    fn a_critical_hit_lands_harder_and_is_told_as_one() {
        use common_bevy::{components::equipment::{Equipment, Item, Piece}, gear::Stat};
        let hit = |chance: f32| {
            let mut app = level_ground();
            app.world_mut().resource_mut::<Tuning>().gear_precision = chance;
            let tuning = *app.world().resource::<Tuning>();
            let (caster, foe) = peers(&mut app);
            let mut worn = Equipment::default();
            worn.wear(Item { level: LEVEL as u8, gives: [Stat::Precision].into_iter().collect(), ..Item::of(Piece::named("ranger-vest"), 0) });
            app.world_mut().entity_mut(caster).insert(ActorAttributes::default().at_level(LEVEL).geared(&tuning, Some(&worn)));
            used(&mut app, caster, AbilityType::Frenzy, Some(foe)).into_iter().find_map(|event| match event {
                GameEvent::Resolved { ent, damage, critical, outcome: Outcome::Landed, .. } if ent == caster => Some((damage, critical)),
                _ => None,
            }).expect("it lands")
        };
        let (plain, critical) = (hit(0.0), hit(1.0));
        assert!(!plain.1 && critical.1);
        assert!((critical.0 / plain.0 - Tuning::DEFAULT.critical).abs() < 1e-3, "{plain:?} {critical:?}");
    }

    #[test]
    fn intuition_shortens_a_recharge_and_study_lengthens_it() {
        let recharge = |user: ActorAttributes, target: ActorAttributes| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            built(&mut app, caster, user);
            built(&mut app, foe, target);
            used(&mut app, caster, AbilityType::Frenzy, Some(foe)).into_iter().find_map(|event| match event {
                GameEvent::Recharge { ent, ability: AbilityType::Frenzy, length, .. } if ent == caster => Some(length),
                _ => None,
            }).expect("it recharges")
        };
        let plain = recharge(ActorAttributes::default(), ActorAttributes::default());
        assert_eq!(plain, Duration::from_secs_f32(Tuning::DEFAULT.frenzy_recharge), "between equals, as authored");
        assert!(recharge(all_in(Attribute::Talent, 10), ActorAttributes::default()) < plain);
        assert!(recharge(ActorAttributes::default(), all_in(Attribute::Knowledge, 10)) > plain);
    }

    #[test]
    fn exertion_pays_past_an_empty_pool_in_health_and_never_its_last() {
        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        app.world_mut().entity_mut(caster).insert(Endurance { state: 0.0, max: 100.0 });
        assert_eq!(refused(&mut app, caster, AbilityType::Frenzy, Some(foe)), Some(AbilityFailReason::NoEndurance), "without it, an empty pool refuses");
        built(&mut app, caster, all_in(Attribute::Vitality, 4));
        assert_eq!(refused(&mut app, caster, AbilityType::Frenzy, Some(foe)), None, "with it, health stands in");
        ask(&mut app, caster, AbilityType::Frenzy, Some(foe));
        assert!(health(&app, caster) < 1000.0 && health(&app, caster) > 0.0, "the skill is paid for in health");
        app.world_mut().entity_mut(caster).insert((Health { state: 1.0, max: 1000.0 }, Activating::default()));
        assert_eq!(refused(&mut app, caster, AbilityType::Overpower, Some(foe)), Some(AbilityFailReason::NoEndurance), "its last health pays for nothing");
    }

    #[test]
    fn a_skill_paid_for_in_health_is_stronger_by_exertions_facet() {
        let frenzy = |pool: f32| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            built(&mut app, caster, all_in(Attribute::Vitality, 11));
            app.world_mut().entity_mut(caster).insert(Endurance { state: pool, max: 100.0 });
            let said = used(&mut app, caster, AbilityType::Frenzy, Some(foe));
            ended(&said, caster, AbilityType::Frenzy).unwrap().1
        };
        assert!(frenzy(0.0) > frenzy(100.0));
    }

    #[test]
    fn grit_holds_part_of_every_blow_back_in_equal_shares_on_its_coming_ticks() {
        let hit = |ability: AbilityType, gritty: bool| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            if gritty {
                built(&mut app, foe, all_in(Attribute::Resolve, 4));
                app.world_mut().entity_mut(foe).insert(Endurance { state: 0.0, max: 100.0 });
            }
            used(&mut app, caster, ability, Some(foe));
            let held = *app.world().get::<landing::Deferred>(foe).unwrap();
            (1000.0 - health(&app, foe), held)
        };
        for ability in [AbilityType::Overpower, AbilityType::Frenzy] {
            let (plain, none) = hit(ability, false);
            let (softened, held) = hit(ability, true);
            assert_eq!(none.held(), 0.0);
            assert!(softened < plain, "{ability:?}: part of the blow waits");
            assert!((softened + held.held() - plain).abs() < 0.01, "{ability:?}: none of it is forgiven");
            assert!(held.ticks.iter().all(|&tick| tick == held.ticks[0]) && held.next.is_some(), "a share on each tick");
        }
    }

    #[test]
    fn a_grit_holders_hit_forgives_the_furthest_tick_that_holds_anything() {
        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        built(&mut app, foe, all_in(Attribute::Resolve, 4));
        used(&mut app, caster, AbilityType::Overpower, Some(foe));
        let held = |app: &App| *app.world().get::<landing::Deferred>(foe).unwrap();
        let before = held(&app);
        app.world_mut().run_system_once(move |mut abilities: Abilities| abilities.land(foe, caster, AbilityType::Frenzy, 1.0, How::Struck)).unwrap();
        let after = held(&app);
        assert_eq!(after.ticks[2], 0.0, "the furthest is forgiven");
        assert_eq!(after.ticks[..2], before.ticks[..2], "the nearer two still come");
        app.world_mut().run_system_once(move |mut abilities: Abilities| abilities.land(foe, caster, AbilityType::Frenzy, 1.0, How::Struck)).unwrap();
        assert_eq!(held(&app).ticks, [before.ticks[0], 0.0, 0.0], "a second hit forgives the next furthest");
    }

    #[test]
    fn at_grits_capstone_a_hit_lands_harder_by_what_it_forgives() {
        let landed = |steps: i8| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            built(&mut app, foe, all_in(Attribute::Resolve, steps));
            used(&mut app, caster, AbilityType::Overpower, Some(foe));
            let before = health(&app, caster);
            app.world_mut().run_system_once(move |mut abilities: Abilities| abilities.land(foe, caster, AbilityType::Frenzy, 1.0, How::Struck)).unwrap();
            before - health(&app, caster)
        };
        assert!(landed(21) > landed(17), "the capstone adds what the hit forgave");
    }

    #[test]
    fn momentum_strengthens_a_slow_skill_more_than_a_quick_one() {
        let no_force = |tuning: &mut Tuning| tuning.force = 0.0;
        let gain = |ability| dealt(all_in(Attribute::Power, 4), ability, no_force) / dealt(ActorAttributes::default(), ability, no_force);
        assert!(gain(AbilityType::Frenzy) > 1.0, "any wind-up adds something");
        assert!(gain(AbilityType::Overpower) > gain(AbilityType::Frenzy), "a longer one more");
    }

    #[test]
    fn a_held_activation_runs_past_its_length_until_its_key_is_let_go() {
        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        built(&mut app, caster, all_in(Attribute::Power, 11));
        player(&mut app, caster, &[AbilityType::Overpower]);
        ask(&mut app, caster, AbilityType::Overpower, Some(foe));
        let natural = activating(&app, caster).unwrap();
        let said = finish(&mut app, caster);
        let held = activating(&app, caster).expect("held, it has not landed");
        assert!(held.ends() > natural.ends(), "it runs on toward the hold's limit");
        assert!(said.iter().any(|event| matches!(event, GameEvent::Activate { ent, activation } if *ent == caster && *activation == held)), "told as the same skill, longer");
        clock_to(&mut app, natural.ends() + Duration::from_millis(400));
        app.world_mut().write_message(Try { event: GameEvent::Release { ent: caster } });
        frame(&mut app);
        let said = frame(&mut app);
        let (outcome, damage) = ended(&said, caster, AbilityType::Overpower).expect("let go, it lands");
        assert_eq!(outcome, Outcome::Landed);
        let unheld = dealt(all_in(Attribute::Power, 11), AbilityType::Overpower, |_| {});
        assert!(damage > unheld, "the stronger for the time held");
    }

    /// The key of a swing is down for as long as it is kept up, and a parry's
    /// says nothing of it: neither is a hold, whatever its user's build.
    #[test]
    fn no_swing_and_no_parry_is_held() {
        for ability in [AbilityType::Cut, AbilityType::Parry] {
            let mut app = level_ground();
            let (caster, _) = peers(&mut app);
            built(&mut app, caster, all_in(Attribute::Power, 25));
            player(&mut app, caster, &[]);
            ask(&mut app, caster, ability, None);
            let natural = activating(&app, caster).expect("under way");
            let said = finish(&mut app, caster);
            assert_eq!(activating(&app, caster), None, "{ability:?} is over at its own length, {natural:?}");
            assert!(outcome(&said, caster, ability).is_some(), "{said:?}");
        }
    }

    #[test]
    fn orchestration_strengthens_a_skill_by_the_load_recharging_behind_it() {
        let frenzy = |spent: bool| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            built(&mut app, caster, all_in(Attribute::Knowledge, 4));
            player(&mut app, caster, &[AbilityType::Frenzy, AbilityType::Punish]);
            if spent {
                used(&mut app, caster, AbilityType::Punish, Some(foe));
            }
            let said = used(&mut app, caster, AbilityType::Frenzy, Some(foe));
            ended(&said, caster, AbilityType::Frenzy).unwrap().1
        };
        assert!(frenzy(true) > frenzy(false));
    }

    /// Runs the clock to `left` seconds before `ent`'s activation ends
    fn near_end(app: &mut App, ent: Entity, left: f32) {
        let at = activating(app, ent).expect("activating").ends() - Duration::from_secs_f32(left);
        clock_to(app, at);
        app.update();
    }

    fn queued(said: &[GameEvent], caster: Entity) -> Option<Option<AbilityType>> {
        said.iter().find_map(|event| match event {
            GameEvent::Queued { ent, ability } if *ent == caster => Some(*ability),
            _ => None,
        })
    }

    #[test]
    fn any_actor_queues_a_skill_near_the_end_of_the_one_under_way_and_cadence_sooner() {
        let tuning = Tuning::DEFAULT;
        let between = (tuning.queue_window + tuning.cadence_window) * 0.5;
        let asked = |attrs: ActorAttributes, left: f32| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            built(&mut app, caster, attrs);
            player(&mut app, caster, &[AbilityType::Overpower, AbilityType::Frenzy]);
            ask(&mut app, caster, AbilityType::Overpower, Some(foe));
            near_end(&mut app, caster, left);
            let said = ask(&mut app, caster, AbilityType::Frenzy, Some(foe));
            let waits = queued(&said, caster) == Some(Some(AbilityType::Frenzy));
            finish(&mut app, caster);
            (waits, activating(&app, caster).map(|next| next.length))
        };
        let plain = ActorAttributes::default();
        let cadence = all_in(Attribute::Technique, 4);
        assert_eq!(asked(plain, tuning.queue_window + 1.0), (false, None), "too soon, it is refused");
        let whole = Duration::from_secs_f32(tuning.frenzy_activation);
        assert_eq!(asked(plain, tuning.queue_window * 0.5), (true, Some(whole)), "near the end it waits, and starts as the one before it lands");
        assert!(!asked(plain, between).0 && asked(cadence, between).0, "Cadence queues sooner");
        assert!(asked(cadence, between).1.unwrap() < whole, "and its queued skill activates faster");
    }

    #[test]
    fn the_skill_under_way_asked_for_again_is_abandoned_and_one_held_past_its_length_lands() {
        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        player(&mut app, caster, &[AbilityType::Overpower]);
        ask(&mut app, caster, AbilityType::Overpower, Some(foe));
        near_end(&mut app, caster, 0.5);
        let said = ask(&mut app, caster, AbilityType::Overpower, Some(foe));
        assert_eq!(outcome(&said, caster, AbilityType::Overpower), Some(Outcome::Cancelled));
        assert_eq!(activating(&app, caster), None);
        assert_eq!(health(&app, foe), 1000.0, "nothing lands");

        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        built(&mut app, caster, all_in(Attribute::Power, 11));
        player(&mut app, caster, &[AbilityType::Overpower]);
        ask(&mut app, caster, AbilityType::Overpower, Some(foe));
        finish(&mut app, caster);
        assert!(activating(&app, caster).is_some(), "held, it runs on");
        let said = ask(&mut app, caster, AbilityType::Overpower, Some(foe));
        assert_eq!(outcome(&said, caster, AbilityType::Overpower), Some(Outcome::Landed), "past its length it is no longer its user's to take back");
    }

    #[test]
    fn a_queued_skill_asked_for_again_is_taken_back() {
        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        built(&mut app, caster, all_in(Attribute::Technique, 4));
        player(&mut app, caster, &[AbilityType::Overpower, AbilityType::Frenzy]);
        ask(&mut app, caster, AbilityType::Overpower, Some(foe));
        near_end(&mut app, caster, 0.2);
        let queued = |said: &[GameEvent]| queued(said, caster);
        assert_eq!(queued(&ask(&mut app, caster, AbilityType::Frenzy, Some(foe))), Some(Some(AbilityType::Frenzy)), "asked for near the end, it waits");
        assert_eq!(queued(&ask(&mut app, caster, AbilityType::Frenzy, Some(foe))), Some(None), "asked for again, it is taken back");
        ask(&mut app, caster, AbilityType::Frenzy, Some(foe));
        let said = finish(&mut app, caster);
        assert_eq!(outcome(&said, caster, AbilityType::Overpower), Some(Outcome::Landed));
        let next = activating(&app, caster).expect("the queued skill starts as the one before it lands");
        assert_eq!(next.ability, AbilityType::Frenzy);
        assert!(next.length < Duration::from_secs_f32(Tuning::DEFAULT.frenzy_activation), "and activates faster");
    }

    // ===== Wounds and the runes that work on blows =====

    /// What the wounds on `ent` still have to deal, and their ticks
    fn wounded(app: &App, ent: Entity) -> (f32, u32) {
        let wounds = &app.world().get::<landing::Wounds>(ent).unwrap().0;
        (wounds.iter().map(|wound| wound.damage * (wound.stacks * wound.ticks as u32) as f32).sum(), wounds.iter().map(|wound| wound.ticks as u32).sum())
    }

    #[test]
    fn a_wounding_skill_leaves_damage_running_and_grasp_makes_it_run_longer() {
        let left = |attrs: ActorAttributes| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            built(&mut app, caster, attrs);
            let said = used(&mut app, caster, AbilityType::Rend, Some(foe));
            assert_eq!(outcome(&said, caster, AbilityType::Rend), Some(Outcome::Landed));
            assert!(health(&app, foe) < 1000.0, "its blow lands at once");
            wounded(&app, foe)
        };
        let (plain, ticks) = left(ActorAttributes::default());
        assert!(plain > 0.0 && ticks > 0, "and a wound is left running");
        let (longer, more) = left(all_in(Attribute::Technique, 10));
        assert!(more > ticks && longer > plain, "Grasp runs it longer, for more in all");
        assert_eq!(left(all_in(Attribute::Power, 10)).1, ticks, "and Force leaves its length alone");
    }

    #[test]
    fn a_blocked_wounding_skill_leaves_no_wound() {
        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        ask(&mut app, foe, AbilityType::Counter, None);
        used(&mut app, caster, AbilityType::Rend, Some(foe));
        assert_eq!(wounded(&app, foe), (0.0, 0), "what a strike carries misses with it");
    }

    #[test]
    fn each_approachs_wound_is_deeper_on_the_foe_it_catches() {
        // The wound `ability` leaves on a foe prepared by `catch`
        let wound = |ability: AbilityType, catch: fn(&mut App, Entity, Entity)| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            catch(&mut app, caster, foe);
            used(&mut app, caster, ability, Some(foe));
            wounded(&app, foe).0
        };
        let plain = |_: &mut App, _: Entity, _: Entity| {};
        let turned = |app: &mut App, _: Entity, foe: Entity| turned_to(app, foe, 1);
        assert!(wound(AbilityType::Shiv, turned) > wound(AbilityType::Shiv, plain), "a Shiv from behind");
        let winding = |app: &mut App, caster: Entity, foe: Entity| { ask(app, foe, AbilityType::Overpower, Some(caster)); };
        assert!(wound(AbilityType::Skewer, winding) > wound(AbilityType::Skewer, plain), "a Skewer into a wind-up");
        let hurt = |app: &mut App, caster: Entity, foe: Entity| { used(app, foe, AbilityType::Frenzy, Some(caster)); };
        assert!(wound(AbilityType::Reprisal, hurt) > wound(AbilityType::Reprisal, plain), "a Reprisal on the foe that hurt it");
        let held = |app: &mut App, _: Entity, foe: Entity| {
            let mut status = Status::default();
            status.root(30.0);
            app.world_mut().entity_mut(foe).insert(status);
        };
        assert!(wound(AbilityType::Maul, held) > wound(AbilityType::Maul, plain), "a Maul on a rooted foe");
    }

    #[test]
    fn a_graze_carries_its_user_clear_as_it_lands() {
        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        used(&mut app, caster, AbilityType::Graze, Some(foe));
        app.update();
        assert!(wounded(&app, foe).0 > 0.0, "the wound is left");
        assert!(q_of(&app, caster) < 0, "and its user is gone from where it struck");
    }

    /// A rune of `ability` cut by `ent` and standing
    fn cut(app: &mut App, ent: Entity, ability: AbilityType) -> Entity {
        used(app, ent, ability, None);
        app.update();
        let mut runes = app.world_mut().query::<(Entity, &crate::runes::RuneStone)>();
        runes.iter(app.world()).find(|(_, stone)| stone.caster == ent && Some(stone.rune) == ability.rune()).map(|(rune, _)| rune).expect("the rune stands")
    }

    #[test]
    fn a_blow_struck_from_an_empower_runes_reach_lands_harder() {
        let frenzy = |empowered: bool| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            if empowered {
                cut(&mut app, caster, AbilityType::Empower);
            }
            let said = used(&mut app, caster, AbilityType::Frenzy, Some(foe));
            ended(&said, caster, AbilityType::Frenzy).unwrap().1
        };
        assert!(frenzy(true) > frenzy(false));
    }

    #[test]
    fn a_hit_struck_from_a_sharpened_blades_runes_reach_leaves_a_wound() {
        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        used(&mut app, caster, AbilityType::Frenzy, Some(foe));
        assert_eq!(wounded(&app, foe), (0.0, 0), "a plain strike leaves none");
        cut(&mut app, caster, AbilityType::SharpenedBlades);
        recharged(&mut app, AbilityType::Frenzy);
        used(&mut app, caster, AbilityType::Frenzy, Some(foe));
        assert!(wounded(&app, foe).0 > 0.0);
    }

    #[test]
    fn a_ward_lightens_the_next_skill_landed_in_its_reach_and_is_spent() {
        let mut app = level_ground();
        let (caster, foe) = peers(&mut app);
        let ward = cut(&mut app, foe, AbilityType::Ward);
        let said = used(&mut app, caster, AbilityType::Frenzy, Some(foe));
        let warded = ended(&said, caster, AbilityType::Frenzy).unwrap().1;
        assert!(said.iter().any(|event| matches!(event, GameEvent::Despawn { ent, died: false } if *ent == ward)), "the rune is spent on it");
        app.world_mut().despawn(ward);
        recharged(&mut app, AbilityType::Frenzy);
        let said = used(&mut app, caster, AbilityType::Frenzy, Some(foe));
        assert!(warded < ended(&said, caster, AbilityType::Frenzy).unwrap().1, "and the one after lands whole");
    }

    #[test]
    fn a_push_rune_sends_the_foes_in_its_reach_away_and_a_distract_turns_them_to_it() {
        let tuning = Tuning::DEFAULT;
        let after_a_pulse = |ability: AbilityType| {
            let mut app = level_ground();
            let caster = actor(&mut app, Side::PLAYERS, 0);
            let rune = ability.rune().unwrap();
            let at = crate::runes::distance(&tuning, rune) as i32;
            let foe = actor(&mut app, Side::WILD, at + 1);
            turned_to(&mut app, foe, 1);
            app.update();
            cut(&mut app, caster, ability);
            let landed = game_now(&app) + Duration::from_secs_f32(tuning.rune_windup);
            clock_to(&mut app, landed);
            app.update();
            app.update();
            (q_of(&app, foe) - at, *app.world().get::<Heading>(foe).unwrap())
        };
        let (pushed, _) = after_a_pulse(AbilityType::Push);
        assert!(pushed > 1, "pushed further from the rune than it stood");
        let (stood, facing) = after_a_pulse(AbilityType::Distract);
        assert_eq!(stood, 1, "a Distract moves no one");
        assert_eq!(facing, Heading::from_hex(Qrz { q: -1, r: 0, z: 0 }), "it turns to face the rune");
    }

    #[test]
    fn cutting_a_rune_lifts_the_one_of_its_kind_and_leaves_the_others() {
        let mut app = level_ground();
        let (caster, _) = peers(&mut app);
        let empower = cut(&mut app, caster, AbilityType::Empower);
        moved_to(&mut app, caster, -3);
        let ward = cut(&mut app, caster, AbilityType::Ward);
        moved_to(&mut app, caster, -6);
        let said = used(&mut app, caster, AbilityType::SharpenedBlades, None);
        assert!(said.iter().any(|event| matches!(event, GameEvent::Despawn { ent, died: false } if *ent == empower)), "the damage rune before is lifted");
        assert!(!said.iter().any(|event| matches!(event, GameEvent::Despawn { ent, .. } if *ent == ward)), "a support rune stands beside it");
    }

    // --- Blows, parries and guards ---

    /// A player at `(q, 0)`, facing up the q axis
    fn swordsman(app: &mut App, q: i32) -> Entity {
        let ent = actor(app, Side::PLAYERS, q);
        app.world_mut().entity_mut(ent).insert(common_bevy::components::loadout::Loadout::DEFAULT);
        ent
    }

    /// A creature that strikes `blow` alone, at `(q, 0)`, its guard whole
    fn striker(app: &mut App, q: i32, blow: AbilityType) -> Entity {
        let ent = npc(app, q);
        app.world_mut().entity_mut(ent).insert((crate::behaviour::Bar(vec![blow]), Guard::full(Tuning::DEFAULT.guard_pool)));
        ent
    }

    fn press(app: &mut App, ent: Entity, ability: AbilityType, at: Moment) {
        app.world_mut().write_message(Try { event: GameEvent::UseAbility { ent, ability, target: None, at } });
    }

    /// Has `ent` begin its blow at `target` and returns when that lands
    fn winds_up(app: &mut App, ent: Entity, blow: AbilityType, target: Entity) -> Moment {
        ask(app, ent, blow, Some(target));
        activating(app, ent).expect("it winds up").ends()
    }

    fn guard(app: &App, ent: Entity) -> Guard {
        *app.world().get::<Guard>(ent).unwrap()
    }

    fn fighting(app: &mut App, ents: &[Entity]) {
        for &ent in ents {
            app.world_mut().get_mut::<CombatState>(ent).unwrap().in_combat = true;
        }
        app.update();
    }

    #[test]
    fn a_blow_lands_on_every_foe_in_its_sweep_whoever_stands_before_another() {
        let mut app = arena();
        let one = swordsman(&mut app, 0);
        let (near, behind) = (actor(&mut app, Side::WILD, 1), actor(&mut app, Side::WILD, 2));
        let friend = actor(&mut app, Side::PLAYERS, 1);
        fighting(&mut app, &[one, near, behind, friend]);
        let whole = health(&app, near);
        used(&mut app, one, AbilityType::Cut, None);
        assert!(health(&app, near) < whole && health(&app, behind) < whole);
        assert_eq!(health(&app, friend), whole, "a friend is none of them");
    }

    #[test]
    fn a_blow_is_struck_on_the_move_and_misses_one_who_has_left_its_sweep() {
        let mut app = arena();
        let (one, dog) = (swordsman(&mut app, 0), striker(&mut app, 1, AbilityType::Bite));
        turned_to(&mut app, dog, -1);
        fighting(&mut app, &[one, dog]);
        ask(&mut app, one, AbilityType::Cut, None);
        let later = game_now(&app) + Duration::from_millis(200);
        clock_to(&mut app, later);
        assert!(activating(&app, one).is_some());
        app.world_mut().trigger(crate::Dashed { ent: one });
        app.world_mut().flush();
        assert!(activating(&app, one).is_none(), "a dash breaks it off");

        let whole = health(&app, one);
        winds_up(&mut app, dog, AbilityType::Bite, one);
        moved_to(&mut app, one, -2);
        let said = finish(&mut app, dog);
        assert_eq!((outcome(&said, dog, AbilityType::Bite), health(&app, one)), (Some(Outcome::Missed), whole));
    }

    #[test]
    fn a_players_swing_is_three_blows_in_their_order_whatever_it_asks_for() {
        let mut app = arena();
        let one = swordsman(&mut app, 0);
        app.update();
        let mut struck = Vec::new();
        for _ in 0..4 {
            press(&mut app, one, AbilityType::Cut, Moment::ZERO);
            frame(&mut app);
            struck.push(activating(&app, one).expect("it swings").ability);
            finish(&mut app, one);
            let rested = app.world().get::<Cycle>(one).unwrap().rested(&AbilityType::SWING, &Tuning::DEFAULT);
            let on = rested.max(game_now(&app));
            clock_to(&mut app, on);
        }
        assert_eq!(struck, [AbilityType::Cut, AbilityType::Backcut, AbilityType::Cleave, AbilityType::Cut]);
        for other in [AbilityType::Cleave, AbilityType::Rush] {
            let later = game_now(&app) + Duration::from_secs(2);
            clock_to(&mut app, later);
            press(&mut app, one, other, Moment::ZERO);
            frame(&mut app);
            assert!(activating(&app, one).is_none(), "{other:?} is no player's to ask for");
        }
    }

    /// A parry pressed `before` the blow of a foe at `q` lands, both judged in
    /// one frame well after: the player's health lost, the guard the foe has
    /// left, and whether the player is free
    fn parried(q: i32, before: Duration) -> (f32, f32, bool) {
        let mut app = arena();
        let (one, dog) = (swordsman(&mut app, 0), striker(&mut app, q, AbilityType::Bite));
        turned_to(&mut app, dog, -q);
        fighting(&mut app, &[one, dog]);
        let whole = health(&app, one);
        let lands = winds_up(&mut app, dog, AbilityType::Bite, one);
        press(&mut app, one, AbilityType::Parry, lands - before);
        app.update();
        clock_to(&mut app, lands);
        app.update();
        (whole - health(&app, one), guard(&app, dog).state, activating(&app, one).is_none())
    }

    #[test]
    fn a_parry_stops_the_blow_it_is_up_for_drains_its_strikers_guard_and_frees_its_user() {
        let tuning = Tuning::DEFAULT;
        let just = Duration::from_secs_f32(tuning.parry_secs * 0.5);
        assert_eq!(parried(1, just), (0.0, tuning.guard_pool - tuning.parry_guard, true));
        let (hurt, left, free) = parried(-1, just);
        assert!(hurt > 0.0 && left == tuning.guard_pool && !free, "from behind it stops nothing: {hurt} {left} {free}");
    }

    /// Two players at `at`, those of them that `parries` names with a parry up,
    /// and a creature at (1, 0) whose blow lands: who was hurt, and the guard
    /// the creature has left.
    fn beside(at: [(i32, i32); 2], parries: &[usize], attrs: ActorAttributes) -> ([bool; 2], f32) {
        let mut app = level_ground();
        let dog = striker(&mut app, 1, AbilityType::Bite);
        turned_to(&mut app, dog, -1);
        let both = at.map(|(q, r)| {
            let ent = swordsman(&mut app, q);
            app.world_mut().entity_mut(ent).insert((Loc::new(Qrz { q, r, z: 1 }), attrs));
            ent
        });
        fighting(&mut app, &[dog, both[0], both[1]]);
        let whole = both.map(|ent| health(&app, ent));
        let lands = winds_up(&mut app, dog, AbilityType::Bite, both[0]);
        for &one in parries {
            press(&mut app, both[one], AbilityType::Parry, lands - Duration::from_secs_f32(Tuning::DEFAULT.parry_secs * 0.5));
        }
        app.update();
        clock_to(&mut app, lands);
        app.update();
        (std::array::from_fn(|k| health(&app, both[k]) < whole[k]), guard(&app, dog).state)
    }

    #[test]
    fn a_parry_saves_whoever_stands_beside_its_user_and_drains_a_guard_once() {
        let (tuning, plain) = (Tuning::DEFAULT, ActorAttributes::default());
        let once = tuning.guard_pool - tuning.parry_guard;
        assert_eq!(beside([(0, 0), (0, 1)], &[], plain), ([true, true], tuning.guard_pool), "both are on its ground");
        assert_eq!(beside([(0, 0), (0, 1)], &[0], plain), ([false, false], once));
        assert_eq!(beside([(0, 0), (0, 0)], &[1], plain), ([false, false], once), "as one on its own tile");
        assert_eq!(beside([(0, 0), (0, 1)], &[0, 1], plain), ([false, false], once), "however many parry it");
        assert_eq!(beside([(0, 0), (-1, 2)], &[1], plain), ([true, false], once), "no further off than that");
        assert_eq!(beside([(-1, 0), (-2, 0)], &[1], plain), ([false, false], once), "from off the blow's ground as well");
    }

    #[test]
    fn a_parry_counts_as_a_load_that_strengthens_what_its_user_lands_and_at_the_end_its_parries() {
        let cut = |attrs: ActorAttributes, parried: Option<f32>| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            built(&mut app, caster, attrs);
            player(&mut app, caster, &[]);
            let at = game_now(&app) + Duration::from_secs(30);
            clock_to(&mut app, at);
            let parried = parried.map(|ago| game_now(&app) - Duration::from_secs_f32(ago));
            app.world_mut().get_mut::<Effort>(caster).unwrap().parried = parried;
            used(&mut app, caster, AbilityType::Cut, None);
            1000.0 - health(&app, foe)
        };
        let (tuning, minded) = (Tuning::DEFAULT, all_in(Attribute::Knowledge, 4));
        assert!(cut(minded, Some(1.0)) > cut(minded, None));
        assert_eq!(cut(minded, Some(tuning.parry_load_secs + 1.0)), cut(minded, None), "for a while");
        assert!(cut(all_in(Attribute::Knowledge, 11), Some(tuning.parry_load_secs + 1.0)) > cut(all_in(Attribute::Knowledge, 11), None), "and by the facet longer");
        assert_eq!(cut(ActorAttributes::default(), Some(1.0)), cut(ActorAttributes::default(), None));

        let left = |steps: i8| beside([(0, 0), (0, 1)], &[0], all_in(Attribute::Knowledge, steps)).1;
        assert_eq!(left(17), tuning.guard_pool - tuning.parry_guard);
        assert!(left(21) < left(17) && left(25) < left(21), "the capstone takes more of a guard");
    }

    #[test]
    fn what_lands_at_a_sprint_is_stronger_by_flows_facet() {
        let cut = |steps: i8, sprint_ms: u16| {
            let mut app = level_ground();
            let (caster, foe) = peers(&mut app);
            built(&mut app, caster, all_in(Attribute::Talent, steps));
            player(&mut app, caster, &[]);
            app.world_mut().entity_mut(caster).insert(common_bevy::components::Turn { sprint_ms, ..default() });
            used(&mut app, caster, AbilityType::Cut, None);
            1000.0 - health(&app, foe)
        };
        assert!(cut(11, 100) > cut(11, 0));
        assert_eq!(cut(8, 100), cut(8, 0), "not by its core");
    }

    /// How long one is rested from its blow: a player's heavy one by its own
    /// Intuition alone, a creature's by its against its foe's Study
    #[test]
    fn intuition_shortens_the_rest_behind_a_blow_and_study_lengthens_a_foes() {
        let rests = |swings: bool, own: ActorAttributes, foes: ActorAttributes| {
            let mut app = arena();
            let (one, dog) = (swordsman(&mut app, 0), striker(&mut app, 1, AbilityType::Smash));
            turned_to(&mut app, dog, -1);
            let (striker, struck) = if swings { (one, dog) } else { (dog, one) };
            built(&mut app, striker, own);
            built(&mut app, struck, foes);
            app.update();
            let pattern: &[AbilityType] = if swings { &AbilityType::SWING } else { &[AbilityType::Smash] };
            let blows = if swings { 3 } else { 1 };
            let mut lands = game_now(&app);
            for _ in 0..blows {
                let rested = app.world().get::<Cycle>(striker).unwrap().rested(pattern, &Tuning::DEFAULT).max(game_now(&app));
                clock_to(&mut app, rested);
                ask(&mut app, striker, if swings { AbilityType::Cut } else { AbilityType::Smash }, Some(struck));
                lands = activating(&app, striker).expect("it strikes").ends();
                finish(&mut app, striker);
            }
            let cycle = *app.world().get::<Cycle>(striker).unwrap();
            assert!(cycle.winded(pattern, game_now(&app), &Tuning::DEFAULT), "behind the last of its cycle");
            lands.until(cycle.rested(pattern, &Tuning::DEFAULT))
        };
        let plain = ActorAttributes::default();
        let (gifted, minded) = (all_in(Attribute::Talent, 10), all_in(Attribute::Knowledge, 10));
        assert!(rests(true, gifted, plain) < rests(true, plain, plain));
        assert_eq!(rests(true, plain, minded), rests(true, plain, plain), "a swing names no one to be against it");
        assert!(rests(false, plain, minded) > rests(false, plain, plain));
        assert!(rests(false, gifted, plain) < rests(false, plain, plain));
    }

    /// A swipe lands on whoever is on its ground: through one that stands in the
    /// way, and through a parry, which drains no guard by it; and on no one ahead.
    #[test]
    fn a_burst_goes_past_a_body_and_a_parry_and_spares_who_is_off_its_ground() {
        let mut app = level_ground();
        // Two beside its hips, one behind the other, and one before it
        let beast = long_beast(&mut app, &[AbilityType::Swipe]);
        let [near, far, ahead] = [(-1, -1), (-1, -2), (1, 0)].map(|(q, r)| {
            let ent = swordsman(&mut app, q);
            app.world_mut().entity_mut(ent).insert(Loc::new(Qrz { q, r, z: 1 }));
            ent
        });
        fighting(&mut app, &[beast, near, far, ahead]);
        let whole = [near, far, ahead].map(|ent| health(&app, ent));
        let lands = winds_up(&mut app, beast, AbilityType::Swipe, ahead);
        press(&mut app, near, AbilityType::Parry, lands - Duration::from_secs_f32(Tuning::DEFAULT.parry_secs * 0.5));
        app.update();
        clock_to(&mut app, lands);
        app.update();
        let hurt: Vec<bool> = [near, far, ahead].into_iter().zip(whole).map(|(ent, whole)| health(&app, ent) < whole).collect();
        assert_eq!(hurt, [true, true, false], "the one parrying, the one behind it, and not the one ahead");
        assert_eq!(guard(&app, beast).state, Tuning::DEFAULT.guard_pool);
    }

    /// From ahead, for as long as the wind-up behind it runs, however that
    /// ends. From its flank its holder is as open as ever.
    #[test]
    fn a_raised_guard_stops_what_is_struck_at_its_front_until_its_riposte_ends() {
        for broken_off in [false, true] {
            let mut app = level_ground();
            let (defender, ahead, behind) = (striker(&mut app, 0, AbilityType::Riposte), swordsman(&mut app, 1), swordsman(&mut app, -1));
            turned_to(&mut app, ahead, -1);
            app.update();
            winds_up(&mut app, defender, AbilityType::Riposte, ahead);
            let whole = guard(&app, defender).state;
            let said = used(&mut app, ahead, AbilityType::Cut, None);
            assert_eq!(outcome(&said, ahead, AbilityType::Cut), Some(Outcome::Blocked));
            let said = used(&mut app, behind, AbilityType::Cut, None);
            assert_eq!(outcome(&said, behind, AbilityType::Cut), Some(Outcome::Landed));
            assert_eq!(guard(&app, defender).state, whole, "neither drains its guard");
            assert!(activating(&app, ahead).is_none() && !status(&app, ahead).is_held(), "nor is the one it stopped held");

            if broken_off {
                app.world_mut().run_system_once(move |mut abilities: Abilities| abilities.stun(defender, 1.0)).unwrap();
            } else {
                let said = finish(&mut app, defender);
                assert_eq!(outcome(&said, defender, AbilityType::Riposte), Some(Outcome::Landed));
            }
            assert_eq!(status(&app, defender).block, None, "its guard goes down with it");
        }
    }

    #[test]
    fn a_slam_slows_whoever_stands_on_its_ground() {
        let mut app = level_ground();
        let (brute, near, far, behind) = (striker(&mut app, 0, AbilityType::Slam), swordsman(&mut app, 1), swordsman(&mut app, 2), swordsman(&mut app, -1));
        app.update();
        winds_up(&mut app, brute, AbilityType::Slam, near);
        finish(&mut app, brute);
        for (whom, caught) in [(near, true), (far, true), (behind, false)] {
            assert_eq!((status(&app, whom).slow.is_some(), health(&app, whom) < 1000.0), (caught, caught), "at {}", q_of(&app, whom));
        }
    }

    /// Past its foe's forward faces, and no further than a body in its way.
    #[test]
    fn a_slip_takes_its_user_round_its_foe_and_through_no_one() {
        for shut in [false, true] {
            let mut app = level_ground();
            let (sprite, foe) = (striker(&mut app, 0, AbilityType::Slip), swordsman(&mut app, 1));
            turned_to(&mut app, foe, -1);
            let at = |app: &App, ent: Entity| *app.world().get::<Loc>(ent).unwrap();
            let (stood, center) = (at(&app, sprite), at(&app, foe));
            let beside: Vec<Qrz> = center.ring(1).into_iter().filter(|tile| tile.flat_distance(&stood) == 1).collect();
            let friends: Vec<Entity> = beside.into_iter().filter(|_| shut).map(|tile| {
                let friend = swordsman(&mut app, 0);
                app.world_mut().entity_mut(friend).insert(Loc::new(tile));
                friend
            }).collect();
            fighting(&mut app, &friends);
            app.update();
            winds_up(&mut app, sprite, AbilityType::Slip, foe);
            finish(&mut app, sprite);
            app.update();
            let came = at(&app, sprite);
            assert_eq!(came.flat_distance(&center), 1);
            assert_eq!(came == stood, shut, "it came to {came:?}");
            assert_eq!(targeting::flanked(app.world().get::<Heading>(foe), &center, &came), !shut);
        }
    }

    #[test]
    fn a_nick_springs_clear_and_a_fade_hides_its_user_until_it_winds_up_again() {
        for (blow, hides) in [(AbilityType::Nick, false), (AbilityType::Fade, true)] {
            let mut app = level_ground();
            let (beast, foe) = (striker(&mut app, 0, blow), swordsman(&mut app, 1));
            app.world_mut().entity_mut(beast).insert(crate::behaviour::Bar(vec![blow, AbilityType::Smash]));
            app.update();
            winds_up(&mut app, beast, blow, foe);
            finish(&mut app, beast);
            app.update();
            assert_eq!(q_of(&app, beast), -(Tuning::DEFAULT.spring_clear as i32), "{blow:?}");
            assert_eq!(status(&app, beast).is_lurking(), hides, "{blow:?}");

            let beside = q_of(&app, beast) + 1;
            moved_to(&mut app, foe, beside);
            let rested = game_now(&app) + Duration::from_secs_f32(Tuning::DEFAULT.blow(blow).unwrap().rest);
            clock_to(&mut app, rested);
            app.update();
            winds_up(&mut app, beast, AbilityType::Smash, foe);
            assert!(!status(&app, beast).is_lurking(), "it is seen to wind up");
        }
    }

    /// A beast on the four tiles `(0, 0)` to `(-3, 0)`, facing up the axis
    fn long_beast(app: &mut App, blows: &[AbilityType]) -> Entity {
        let beast = striker(app, 0, blows[0]);
        let ahead = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 });
        let lies = common_bevy::components::behind::Behind::laid(*app.world().get::<Loc>(beast).unwrap(), ahead, 6.0, app.world().resource::<Map>());
        assert_eq!(lies.lies().count(), 3);
        app.world_mut().entity_mut(beast).insert((crate::behaviour::Bar(blows.to_vec()), lies, ahead));
        beast
    }

    /// Whichever part of a long body a blow reaches it lands on it, and once
    /// however many of its tiles the blow covers.
    #[test]
    fn a_blow_on_any_part_of_a_long_body_lands_once() {
        for q in [1, -4] {
            let mut app = level_ground();
            let beast = long_beast(&mut app, &[AbilityType::Snap]);
            let one = swordsman(&mut app, q);
            turned_to(&mut app, one, -q.signum());
            fighting(&mut app, &[one, beast]);
            let said = used(&mut app, one, AbilityType::Cut, None);
            let landed = said.iter().filter(|event| matches!(event, GameEvent::Resolved { ent, outcome: Outcome::Landed, .. } if *ent == one)).count();
            assert_eq!(landed, 1, "from {q}: {said:?}");
            assert!(health(&app, beast) < 1000.0);
        }
    }

    /// Its snap is a blow as any other: a parry stops it and drains its guard.
    #[test]
    fn a_long_bodys_snap_is_parried() {
        let tuning = Tuning::DEFAULT;
        let mut app = level_ground();
        let beast = long_beast(&mut app, &[AbilityType::Snap, AbilityType::Swipe]);
        let one = swordsman(&mut app, 1);
        turned_to(&mut app, one, -1);
        fighting(&mut app, &[one, beast]);
        let whole = health(&app, one);
        let lands = winds_up(&mut app, beast, AbilityType::Snap, one);
        assert_eq!(activating(&app, beast).unwrap().ability, AbilityType::Snap);
        press(&mut app, one, AbilityType::Parry, lands - Duration::from_secs_f32(tuning.parry_secs * 0.5));
        app.update();
        clock_to(&mut app, lands);
        app.update();
        assert_eq!((health(&app, one), guard(&app, beast).state), (whole, tuning.guard_pool - tuning.parry_guard));
    }

    /// A swipe is its tail's: it lands on those beside its tail, past either
    /// flank, and on none ahead of its hips.
    #[test]
    fn a_long_bodys_swipe_lands_round_its_tail() {
        let mut app = level_ground();
        let beast = long_beast(&mut app, &[AbilityType::Swipe]);
        let at = |app: &mut App, q: i32, r: i32| {
            let ent = swordsman(app, q);
            app.world_mut().entity_mut(ent).insert(Loc::new(Qrz { q, r, z: 1 }));
            ent
        };
        let (left, right, end) = (at(&mut app, -2, -1), at(&mut app, -3, 1), at(&mut app, -4, 0));
        let (nose, shoulder) = (at(&mut app, 1, 0), at(&mut app, 0, 1));
        let all = [left, right, nose, shoulder, end];
        fighting(&mut app, &[left, right, nose, shoulder, end, beast]);
        let whole = all.map(|ent| health(&app, ent));
        winds_up(&mut app, beast, AbilityType::Swipe, nose);
        finish(&mut app, beast);
        let hurt: Vec<bool> = all.into_iter().zip(whole).map(|(ent, whole)| health(&app, ent) < whole).collect();
        assert_eq!(hurt, [true, true, false, false, false], "beside the tail on both sides, not at its nose nor its shoulder, nor past the reach of its tip");
    }

    #[test]
    fn a_parry_costs_endurance_and_one_that_stops_nothing_leaves_its_user_open() {
        let tuning = Tuning::DEFAULT;
        let mut app = arena();
        let one = swordsman(&mut app, 0);
        app.update();
        let pool = endurance(&app, one);
        ask(&mut app, one, AbilityType::Parry, None);
        assert!((pool - endurance(&app, one) - tuning.parry_cost).abs() < 1.0);
        press(&mut app, one, AbilityType::Cut, Moment::ZERO);
        frame(&mut app);
        assert_eq!(activating(&app, one).map(|activation| activation.ability), Some(AbilityType::Parry), "it can do nothing else meanwhile");
        let said = finish(&mut app, one);
        assert_eq!(outcome(&said, one, AbilityType::Parry), Some(Outcome::Missed));
    }

    #[test]
    fn a_broken_guard_ends_what_its_holder_was_at_and_opens_it_and_its_cycle_goes_on() {
        let tuning = Tuning::DEFAULT;
        let mut app = arena();
        let (one, dog) = (swordsman(&mut app, 0), striker(&mut app, 1, AbilityType::Bite));
        app.world_mut().entity_mut(dog).insert(crate::behaviour::Bar(vec![AbilityType::Bite, AbilityType::Flurry, AbilityType::Rush]));
        turned_to(&mut app, dog, -1);
        fighting(&mut app, &[one, dog]);
        used(&mut app, one, AbilityType::Cut, None);
        let plain = 1000.0 - health(&app, dog);
        winds_up(&mut app, dog, AbilityType::Bite, one);
        finish(&mut app, dog);
        let rested = game_now(&app) + Duration::from_secs(2);
        clock_to(&mut app, rested);
        winds_up(&mut app, dog, AbilityType::Bite, one);
        assert_eq!(activating(&app, dog).unwrap().ability, AbilityType::Flurry, "the next of its cycle, whatever is asked");
        app.world_mut().run_system_once(move |mut abilities: Abilities| abilities.unguard(dog, 1_000.0)).unwrap();
        assert!(guard(&app, dog).broken() && status(&app, dog).is_held() && activating(&app, dog).is_none());

        let before = health(&app, dog);
        let later = game_now(&app) + Duration::from_secs(1);
        clock_to(&mut app, later);
        used(&mut app, one, AbilityType::Cut, None);
        let open = before - health(&app, dog);
        assert!(open > plain * (1.0 + tuning.guard_open_share) * (1.0 - 2.0 * tuning.damage_spread), "{open} against {plain}");

        let recovered = game_now(&app) + Duration::from_secs_f32(tuning.guard_open_secs);
        clock_to(&mut app, recovered);
        // A hold runs down by the frame and not by the clock
        app.world_mut().get_mut::<Status>(dog).unwrap().held = None;
        winds_up(&mut app, dog, AbilityType::Bite, one);
        assert_eq!(activating(&app, dog).unwrap().ability, AbilityType::Rush, "the one behind the blow it lost, which is not struck again");
    }

    #[test]
    fn a_guard_rests_then_gathers_and_a_broken_one_is_whole_at_once() {
        let mut held = Guard::full(100.0);
        assert!(!held.drain(40.0, 4.0, 3.0) && held.state == 60.0);
        held.gather(0.1, 3.9);
        assert_eq!(held.state, 60.0, "it rests first");
        held.gather(0.1, 0.2);
        held.gather(0.1, 1.0);
        assert_eq!(held.state, 70.0);
        assert!(held.drain(80.0, 4.0, 3.0) && held.broken());
        assert!(!held.drain(80.0, 4.0, 3.0), "a broken one has none to take");
        held.gather(0.1, 2.0);
        assert!(held.broken());
        held.gather(0.1, 1.1);
        assert_eq!(held.state, 100.0);
    }
}
