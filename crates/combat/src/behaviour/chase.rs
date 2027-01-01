use std::{collections::HashSet, time::Duration};

use bevy::{ecs::query::QueryItem, prelude::*};

use common_bevy::{
    components::{
        AirTime, Loc, resources::Health,
        behaviour::Side, heading::Heading, status::Status, ActorAttributes, AttackRange, target::Target,
    },
    message::{Event, Do, Component as MessageComponent},
    moment::{lasting, Moment},
    path::goes_on,
    plugins::nntree::*,
    resources::map::Map,
    settings::Settings,
    systems::{bodies::{lain, nearest, Held}, movement::{self, Climb}, physics::Walk, targeting::{unseen, Ground}},
};
use common_bevy::message::AbilityType;
use qrz::Qrz;

use super::{perception::Sight, trail::{Goal, Lead, Trail}, Bar, Body, BodyItem};
use crate::engagement::{AssignedHex, EngagementMember};
use common_bevy::tuning::Tuning;

/// How near its engagement's place a returning NPC counts as home, in tiles.
const HOME: i32 = 2;

/// An NPC's pursuit of what it fights: it takes a hostile within
/// `acquisition_range` as its `Target` and keeps it while that one lives
/// and it sees it (`targeting::unseen`), and steps to whichever of its own
/// tile and its uncrowded neighbours it is soonest to strike from. Its
/// `Target` is this system's alone to set (`targeting::update_targets` leaves
/// every `Chase` be).
///
/// It steps by where it perceives its target to stand, as late as its
/// [`Sight`] sees it, and stands while it has yet to see it; one without a
/// `Sight` sees it at once. Only the turn of a blow under way is by where its
/// target is.
///
/// It strikes from its assigned hex where it has one (`AssignedHex`), else
/// from wherever its target is within its `AttackRange`. A step that gives
/// ground it takes backing away, facing its target; keeping to its tile, it
/// stands and faces it. Winding up a blow it holds its ground, and is turned
/// to its target wherever that goes until `Tuning::set_secs` before the blow
/// lands; from then on it holds its heading too, and a foe that is off the
/// blow's ground by the end has answered it. One longer than a tile turns to
/// no one where it stands, and holds its heading from the first.
///
/// Where the straight way to its target is shut it takes the shortest it
/// can climb ([`Trail`], [`Climb::BOUND`]): up a ledge no player tops, over
/// a blockade, round what is left. One longer than a tile goes on foot, by
/// what it turns (`path::goes_on`), and cannot turn where it stands: so it
/// goes to where the blow whose turn it is would land from how it lies
/// ([`lands`]), its jaws before its target or its hips beside it, round
/// whatever body is in the way, and stands there until it has struck. Where it
/// has not come to lie so in `Tuning::seek_secs` that blow's turn passes.
///
/// Further than `leash_distance` from its engagement's place, or with no
/// way to its target, it lets it go and walks home (`Status::returning`),
/// taking no target until it is back, and none it has no way to. So it does
/// with nothing to fight, off the ground it strolls over and with no way on
/// from there: a way home is looked for further than any other
/// ([`Trail::lead_home`]).
///
/// With nothing to fight it strolls: every [`LINGER`] it has a new spot
/// within [`STROLL`] tiles of its engagement's place ([`spot`]), walks
/// there over dry ground at a walk (`Status::burden`) and stands. It
/// takes a target from wherever it then is, alone: none calls another. One
/// that `roams` has a place that goes along a route: it follows by what a
/// route asks ([`Climb::JUMP`]), through water too, and runs where it has
/// fallen behind.
#[derive(Clone, Component, Copy, Debug)]
#[require(Trail)]
pub struct Chase {
    pub acquisition_range: u32,
    pub leash_distance: i32,
    /// Whether its engagement's place goes along a route
    pub roams: bool,
}

/// How far from its engagement's place an NPC with nothing to fight
/// strolls, in tiles.
pub const STROLL: u32 = 4;

/// How long an NPC keeps to one spot of its stroll, the walk there
/// included.
pub const LINGER: Duration = Duration::from_secs(20);

/// The column `npc` strolls to at `now` round `home`: one of the tiles
/// within [`STROLL`] of it, drawn anew each [`LINGER`], each NPC's spells
/// turning over at a moment of its own. It is the same each time it is
/// asked, so a stroll keeps nothing.
fn spot(dice: &crate::dice::Dice, npc: Entity, home: Qrz, now: Moment) -> Qrz {
    let offset = LINGER.mul_f32(dice.roll(("stroll", npc)).share());
    let spell = (now.since(Moment::ZERO) + offset).as_millis() / LINGER.as_millis();
    let mut nth = dice.roll(("stroll", npc, spell)).pick((3 * STROLL * (STROLL + 1) + 1) as usize);
    let mut ring = 0;
    loop {
        let tiles = (6 * ring).max(1) as usize;
        if nth < tiles {
            return home.ring(ring)[nth];
        }
        nth -= tiles;
        ring += 1;
    }
}

/// The neighbour of the floor tile `from` a strolling NPC steps to on its
/// way to the column `spot`: one nearer it, dry and not crowded. None
/// where it has arrived or no such tile leads on, and it stands.
fn stroll(map: &Map, nntree: &NNTree, from: Qrz, spot: Qrz) -> Option<Qrz> {
    nearer(map, nntree, from, None, spot).find(|next| map.water_over(*next).is_none())
}

/// Holds `npc` to a walk, or lets it run, from its next tick on: the last
/// said in a tick is what holds.
fn amble(commands: &mut Commands, npc: Entity, walks: bool) {
    commands.queue(move |world: &mut World| {
        if world.get::<Status>(npc).is_some_and(|status| status.burden != walks) {
            world.get_mut::<Status>(npc).unwrap().burden = walks;
        }
    });
}

/// Has `npc`, a tick's walk toward the floor tile `step` behind it, jump
/// where that, or once it is there the step after it on its way, is up a
/// ledge or over a blockade and a jump from where it now is comes down on
/// it ([`BodyItem::jump`]): at a run, or where that would carry it past, at
/// a walk, or where that is too slow to bring the length of it over, at a
/// run it holds from once it is there. It is held to that pace until it is
/// down. One that clings walks up it instead.
#[allow(clippy::too_many_arguments)]
fn take_off(commands: &mut Commands, npc: Entity, status: Option<&Status>, body: &mut BodyItem, trail: &mut Trail, step: Qrz, speed: f32, dt: i16, map: &Map, settings: &Settings) {
    let Some(at) = map.stood(body.position.reached(map)) else { return };
    let Some(next) = (if at == step { trail.after(step) } else { Some(step) }) else { return };
    let pace = |walks: bool| status.map_or(1.0, |status| Status { burden: walks, ..*status }.pace(settings));
    let ways = [(false, false), (true, false), (false, true)];
    if let Some((walks, _)) = ways.into_iter().find(|&(walks, holds)| body.jump(at, next, holds, speed, pace(walks), dt, map, settings)) {
        trail.onto = Some(next);
        amble(commands, npc, walks);
    }
}

/// Has `npc` walk home, or be there, and tells its clients: they
/// regenerate its health as the server does.
fn returns(commands: &mut Commands, npc: Entity, returning: bool) {
    commands.queue(move |world: &mut World| {
        let Some(mut status) = world.get_mut::<Status>(npc) else { return };
        status.returning = returning;
        let status = *status;
        world.write_message(Do { event: Event::Incremental { ent: npc, component: MessageComponent::Status(status) } });
    });
}

/// Whether the floor tile `tile` has room to stand on
pub(super) fn uncrowded(nntree: &NNTree, tile: Qrz) -> bool {
    nntree.locate_all_at_point(&Loc::new(tile + Qrz::Z)).count() < 7
}

/// The tiles beside the floor tile `from` it walks onto on its way to `goal`
/// over open ground: those that lie nearer that and are not crowded, and that a
/// body longer than a tile goes on to from the one it `came` from ([`goes_on`]).
fn nearer<'a>(map: &'a Map, nntree: &'a NNTree, from: Qrz, came: Option<Qrz>, goal: Qrz) -> impl Iterator<Item = Qrz> + 'a {
    let left = from.flat_distance(&goal);
    map.steps(from, Climb::WALK).filter(move |next| next.flat_distance(&goal) < left && goes_on(came, *next) && uncrowded(nntree, *next))
}

/// Whether `blow`, struck by a body longer than a tile that lies on `lies`, its
/// front first, would land on one at `at` once it has turned its head to that
/// one as far as it turns.
fn lands(blow: AbilityType, lies: &[Loc], at: Loc, tuning: &Tuning) -> bool {
    Ground::of(blow, lies.iter().copied(), super::looks(lies, *at).as_ref(), tuning).is_some_and(|ground| ground.covers(at))
}

/// How many NPCs it takes for [`chase`] to share them out among threads: each
/// steps by what the others were at before any did, so who is asked first is
/// nothing to it, and a few are soonest done by one.
const CROWD: usize = 64;

/// What [`chase`] reads of an NPC, and moves of it.
type Chasing = (
    Entity,
    &'static Chase,
    &'static Loc,
    Body,
    Option<&'static ActorAttributes>,
    &'static mut Target,
    &'static EngagementMember,
    Option<&'static AssignedHex>,
    &'static Side,
    Option<&'static Status>,
    (Option<&'static Bar>, Option<&'static Sight>, &'static AttackRange, &'static mut Trail, Option<&'static mut crate::dice::Rolls>),
    (Option<&'static common_bevy::components::activation::Activating>, Option<&'static mut common_bevy::components::activation::Cycle>),
);

pub fn chase(
    tuning: Res<Tuning>,
    (mut commands, apart): (Commands, ParallelCommands),
    mut actors: ParamSet<(Query<Chasing>, Query<(Entity, &AirTime)>)>,
    q_target: Query<(&Loc, &Health, &Side, Option<&ActorAttributes>, Option<&Status>, Option<&AttackRange>)>,
    q_home: Query<&Loc, Without<Chase>>,
    nntree: Res<NNTree>,
    map: Res<Map>,
    dt: Res<Time>,
    dice: Res<crate::dice::Dice>,
    (runtime, settings, holding): (Option<Res<crate::RunTime>>, Res<common_bevy::settings::Settings>, Option<Res<Held>>),
) {
    let now = runtime.map_or(Moment::ZERO + dt.elapsed(), |runtime| runtime.now(&dt));
    // Who is off the ground, read apart from the bodies this moves
    let airborne: HashSet<Entity> = actors.p1().iter().filter(|(_, air)| air.state.airborne()).map(|(ent, _)| ent).collect();
    // The tile a foe on `at` is come at by: the one it stands at, or for one
    // off the ground, the one over the ground under it
    let come_at = |foe: Entity, at: Loc| match airborne.contains(&foe) {
        true => map.stood(*at).map_or(at, |floor| Loc::new(floor + Qrz::Z)),
        false => at,
    };
    let step = |(npc, &chase, loc, mut body, attrs, mut target, member, assigned, own_side, status, (bar, sight, range, mut trail, mut rolls), (activating, mut turns)): QueryItem<'_, '_, Chasing>, commands: &mut Commands| {
        // Held, or winding up a blow: it does not walk
        let winds = activating.and_then(|activating| activating.0);
        let committed = winds.is_some();
        let stands = Status::holds(status) || committed;
        // A blow under way was brought to bear, whether or not a tick of this
        // came between
        if committed {
            trail.seeks = None;
        }
        let dt_ms = dt.delta().as_millis() as i16;
        let (own, pace) = (attrs.map_or(0.005, |a| a.movement_speed()), Status::pace_of(status, &settings));
        let floor = map.stood(**loc);
        let came = body.came();
        let [bound, jump] = [Climb::BOUND, Climb::JUMP].map(|climb| body.climb(climb, own));

        // A step off the ground, a jump from its crouch on, it goes through
        // with, as brings it down where the step takes it
        // ([`BodyItem::comes_down_on`]), and else, or held, straight down.
        // With its forelegs out over an edge it goes on: it is told of, and
        // fought, as on the ground under them. It goes by its way from there,
        // where that is not up, or to whichever tile it walks onto lies most
        // nearly ahead, and with neither ahead over the tile it comes down on
        let airborne = body.airtime.state.airborne();
        let hangs = body.hangs(&map);
        let on = floor.filter(|_| hangs && !stands).and_then(|floor| {
            let turn = |next: &Qrz| Heading::between(floor, *next).map_or(u8::MAX, |way| body.heading.turn_toward(way).1);
            let onward = trail.onward(floor).filter(|&next| next.z - floor.z <= 1 && bound.goes(&map, floor, next));
            onward.or_else(|| map.steps(floor, Climb::WALK).min_by_key(turn)).map(|next| (floor, next))
        });
        if let Some((floor, next)) = on {
            body.step_toward(floor, next, None, own, pace, dt_ms, &map, &settings);
            return;
        }
        if hangs || airborne && (stands || trail.onto.is_some()) {
            let on = if hangs {
                (!stands).then_some(Walk::Forward)
            } else {
                trail.onto.filter(|_| !stands).and_then(|onto| body.comes_down_on(onto, body.airtime.state, own, pace, dt_ms, &map, &settings))
            };
            body.fly(if hangs { floor } else { trail.onto }, on.unwrap_or(Walk::Still), own, pace, dt_ms, &map, &settings);
            // Down with nothing to fight, it strolls on
            if !hangs && body.airtime.state.grounded() && target.entity.is_none() && !status.is_some_and(|status| status.returning) {
                amble(commands, npc, true);
            }
            return;
        }
        trail.onto = None;

        // Until its blow is set it is square to its foe, where that is and not
        // where it last saw it, or whoever kept going round it would be off the
        // blow's ground without a thought for it
        let turns_with = winds.filter(|blow| !Status::holds(status) && came.is_empty() && now + lasting(tuning.set_secs) < blow.ends());
        if let Some((at, ..)) = turns_with.and(target.entity).and_then(|foe| q_target.get(foe).ok()) {
            body.turn_to(loc, **at, pace, dt_ms, &map, &settings);
        }
        if stands || body.unlaid() {
            return;
        }
        let Ok(&home) = q_home.get(member.0) else {
            return;
        };
        let from_home = loc.flat_distance(&home);
        if status.is_some_and(|status| status.returning) {
            amble(commands, npc, false);
            if from_home <= HOME {
                returns(commands, npc, false);
            } else if let Some(floor) = floor {
                let place = map.stood(*home).unwrap_or(*home);
                let next = match trail.lead_home(&map, floor, &came, place, |at, _| at.flat_distance(&place) <= HOME, bound, now) {
                    Lead::Along(next, _) => Some(next),
                    // With no way home it goes as near as it can
                    Lead::Open | Lead::Shut => nearer(&map, &nntree, floor, came.first().copied(), *home).next(),
                };
                if let Some(next) = next {
                    trail.steps(&map, floor, next);
                    body.step_toward(floor, next, trail.after(next), own, pace, dt_ms, &map, &settings);
                    take_off(commands, npc, status, &mut body, &mut trail, next, own, dt_ms, &map, &settings);
                }
            }
            return;
        }

        // Past its leash it lets go and goes home
        if from_home > chase.leash_distance {
            *target = Target::default();
            returns(commands, npc, true);
            return;
        }

        // The target it has, while that one lives and it sees it, else any
        // hostile in sight
        let seen = |other: Entity| q_target.get(other).is_ok_and(|(at, _, _, _, status, _)| {
            !unseen(status, AttackRange::default().0, loc.flat_distance(at))
        });
        let had = target.entity.filter(|&held| q_target.get(held).is_ok_and(|(_, health, ..)| health.current() > 0.0) && seen(held));
        let held = had
            .or_else(|| {
                let foes: Vec<Entity> = super::hostiles_near(&nntree, npc, *loc, chase.acquisition_range, *own_side, |other| {
                    q_target.get(other).ok().filter(|_| seen(other)).map(|(_, health, side, ..)| (*side, health.current()))
                }).collect();
                let rolls = rolls.as_deref_mut()?;
                (!foes.is_empty()).then(|| foes[dice.draw(rolls, ("foe", npc)).pick(foes.len())])
            });
        // One it has no way to it lets go, or never takes
        let reach = range.0;
        let reached = |trail: &mut Trail, floor: Qrz, foe: Entity, at: Loc| {
            let at = come_at(foe, at);
            trail.lead(&map, floor, &came, map.stood(*at).unwrap_or(*at - Qrz::Z), |from, _| Loc::new(from + Qrz::Z).distance(&at) <= reach, bound, now)
        };
        // Of one longer than a tile that is asked as it takes it, and from
        // then on as it seeks to strike it
        let shut = held.zip(floor).filter(|_| had.is_none() || assigned.is_none() && came.is_empty()).is_some_and(|(foe, floor)| {
            q_target.get(foe).is_ok_and(|(&at, ..)| reached(&mut trail, floor, foe, at) == Lead::Shut)
        });
        if shut && had.is_some() && from_home > HOME {
            *target = Target::default();
            returns(commands, npc, true);
            return;
        }
        // A foe's body on the way to the one it chases is the one it chases
        // from there on: whoever stands before a friend takes its foes
        let held = held.filter(|_| !shut).map(|foe| {
            let at = q_target.get(foe).ok().map(|(&at, ..)| at);
            at.zip(holding.as_ref()).and_then(|(at, holding)| holding.hider(*loc, at, *own_side, foe)).unwrap_or(foe)
        });
        if target.entity != held {
            target.entity = held;
            target.last_target = held.or(target.last_target);
        }
        // One whose place has gone on ahead runs after it
        let behind = chase.roams && from_home > 3 * STROLL as i32;
        amble(commands, npc, held.is_none() && !behind);
        let Some(held) = held else {
            trail.seeks = None;
            let to = spot(&dice, npc, *home, now);
            let next = floor.and_then(|floor| match chase.roams || !came.is_empty() {
                false => stroll(&map, &nntree, floor, to),
                true => {
                    let to = map.stood(Qrz { z: home.z, ..to })?;
                    match trail.lead(&map, floor, &came, to, |at, _| at == to, jump, now) {
                        Lead::Along(next, _) => Some(next),
                        Lead::Open => nearer(&map, &nntree, floor, came.first().copied(), to).next(),
                        Lead::Shut => None,
                    }
                }
            });
            // Led off by a foe it has no more, to where it has no way to stroll
            // on by, it goes home
            if next.is_none() && floor.is_some() && from_home > STROLL as i32 {
                returns(commands, npc, true);
            }
            match floor.zip(next) {
                Some((floor, next)) => {
                    trail.steps(&map, floor, next);
                    body.step_toward(floor, next, trail.after(next), own, pace, dt_ms, &map, &settings);
                    take_off(commands, npc, status, &mut body, &mut trail, next, own, dt_ms, &map, &settings);
                }
                // Standing, it still comes down from a step it was on
                None if body.airtime.state.airborne() => {
                    let facing = *body.heading;
                    body.steer(facing, Walk::Still, 0.0, pace, dt_ms, &map, &settings);
                }
                None => {}
            }
            return;
        };
        let seen_at = match sight {
            Some(sight) => sight.seen(held),
            None => q_target.get(held).ok().map(|(&loc, ..)| loc),
        };
        let Some(target_loc) = seen_at else { return };

        // It stands winded behind the last of its cycle, and for a blow that
        // reaches further than it comes to strike it stands off where it is
        // in its reach, and faces its foe. A burst is struck at no one, and
        // it comes on for that as for any other
        let blows = bar.map_or(&[][..], |bar| &bar.0);
        let cycle = turns.as_deref().copied().unwrap_or_default();
        if cycle.winded(blows, now, &tuning) {
            return;
        }
        let stands_off = cycle.next(blows, now, None).filter(|(_, blow)| !blow.bursts()).and_then(|(_, blow)| blow.sweep(&tuning))
            .is_some_and(|sweep| sweep.reach > reach as f32 && loc.distance(&target_loc) as f32 <= sweep.reach);
        if stands_off {
            body.face(loc, *target_loc, pace, dt_ms, &map, &settings);
            return;
        }

        // On a face with its foe at the foot of it, its `Loc` is on the foe's
        // tile already: it comes on down until it hangs over the foe
        let hangs = !came.is_empty() && loc.flat_distance(&target_loc) == 0;
        if let Some(left) = hangs.then(|| movement::left_to_hang(*body.position, &map)).flatten() {
            let facing = *body.heading;
            let ms = (left / (own * pace).max(1e-6)).ceil().min(dt_ms as f32) as i16;
            body.steer(facing, Walk::Forward, own, pace, ms, &map, &settings);
            return;
        }

        // One longer than a tile strikes from where its next blow lands, a
        // burst on whoever is on its ground. By its foe and with no way to lie
        // so it stands, until that blow's turn has passed
        let mut lead = Lead::Shut;
        if let Some((place, blow)) = cycle.next(blows, now, None).filter(|_| !came.is_empty()) {
            let lies: Vec<Loc> = lain(*loc, body.behind).collect();
            let anyone = || Ground::of(blow, lies.iter().copied(), Some(&*body.heading), &tuning).is_some_and(|ground| {
                super::catches(&nntree, npc, &ground, *own_side, |other| q_target.get(other).ok().map(|(_, health, side, ..)| (*side, health.current())))
            });
            if lands(blow, &lies, target_loc, &tuning) || blow.bursts() && anyone() {
                body.face(loc, *target_loc, pace, dt_ms, &map, &settings);
                return;
            }
            let by = nearest(lies.iter().copied(), target_loc).distance(&target_loc) <= reach;
            let seeks = trail.seeks.or((by && now >= cycle.rested(blows, &tuning)).then_some(now));
            trail.seeks = seeks;
            if let Some(turns) = turns.as_mut().filter(|_| seeks.is_some_and(|since| now.since(since) >= lasting(tuning.seek_secs))) {
                turns.pass(place, blows, now, &tuning);
                trail.seeks = None;
                return;
            }
            if let Some(floor) = floor {
                let foe = come_at(held, target_loc);
                let goal = Goal { at: map.stood(*foe).unwrap_or(*foe - Qrz::Z), blow: Some(blow) };
                let there = |at: Qrz, behind: &[Qrz]| {
                    let lies: Vec<Loc> = std::iter::once(&at).chain(behind).map(|&tile| Loc::new(tile + Qrz::Z)).collect();
                    lands(blow, &lies, foe, &tuning)
                };
                lead = trail.lead(&map, floor, &came, goal, there, bound.round(body.shut()), now);
            }
            if lead == Lead::Shut && by {
                body.face(loc, *target_loc, pace, dt_ms, &map, &settings);
                return;
            }
        }

        let Some(floor) = floor else { return };
        // What leads it to its place round its target, or where nothing does,
        // to anywhere it strikes from
        let place = assigned.filter(|_| came.is_empty()).and_then(|hex| map.stood(hex.0));
        if let Some(place) = place {
            lead = trail.lead(&map, floor, &came, place, |at, _| at == place, bound, now);
        }
        let placed = place.is_some() && lead != Lead::Shut;
        if lead == Lead::Shut {
            lead = reached(&mut trail, floor, held, target_loc);
            if lead == Lead::Shut {
                *target = Target::default();
                if from_home > HOME {
                    returns(commands, npc, true);
                }
                return;
            }
        }
        // How many steps from a tile it strikes its target
        let to_strike = |at: Qrz| -> i32 {
            // Along a way every other tile is a step further from its end
            if let Lead::Along(next, left) = lead {
                return left as i32 + if at == next { -1 } else { 1 };
            }
            match assigned.filter(|_| placed) {
                Some(hex) => at.flat_distance(&hex.0),
                None => (Loc::new(at + Qrz::Z).distance(&target_loc) - range.0).max(0),
            }
        };
        let along = match lead {
            Lead::Along(next, _) => Some(next),
            Lead::Open | Lead::Shut => None,
        };
        // One that clings comes down a face over its foe's head
        let over_foe = |step: Qrz| Some(step) == along && !came.is_empty() && floor.z - step.z > 1;
        // Of those no nearer than its own it keeps to that
        let next = std::iter::once(floor)
            .chain(map.steps(floor, Climb::WALK).filter(|&step| Some(step) != along && goes_on(came.first().copied(), step)).chain(along).filter(|&step| uncrowded(&nntree, step) && (!body.shut().holds(step) || over_foe(step))))
            .min_by_key(|&at| to_strike(at))
            .filter(|&next| next != floor);
        let Some(next) = next else {
            body.face(loc, *target_loc, pace, dt_ms, &map, &settings);
            return;
        };
        trail.steps(&map, floor, next);
        // A step that gives ground it takes backing away, facing its
        // target, so it never turns its back or costs it a swing
        if along != Some(next) && next.flat_distance(&target_loc) > floor.flat_distance(&target_loc) {
            body.back_toward(loc, floor, next, *target_loc, own, pace, dt_ms, &map, &settings);
        } else {
            body.step_toward(floor, next, trail.after(next), own, pace, dt_ms, &map, &settings);
            take_off(commands, npc, status, &mut body, &mut trail, next, own, dt_ms, &map, &settings);
        }
    };
    let mut chasing = actors.p0();
    if chasing.iter().count() < CROWD {
        chasing.iter_mut().for_each(|npc| step(npc, &mut commands));
    } else {
        chasing.par_iter_mut().for_each(|npc| apart.command_scope(|mut commands| step(npc, &mut commands)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use common_bevy::components::{behind::Behind, entity_type::EntityType, position::Position, Air, Turn};
    use common_bevy::systems::bodies::Shut;

    const REACH: i32 = 2;
    const LEASH: i32 = 20;

    /// A world of flat ground with an engagement's place at the origin.
    fn ground() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(NNTreePlugin);
        app.add_message::<Do>();
        app.init_resource::<Time>();
        app.insert_resource(crate::dice::Dice::seeded(0));
        app.init_resource::<Tuning>();
        app.init_resource::<common_bevy::settings::Settings>();
        app.register_required_components::<Chase, crate::dice::Rolls>();
        let tiles = Map::new(qrz::Map::new(1.0, 0.8));
        for q in -4..=LEASH + 8 {
            for r in -4..=4 {
                tiles.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(default()));
            }
        }
        app.insert_resource(tiles);
        let home = app.world_mut().spawn(Loc::new(Qrz { q: 0, r: 0, z: 1 })).id();
        (app, home)
    }

    fn actor(app: &mut App, side: Side, q: i32) -> Entity {
        let loc = Loc::new(Qrz { q, r: 0, z: 1 });
        let ent = app.world_mut().spawn((loc, side, Health::full(100.0))).id();
        app.world_mut().entity_mut(ent).insert(NearestNeighbor::new(ent, loc));
        ent
    }

    fn npc(app: &mut App, home: Entity, q: i32) -> Entity {
        let ent = actor(app, Side::WILD, q);
        app.world_mut().entity_mut(ent).insert((
            Chase { acquisition_range: 10, leash_distance: LEASH, roams: false },
            AttackRange(REACH),
            Target::default(),
            EngagementMember(home),
            Position::at_tile(Qrz { q, r: 0, z: 1 }),
            Heading::default(),
            Turn::default(),
            AirTime::default(),
            Status::default(),
        ));
        ent
    }

    /// Gives `npc` a pig's body and the speed one has, where it goes on
    /// `four` legs: its nose is ahead of it, and held as it is.
    fn on_four(app: &mut App, npc: Entity, four: bool) {
        if four {
            bodied(app, npc, common_bevy::animal::Animal::Pig);
        }
    }

    /// Gives `npc` the body of a `kind`, and the speed one has.
    fn bodied(app: &mut App, npc: Entity, kind: common_bevy::animal::Animal) {
        use common_bevy::components::entity_type::actor::{ActorIdentity, ActorImpl, Approach, Origin, Resilience};
        let body = EntityType::Actor(ActorImpl::new(Origin::Evolved, Approach::Direct, Resilience::Vital, ActorIdentity::Animal(kind)));
        app.world_mut().entity_mut(npc).insert((body, ActorAttributes::default()));
    }

    fn run(app: &mut App) {
        app.world_mut().run_system_once(chase).unwrap();
    }

    fn target_of(app: &App, npc: Entity) -> Option<Entity> {
        app.world().get::<Target>(npc).unwrap().entity
    }

    #[test]
    fn it_keeps_its_target_while_that_one_lives_and_takes_another_when_it_falls() {
        let (mut app, home) = ground();
        let hunter = npc(&mut app, home, 1);
        assert_eq!({ run(&mut app); target_of(&app, hunter) }, None, "nothing in sight, nothing targeted");

        let first = actor(&mut app, Side::PLAYERS, 6);
        let friend = actor(&mut app, Side::WILD, 2);
        run(&mut app);
        assert_eq!(target_of(&app, hunter), Some(first), "the one hostile in sight, never its own side");

        let nearer = actor(&mut app, Side::PLAYERS, 3);
        run(&mut app);
        assert_eq!(target_of(&app, hunter), Some(first), "a nearer hostile does not draw it off");

        app.world_mut().get_mut::<Health>(first).unwrap().state = 0.0;
        run(&mut app);
        assert_eq!(target_of(&app, hunter), Some(nearer), "its target fell: the next in sight");
        let _ = friend;
    }

    /// A tile of an island's own ground: which, its level, whether trees fill it,
    /// and how each corner is slid, from which tile's middle and by how much.
    type Lies = ((i32, i32), i32, bool, [(usize, i32); 6]);

    /// Ground that lies as `lies` has it, and elsewhere at the level `level` gives.
    fn lain_as(lies: &[Lies], level: impl Fn(i32, i32) -> i32) -> Map {
        use common::corner::{Bend, Bends};
        use common_bevy::components::entity_type::decorator::Decorator;
        let wood = (0..common::cover::SITES.len()).fold(common::Cover::NONE, |cover, k| cover.with(k, common::Content::Pine));
        let tiles = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        for tile in (0..=14).flat_map(|far| Qrz::default().ring(far)) {
            let (z, wooded) = lies.iter().find(|lies| lies.0 == (tile.q, tile.r)).map_or_else(|| (level(tile.q, tile.r), false), |lies| (lies.1, lies.2));
            tiles.insert(Qrz { z, ..tile }, EntityType::Decorator(Decorator { cover: if wooded { wood } else { common::Cover::NONE }, is_solid: true }));
        }
        for &((q, r), _, _, corners) in lies {
            tiles.set_bends(q, r, Bends(corners.map(|(of, by)| Bend::slid(of, by))));
        }
        tiles
    }

    /// How many of the places a `kind` sets out from all over the tile `from` it
    /// does not come home to `place` from over `tiles`, held to a walk where
    /// `burden` has it.
    fn stay(kind: common_bevy::animal::Animal, tiles: &Map, from: (i32, i32), place: (i32, i32), burden: bool) -> usize {
        let [from, place] = [from, place].map(|(q, r)| tiles.get_by_qr(q, r).unwrap().0 + Qrz::Z);
        let places = (0..192).map(|k| (k, Vec2::from_angle(k as f32 * std::f32::consts::TAU / 24.0) * 0.15 * (k / 24 + 1) as f32));
        // Out to the tip of a bent corner, and a tile ends short of most so far out
        places.filter(|(_, off)| tiles.tile_at(from, Vec3::new(off.x, 0.0, off.y)) == from).filter(|(k, off)| {
            let (mut app, home) = ground();
            app.insert_resource(tiles.clone());
            app.world_mut().entity_mut(home).insert(Loc::new(place));
            let hunter = npc(&mut app, home, 0);
            bodied(&mut app, hunter, kind);
            let position = Position::new(from, Vec3::new(off.x, 0.0, off.y));
            app.world_mut().entity_mut(hunter).insert((Loc::new(from), position, Heading::from_slot((k * 7 % 24) as u8), Status { burden, returning: true, ..default() }));
            !live(&mut app, 800, |app| !app.world().get::<Status>(hunter).unwrap().returning)
        }).count()
    }

    /// On ground as islands were found to have it, a creature comes out of a tile
    /// by whichever side its way goes, from wherever in it it is. A search asks
    /// of a step its levels and what fills the tile and no more, so what else is
    /// in the way may turn it aside and never stop it.
    #[test]
    fn it_goes_every_step_its_way_has() {
        // Along a ridge pinched by a drop on either side to a tenth of a tile
        let ridge: [Lies; 6] = [
            ((0, 0), 0, false, [(1, 31), (2, 2), (0, 0), (0, 0), (1, -31), (2, 31)]),
            ((-1, 0), -2, false, [(0, -31), (0, 31), (0, -31), (2, 31), (1, 31), (0, -31)]),
            ((-1, 1), 0, false, [(2, -31), (0, 0), (0, 0), (0, 0), (1, -12), (0, 31)]),
            ((1, 0), 0, false, [(0, -27), (2, -19), (0, 0), (0, 0), (0, 0), (1, 2)]),
            ((1, -1), -2, false, [(0, -30), (2, -31), (1, -27), (0, 2), (0, 31), (0, -31)]),
            ((0, -1), 0, false, [(0, 0), (1, -31), (2, 31), (1, 31), (2, -31), (0, 0)]),
        ];
        // Up a ledge from between two drops, the deeper beside the way up
        let jump: [Lies; 7] = [
            ((0, 0), 0, false, [(1, -21), (1, -31), (1, 19), (0, -31), (2, -5), (0, 0)]),
            ((-1, 0), 0, false, [(0, 0), (0, 0), (1, -5), (0, -22), (2, -21), (0, 0)]),
            ((-1, 1), -8, false, [(0, -5), (2, -31), (0, 24), (2, -31), (0, 0), (1, -22)]),
            ((0, 1), -4, false, [(0, 19), (0, -3), (0, -8), (2, -31), (1, 24), (1, -31)]),
            ((1, 0), 2, false, [(0, -31), (2, -31), (0, 0), (1, -3), (2, 19), (0, -31)]),
            ((1, -1), -2, false, [(0, 31), (0, -9), (1, -31), (2, -31), (0, -21), (0, 20)]),
            ((0, -1), 0, false, [(0, 0), (1, 20), (2, -21), (0, 0), (0, 0), (0, 0)]),
        ];
        use common_bevy::animal::Animal::{Pig, Puma};
        let (ridge, jump) = (lain_as(&ridge, |_, _| 0), lain_as(&jump, |q, r| if r > 0 && q < 1 { -8 } else if r >= 0 && q > 0 { 2 } else { 0 }));
        for (kind, burden) in [(Pig, false), (Pig, true), (Puma, false), (Puma, true)] {
            let stayed = [stay(kind, &ridge, (0, 0), (1, -9), burden), stay(kind, &jump, (0, 0), (6, 0), burden)];
            assert_eq!(stayed, [0; 2], "a {kind:?} along the ridge and up the ledge, walking {burden}");
        }
    }

    /// Its forelegs down off a ledge, its hind legs on it yet and its nose at a
    /// wood, one on four legs turns and goes on by its way: it is ahead alone
    /// that is shut.
    #[test]
    fn it_comes_down_off_a_ledge_with_a_wood_before_it() {
        let ledge: [Lies; 7] = [
            ((0, 0), 0, false, [(1, 11), (0, -31), (2, 19), (0, 0), (0, 0), (0, 0)]),
            ((-1, 0), 0, true, [(0, 0); 6]),
            ((-1, 1), 0, true, [(0, 0); 6]),
            ((0, 1), 0, false, [(1, 19), (1, 7), (0, -31), (2, -23), (0, 0), (0, 0)]),
            ((1, 0), 2, false, [(1, -31), (0, -31), (0, -31), (2, 7), (0, 19), (2, -31)]),
            ((1, -1), 2, true, [(0, 0), (1, -31), (2, -31), (1, -31), (0, 11), (2, -31)]),
            ((0, -1), 0, false, [(0, -31), (0, -31), (2, 11), (0, 0), (0, 0), (1, -31)]),
        ];
        for returning in [false, true] {
            let (mut app, home) = ground();
            app.insert_resource(lain_as(&ledge, |_, _| 0));
            app.world_mut().entity_mut(home).insert(Loc::new(Qrz { q: -2, r: -7, z: 1 }));
            let hunter = npc(&mut app, home, 0);
            bodied(&mut app, hunter, common_bevy::animal::Animal::Puma);
            app.world_mut().get_mut::<Chase>(hunter).unwrap().roams = true;
            // Level with the ledge, over the tile at its foot, as it faces
            let (at, facing) = (Qrz { q: 0, r: 0, z: 3 }, Heading::from_slot(20));
            let body = (Loc::new(at), Position::new(at, Vec3::new(0.022, 0.0, -0.15)), facing, Turn { heading: facing, trunk: facing.radians(), ..Turn::default() });
            app.world_mut().entity_mut(hunter).insert((body, Status { returning, ..default() }));
            let hangs = |app: &App| {
                let one = app.world().entity(hunter);
                let frame = common_bevy::components::entity_type::actor::ActorIdentity::frame_of(one.get(), one.get());
                common_bevy::systems::movement::hangs(*one.get::<Position>().unwrap(), one.get::<Turn>().unwrap().trunk, frame, f32::INFINITY, app.world().resource::<Map>())
            };
            assert!(hangs(&app), "its hind legs hold it up");
            assert!(live(&mut app, 400, |app| app.world().get::<Loc>(hunter).unwrap().r < -3), "returning {returning}: it is at {:?}", app.world().get::<Position>(hunter));
        }
    }

    /// Over open ground it goes home by a tile it can walk onto, whichever of
    /// those nearer home a tree or a boulder fills.
    #[test]
    fn on_its_way_home_it_walks_into_no_full_tile() {
        use common_bevy::components::entity_type::decorator::Decorator;
        let full = (0..common::TILE_SLOTS as usize).fold(common::Cover::NONE, |cover, k| cover.with_boulder(k));
        for (q, r) in [(8, -1), (8, -2), (8, -3), (8, -4), (9, 0), (9, -4)] {
            let far = Qrz { q, r, z: 1 };
            for step in qrz::DIRECTIONS.into_iter().filter(|&step| (far + step).flat_distance(&Qrz::default()) < far.flat_distance(&Qrz::default())) {
                let (mut app, home) = ground();
                let hunter = npc(&mut app, home, 1);
                on_four(&mut app, hunter, true);
                app.world().resource::<Map>().insert(far + step - Qrz::Z, EntityType::Decorator(Decorator { cover: full, is_solid: true }));
                app.world_mut().entity_mut(hunter).insert((Loc::new(far), Position::at_tile(far), Status { returning: true, ..default() }));
                assert!(live(&mut app, 160, |app| !app.world().get::<Status>(hunter).unwrap().returning), "from {far:?}, {step:?} of it full, it stands at {:?}", app.world().get::<Loc>(hunter));
            }
        }
    }

    /// Led off round a long wall by a foe it has no more, a creature comes back
    /// to its place, a pack's to its post as a herd's to where that has gone: the
    /// way is as long as the wall, and past its end it is near its place and on
    /// the far side yet.
    #[test]
    fn with_its_foe_gone_it_comes_back_however_long_the_way() {
        for roams in [false, true] {
            let (mut app, home) = ground();
            let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
            for tile in (0..=44).flat_map(|far| Qrz::default().ring(far)) {
                let z = if tile.q == 4 && (-40..=36).contains(&tile.r) { 9 } else { 0 };
                map.insert(Qrz { z, ..tile }, EntityType::Decorator(default()));
            }
            app.insert_resource(map);
            app.world_mut().entity_mut(home).insert(Loc::new(Qrz { q: 14, r: 0, z: 1 }));
            let hunter = npc(&mut app, home, 0);
            on_four(&mut app, hunter, true);
            app.world_mut().get_mut::<Chase>(hunter).unwrap().roams = roams;
            let by = |app: &App| app.world().get::<Loc>(hunter).unwrap().flat_distance(&Qrz { q: 14, r: 0, z: 1 }) <= STROLL as i32;
            assert!(live(&mut app, 1600, by), "roams {roams}: it is at {:?}", app.world().get::<Loc>(hunter));
        }
    }

    #[test]
    fn past_its_leash_it_lets_go_and_takes_no_target_until_it_is_home() {
        let (mut app, home) = ground();
        let hunter = npc(&mut app, home, 1);
        let prey = actor(&mut app, Side::PLAYERS, 4);
        run(&mut app);
        assert_eq!(target_of(&app, hunter), Some(prey));

        let far = Loc::new(Qrz { q: LEASH + 1, r: 0, z: 1 });
        app.world_mut().entity_mut(hunter).insert(far);
        app.world_mut().entity_mut(prey).insert(Loc::new(Qrz { q: LEASH + 3, r: 0, z: 1 }));
        // The tree learns where they stand now
        app.update();
        run(&mut app);
        assert!(app.world().get::<Status>(hunter).unwrap().returning, "past the leash it goes home");
        assert_eq!(target_of(&app, hunter), None);
        run(&mut app);
        assert_eq!(target_of(&app, hunter), None, "on its way home it takes no target, though one stands beside it");

        app.world_mut().entity_mut(hunter).insert(Loc::new(Qrz { q: 1, r: 0, z: 1 }));
        run(&mut app);
        assert!(!app.world().get::<Status>(hunter).unwrap().returning, "home, it is returning no more");
    }

    #[test]
    fn a_stroll_keeps_near_home_and_to_one_spot_a_spell() {
        let dice = crate::dice::Dice::seeded(7);
        let (npc, other) = (Entity::from_raw_u32(1).unwrap(), Entity::from_raw_u32(2).unwrap());
        let home = Qrz { q: 3, r: -2, z: 1 };
        let at = |npc: Entity, ms: u64| spot(&dice, npc, home, Moment::from_millis(ms));
        let spells: Vec<Qrz> = (0..200).map(|spell| at(npc, spell * LINGER.as_millis() as u64)).collect();
        assert!(spells.iter().all(|spot| spot.flat_distance(&home) <= STROLL as i32), "never past its stroll");
        assert!(spells.windows(2).any(|pair| pair[0] != pair[1]), "a new spell, a new spot");
        assert!((0..200).any(|ms| at(npc, ms * 100) == at(npc, (ms + 1) * 100)), "and within one it keeps to its spot");
        assert!((0..200).any(|spell| at(npc, spell * 20_000) != at(other, spell * 20_000)), "each strolls its own way");
    }

    #[test]
    fn a_stroller_steps_nearer_its_spot_over_dry_ground_and_stands_once_there() {
        let (app, _) = ground();
        let (map, tree) = (app.world().resource::<Map>(), app.world().resource::<NNTree>());
        let (from, to) = (Qrz { q: 0, r: 0, z: 0 }, Qrz { q: 3, r: 0, z: 1 });
        let next = stroll(map, tree, from, to).unwrap();
        assert_eq!((next.flat_distance(&from), next.flat_distance(&to)), (1, 2), "one tile closer");
        assert_eq!(stroll(map, tree, Qrz { z: 0, ..to }, to), None, "there, it stands");
        for (q, r) in [(1, 0), (1, -1), (0, 1)] {
            map.set_water(map.get_by_qr(q, r).unwrap().0, Some(1));
        }
        assert!(stroll(map, tree, from, to).is_none_or(|next| map.water_at(next.q, next.r).is_none()), "it keeps its feet dry");
    }

    #[test]
    fn with_nothing_to_fight_it_walks_and_with_a_target_it_runs() {
        let (mut app, home) = ground();
        let hunter = npc(&mut app, home, 1);
        run(&mut app);
        assert!(app.world().get::<Status>(hunter).is_some_and(|status| status.burden), "strolling, it is held to a walk");
        actor(&mut app, Side::PLAYERS, 6);
        run(&mut app);
        assert!(app.world().get::<Status>(hunter).is_some_and(|status| !status.burden), "a target in sight, it runs");
    }

    /// Over open ground every step leads nearer, whatever the levels: a tile no
    /// nearer that lies level with the goal is as far from it as a nearer one a
    /// level off, and between two such it would go to and fro.
    #[test]
    fn a_step_over_open_ground_leads_nearer_and_onto_no_full_tile() {
        let (mut app, _) = ground();
        lay(&mut app, |q, _| (if q == 1 { -1 } else { 0 }, common::Cover::NONE));
        let full = (0..common::TILE_SLOTS as usize).fold(common::Cover::NONE, |cover, k| cover.with_boulder(k));
        let (from, goal) = (Qrz { q: 0, r: 0, z: 0 }, Qrz { q: 6, r: -2, z: 0 });
        let steps = |app: &App| nearer(app.world().resource::<Map>(), app.world().resource::<NNTree>(), from, None, goal).collect::<Vec<_>>();
        assert_eq!(steps(&app), [Qrz { q: 1, r: 0, z: -1 }, Qrz { q: 1, r: -1, z: -1 }]);
        lay(&mut app, |q, r| (if q == 1 { -1 } else { 0 }, if (q, r) == (1, 0) { full } else { common::Cover::NONE }));
        assert_eq!(steps(&app), [Qrz { q: 1, r: -1, z: -1 }]);
    }

    /// Lays the ground again, each tile's level and cover as `lies` says.
    fn lay(app: &mut App, lies: impl Fn(i32, i32) -> (i32, common::Cover)) {
        let tiles = Map::new(qrz::Map::new(1.0, common::grid::RISE));
        for q in -6..=LEASH + 8 {
            for r in -12..=12 {
                let (z, cover) = lies(q, r);
                tiles.insert(Qrz { q, r, z }, EntityType::Decorator(common_bevy::components::entity_type::decorator::Decorator { cover, is_solid: true }));
            }
        }
        app.insert_resource(tiles);
    }

    /// Runs the chase a server's tick at a time until `until` holds or
    /// `ticks` of them have, each actor's tile following where it stands.
    fn live(app: &mut App, ticks: usize, until: impl Fn(&App) -> bool) -> bool {
        for _ in 0..ticks {
            if until(app) {
                return true;
            }
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_millis(125));
            run(app);
            app.world_mut().run_system_once(crate::actor::update).unwrap();
            app.world_mut().run_system_once(crate::actor::lie).unwrap();
            app.world_mut().run_schedule(PostUpdate);
        }
        until(app)
    }

    fn stand(app: &mut App, ent: Entity, tile: Qrz) {
        app.world_mut().entity_mut(ent).insert(Loc::new(tile + Qrz::Z));
    }

    /// Whether `npc` stands where it strikes `foe`, on the ground.
    fn strikes(app: &App, npc: Entity, foe: Entity) -> bool {
        let at = |ent| *app.world().get::<Loc>(ent).unwrap();
        app.world().get::<AirTime>(npc).unwrap().state.grounded() && at(npc).distance(&at(foe)) <= REACH
    }

    #[test]
    fn no_ledge_a_player_hops_up_keeps_it_off() {
        for (ledge, comes) in [(1, true), (2, true), (3, true), (4, false)] {
            let (mut app, home) = ground();
            lay(&mut app, |q, _| (if q >= 5 { ledge } else { 0 }, common::Cover::NONE));
            let hunter = npc(&mut app, home, 1);
            let prey = actor(&mut app, Side::PLAYERS, 9);
            stand(&mut app, prey, Qrz { q: 9, r: 0, z: ledge });
            assert_eq!(live(&mut app, 120, |app| strikes(app, hunter, prey)), comes, "up a ledge of {ledge}");
            assert_eq!(target_of(&app, hunter).is_some(), comes, "and what it has no way to it does not take");
        }
    }

    /// From wherever in its tile and whichever way it faces, strolling, in a
    /// chase or slowed in one, over level ground or ground that dips at the
    /// ledge's foot, one goes up a ledge or a lone pillar in one jump, and is
    /// seen to begin it before it has left the ground.
    #[test]
    fn a_ledge_is_gone_up_in_one_jump() {
        const EDGE: i32 = 5;
        let line: fn(i32, i32) -> bool = |q, _| q >= EDGE;
        let pillar: fn(i32, i32) -> bool = |q, r| (q, r) == (EDGE, 0);
        let (level, dips): (fn(i32) -> i32, fn(i32) -> i32) = (|_| 0, |r| -(r % 2).abs());
        for (slowed, ledge, up, foot) in [
            (None, 2, line, level),
            (Some(1.0), 2, pillar, level),
            (Some(1.0), 3, line, dips),
            (Some(0.5), 2, line, dips),
            (Some(0.5), 3, pillar, level),
            (Some(0.3), 3, line, level),
        ] {
            for (n, four) in (0..24).flat_map(|n| [(n, false), (n, true)]) {
                let (mut app, home) = ground();
                lay(&mut app, |q, r| (if up(q, r) { ledge } else { foot(r) }, common::Cover::NONE));
                let climber = npc(&mut app, home, 1);
                on_four(&mut app, climber, four);
                match slowed {
                    // Strolling after its place, which is up there
                    None => {
                        stand(&mut app, home, Qrz { q: EDGE + STROLL as i32, r: 0, z: ledge });
                        app.world_mut().get_mut::<Chase>(climber).unwrap().roams = true;
                    }
                    Some(pace) => {
                        let prey = actor(&mut app, Side::PLAYERS, EDGE);
                        stand(&mut app, prey, Qrz { q: EDGE, r: 0, z: ledge });
                        app.world_mut().get_mut::<AttackRange>(climber).unwrap().0 = 0;
                        app.world_mut().get_mut::<Status>(climber).unwrap().slow(pace, 1000.0, 0.0);
                    }
                }
                let tile = Qrz { q: EDGE - 2, r: 0, z: 1 };
                let at = Vec2::from_angle(n as f32 * 2.4) * 0.8 * (n as f32 / 24.0).sqrt();
                app.world_mut().entity_mut(climber).insert((
                    Loc::new(tile),
                    Position::new(tile, Vec3::new(at.x, 0.0, at.y)),
                    Turn { heading: Heading::from_slot(n * 7), ..Turn::default() },
                ));
                let air = |app: &App| app.world().get::<AirTime>(climber).unwrap().state;
                let crouch = common_bevy::components::entity_type::actor::ActorIdentity::crouch_of(app.world().get::<EntityType>(climber), None, &common_bevy::settings::Settings::default());
                let (mut jumps, mut was) = (0, air(&app));
                let came = (0..1200).any(|_| {
                    live(&mut app, 1, |_| false);
                    let is = air(&app);
                    if was.grounded() && is.airborne() {
                        jumps += 1;
                        assert!(matches!(is, Air::Crouching { left, .. } if left == crouch.ms), "clients hear of its jump as {is:?}");
                    }
                    was = is;
                    is.grounded() && app.world().get::<Loc>(climber).unwrap().z == ledge + 1
                });
                assert!(came && jumps == 1, "at {slowed:?} up {ledge} from {at}, slot {}, on four legs {four}: came {came}, {jumps} jumps", n * 7 % 24);
            }
        }
    }

    /// Gone up a ledge at a run, from over a tile of its way it was never
    /// led from, one goes on from the top and does not come back down for it.
    #[test]
    fn a_ledge_gone_up_is_not_come_back_down() {
        for ledge in [2, 3] {
            for (n, four) in (0..24).flat_map(|n| [(n, false), (n, true)]) {
                let (mut app, home) = ground();
                lay(&mut app, |q, _| (if q >= 6 { ledge } else { 0 }, common::Cover::NONE));
                let hunter = npc(&mut app, home, 1);
                on_four(&mut app, hunter, four);
                let prey = actor(&mut app, Side::PLAYERS, 10);
                stand(&mut app, prey, Qrz { q: 10, r: 0, z: ledge });
                let tile = Qrz { q: 1, r: 0, z: 1 };
                let at = Vec2::from_angle(n as f32 * 2.4) * 0.8 * (n as f32 / 24.0).sqrt();
                app.world_mut().entity_mut(hunter).insert((Loc::new(tile), Position::new(tile, Vec3::new(at.x, 0.0, at.y))));
                let up = |app: &App| {
                    let (air, loc) = (app.world().get::<AirTime>(hunter).unwrap().state, app.world().get::<Loc>(hunter).unwrap());
                    air.grounded() && loc.z == ledge + 1
                };
                assert!(live(&mut app, 200, up), "up {ledge} from {at}, it never came up");
                let down = live(&mut app, 200, |app| strikes(app, hunter, prey) || app.world().get::<AirTime>(hunter).unwrap().state.airborne());
                assert!(down && strikes(&app, hunter, prey), "up {ledge} from {at}, it left the top at {:?}", app.world().get::<Loc>(hunter));
            }
        }
    }

    /// Down an edge, the highest it would come back up, to a foe at its foot
    /// or further off, a body on four legs goes on until it is down: with
    /// its forelegs out over the edge it is told of as on the ground under
    /// them.
    #[test]
    fn over_an_edge_it_goes_on_down() {
        const EDGE: i32 = 4;
        for (n, foe) in (0..24).flat_map(|n| [(n, EDGE + 1), (n, EDGE + 4)]) {
            let (mut app, home) = ground();
            lay(&mut app, |q, _| (if q < EDGE { 3 } else { 0 }, common::Cover::NONE));
            let hunter = npc(&mut app, home, 1);
            on_four(&mut app, hunter, true);
            let prey = actor(&mut app, Side::PLAYERS, foe);
            stand(&mut app, prey, Qrz { q: foe, r: 0, z: 0 });
            let tile = Qrz { q: 1, r: 0, z: 4 };
            let at = Vec2::from_angle(n as f32 * 2.4) * 0.8 * (n as f32 / 24.0).sqrt();
            app.world_mut().entity_mut(hunter).insert((Loc::new(tile), Position::new(tile, Vec3::new(at.x, 0.0, at.y))));
            let hangs = |app: &mut App| {
                app.world_mut().run_system_once(move |bodies: Query<Body>, map: Res<Map>| {
                    let body = bodies.get(hunter).unwrap();
                    body.airtime.state.grounded() && common_bevy::systems::movement::hangs(*body.position, body.turn.trunk, common_bevy::components::entity_type::actor::ActorIdentity::frame_of(body.typ, body.status), f32::INFINITY, &map)
                }).unwrap()
            };
            let (mut hung, mut ticks) = (0, 0);
            while !strikes(&app, hunter, prey) || hangs(&mut app) {
                live(&mut app, 1, |_| false);
                hung = if hangs(&mut app) { hung + 1 } else { 0 };
                ticks += 1;
                assert!(hung <= 2 && ticks < 200, "from {at} to a foe at {foe}: {hung} ticks over the edge, {ticks} in all");
            }
        }
    }

    /// A salamander hunting, on the floor tile `(q, r)` with its body straight
    /// behind it, west.
    fn long(app: &mut App, home: Entity, (q, r): (i32, i32)) -> Entity {
        use common_bevy::{animal::Animal, components::entity_type::actor::{ActorIdentity, ActorImpl, Approach, Origin, Resilience}};
        let body = ActorIdentity::Animal(Animal::Salamander);
        let hunter = npc(app, home, q);
        let at = Loc::new(app.world().resource::<Map>().get_by_qr(q, r).unwrap().0 + Qrz::Z);
        let east = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 });
        let behind = Behind::laid(at, east, body.length().unwrap(), app.world().resource::<Map>());
        let typ = EntityType::Actor(ActorImpl::new(Origin::Evolved, Approach::Direct, Resilience::Vital, body));
        app.world_mut().entity_mut(hunter).insert((typ, ActorAttributes::default(), at, Position::at_tile(*at), east, Turn { heading: east, trunk: east.radians(), ..Turn::default() }, behind));
        app.world_mut().flush();
        hunter
    }

    /// Every tile it lies on, its front's first
    fn lies(app: &App, ent: Entity) -> Vec<Loc> {
        lain(*app.world().get::<Loc>(ent).unwrap(), app.world().get::<Behind>(ent)).collect()
    }

    /// One longer than a tile comes round its foe, wherever about it that is,
    /// until its next blow would land there, its jaws' or its tail's, never
    /// turned sharper than it turns and never through it, and stands so.
    #[test]
    fn a_long_body_comes_round_until_its_blow_lands_and_stands() {
        let foes = || Qrz::default().ring(1).into_iter().chain(Qrz::default().ring(2)).chain(Qrz::default().ring(6)).filter(|foe| *foe != Qrz { q: -1, r: 0, z: 0 } && *foe != Qrz { q: -2, r: 0, z: 0 });
        for (foe, blow) in foes().flat_map(|foe| [(foe, AbilityType::Snap), (foe, AbilityType::Swipe)]) {
            let (mut app, home) = ground();
            lay(&mut app, |_, _| (0, common::Cover::NONE));
            app.world_mut().entity_mut(home).insert(Loc::new(Qrz { q: 8, r: 0, z: 1 }));
            let hunter = long(&mut app, home, (8, 0));
            let prey = actor(&mut app, Side::PLAYERS, 0);
            let at = Qrz { q: 8, r: 0, z: 0 } + foe;
            stand(&mut app, prey, at);
            app.world_mut().get_mut::<AttackRange>(hunter).unwrap().0 = 1;
            app.world_mut().entity_mut(hunter).insert(Bar(vec![blow]));
            let by = |app: &App| lands(blow, &lies(app, hunter), Loc::new(at + Qrz::Z), &Tuning::default());
            let mut ticks = 0;
            while !by(&app) {
                let front = **app.world().get::<Loc>(hunter).unwrap();
                app.world_mut().entity_mut(hunter).insert(Shut::of(front, [at + Qrz::Z]));
                live(&mut app, 1, |_| false);
                let tiles = lies(&app, hunter);
                assert!(tiles.len() == 4 && tiles.windows(3).all(|three| three[0].flat_distance(&three[2]) == 2), "to {foe:?} it lies double: {tiles:?}");
                assert!(tiles.iter().all(|tile| tile.flat_distance(&at) > 0), "it goes through {foe:?}: {tiles:?}");
                ticks += 1;
                assert!(ticks < 200, "its {blow:?} never came to {foe:?}, and it lies on {tiles:?}");
            }
            let stood = *app.world().get::<Loc>(hunter).unwrap();
            live(&mut app, 24, |_| false);
            assert_eq!(*app.world().get::<Loc>(hunter).unwrap(), stood, "by {foe:?} it did not stand");
        }
    }

    /// In at the end of a way a tile wide it backs out along the tiles it
    /// came over, and not while a foe stands where its tail would go.
    #[test]
    fn a_long_body_backs_out_of_a_dead_end() {
        for blocked in [false, true] {
            let (mut app, home) = ground();
            let lane = |q: i32, r: i32| q <= 0 || r == 0 && q <= 9;
            lay(&mut app, |q, r| (if lane(q, r) { 0 } else { 9 }, common::Cover::NONE));
            app.world_mut().entity_mut(home).insert(Loc::new(Qrz { q: 4, r: 0, z: 1 }));
            let hunter = long(&mut app, home, (2, 0));
            let bait = actor(&mut app, Side::PLAYERS, 9);
            app.world_mut().get_mut::<AttackRange>(hunter).unwrap().0 = 1;
            assert!(live(&mut app, 120, |app| app.world().get::<Loc>(hunter).unwrap().q == 8), "in to the end of it");
            app.world_mut().entity_mut(bait).despawn();
            let prey = actor(&mut app, Side::PLAYERS, 0);
            stand(&mut app, prey, Qrz { q: 0, r: 4, z: 0 });
            if blocked {
                let tail = **lies(&app, hunter).last().unwrap() - Qrz { q: 1, r: 0, z: 0 };
                app.world_mut().entity_mut(hunter).insert(Shut::of(*Loc::new(tail), [tail]));
            }
            let backed = live(&mut app, 120, |app| app.world().get::<Loc>(hunter).unwrap().q <= 6);
            assert_eq!(backed, !blocked, "it lies on {:?}", lies(&app, hunter));
            if backed {
                let heading = *app.world().get::<Heading>(hunter).unwrap();
                assert!(heading.turn_toward(Heading::from_hex(Qrz { q: 1, r: 0, z: 0 })).1 <= 3, "facing as it came");
                assert!(live(&mut app, 400, |app| lies(app, hunter).iter().any(|tile| tile.distance(&Loc::new(Qrz { q: 0, r: 4, z: 1 })) <= 1)), "and on to its foe: {:?}", lies(&app, hunter));
            }
        }
    }

    /// Up a ledge or a lone pillar, down one, and over rings of blockades, a
    /// long body comes to its foe, never off the ground, as high as it slinks
    /// and no higher; and at rest or on its way no two tiles it lies on are
    /// further apart than that.
    #[test]
    fn no_ledge_and_no_blockade_keeps_a_long_body_off() {
        const FOE: (i32, i32) = (10, 0);
        let blockade = common::building::Construct { kind: common::building::Kind::Blockade, of: common::Material::Hardwood }.raised(common::Cover::NONE).unwrap();
        let bare = common::Cover::NONE;
        let grounds: [(&str, Box<dyn Fn(i32, i32) -> (i32, common::Cover)>, bool); 7] = [
            ("up two", Box::new(move |q, _| (if q >= 5 { 2 } else { 0 }, bare)), true),
            ("up three", Box::new(move |q, _| (if q >= 5 { 3 } else { 0 }, bare)), true),
            ("up five", Box::new(move |q, _| (if q >= 5 { 5 } else { 0 }, bare)), false),
            ("down three", Box::new(move |q, _| (if q >= 5 { 0 } else { 3 }, bare)), true),
            ("up a stair of ledges", Box::new(move |q, _| (3 * ((q - 2) / 2).clamp(0, 4), bare)), true),
            ("onto a pillar", Box::new(move |q, r| (if (q, r) == FOE { 3 } else { 0 }, bare)), true),
            ("over blockades", Box::new(move |q, r| (0, if [3, 5].contains(&qrz::hex_distance((q, r), FOE)) { blockade } else { bare })), true),
        ];
        for (name, lies_at, comes) in grounds {
            let (mut app, home) = ground();
            lay(&mut app, &lies_at);
            app.world_mut().entity_mut(home).insert(Loc::new(Qrz { q: 1, r: 0, z: lies_at(1, 0).0 + 1 }));
            let hunter = long(&mut app, home, (1, 0));
            app.world_mut().get_mut::<AttackRange>(hunter).unwrap().0 = 1;
            app.world_mut().get_mut::<Chase>(hunter).unwrap().acquisition_range = LEASH as u32;
            let prey = actor(&mut app, Side::PLAYERS, FOE.0);
            stand(&mut app, prey, Qrz { q: FOE.0, r: FOE.1, z: lies_at(FOE.0, FOE.1).0 });
            let mut came = false;
            for _ in 0..300 {
                came |= live(&mut app, 1, |app| lies(app, hunter).iter().any(|tile| tile.distance(app.world().get::<Loc>(prey).unwrap()) <= 1));
                assert!(app.world().get::<AirTime>(hunter).unwrap().state.grounded(), "{name}: off the ground on {:?}", lies(&app, hunter));
                let tiles = lies(&app, hunter);
                assert!(tiles.windows(2).skip(1).all(|two| two[0].flat_distance(&two[1]) == 1 && (two[0].z - two[1].z).abs() <= 3), "{name}: {tiles:?}");
                if came { break; }
            }
            assert_eq!(came, comes, "{name}: it lies on {:?}", lies(&app, hunter));
        }
    }

    /// Over a chasm a tile wide, that no jump comes back up out of, a creature
    /// on two legs or four leaps to its foe, from wherever in its tile it
    /// comes, and a long one strides, none of them down in it ever; over one
    /// two tiles wide none comes, and none runs in.
    #[test]
    fn a_chasm_a_tile_wide_keeps_none_of_them_off() {
        const DEEP: i32 = 12;
        for (wide, comes) in [(1, true), (2, false)] {
            for kind in 0..3 {
                for side in -2..=2 {
                    let (mut app, home) = ground();
                    lay(&mut app, move |q, _| (if (6..6 + wide).contains(&q) { 0 } else { DEEP }, common::Cover::NONE));
                    app.world_mut().entity_mut(home).insert(Loc::new(Qrz { q: 1, r: 0, z: DEEP + 1 }));
                    let hunter = if kind == 2 { long(&mut app, home, (1, 0)) } else { npc(&mut app, home, 1) };
                    if kind < 2 {
                        let at = Qrz { q: 1, r: 0, z: DEEP + 1 };
                        app.world_mut().entity_mut(hunter).insert((Loc::new(at), Position::new(at, Vec3::new(0.0, 0.0, 0.3 * side as f32)), ActorAttributes::default()));
                        on_four(&mut app, hunter, kind == 1);
                    }
                    app.world_mut().get_mut::<AttackRange>(hunter).unwrap().0 = 1;
                    app.world_mut().get_mut::<Chase>(hunter).unwrap().acquisition_range = LEASH as u32;
                    let prey = actor(&mut app, Side::PLAYERS, 10);
                    stand(&mut app, prey, Qrz { q: 10, r: side, z: DEEP });
                    app.update();
                    let by = |app: &App| lies(app, hunter).iter().any(|tile| tile.distance(app.world().get::<Loc>(prey).unwrap()) <= 1) && app.world().get::<AirTime>(hunter).unwrap().state.grounded();
                    let mut came = false;
                    for _ in 0..300 {
                        came = live(&mut app, 1, by);
                        let at = app.world().get::<Loc>(hunter).unwrap();
                        assert!(at.z >= DEEP, "{wide} wide, kind {kind}, to {side}: it is down in it at {at:?}");
                        if came { break; }
                    }
                    assert_eq!(came, comes, "{wide} wide, kind {kind}, to {side}: at {:?}", app.world().get::<Loc>(hunter));
                }
            }
        }
    }

    /// To a foe at the bottom of a hole a tile wide a long body reaches down
    /// from the rim, its front over the foe's head and the rest of it up on
    /// the ground; and once that is gone it backs out the way it came, and
    /// goes to the next.
    #[test]
    fn a_long_body_reaches_down_a_hole_and_backs_out() {
        for deep in [2, 3, 4] {
            let (mut app, home) = ground();
            const HOLE: (i32, i32) = (8, 0);
            lay(&mut app, move |q, r| (if (q, r) == HOLE { 0 } else { deep }, common::Cover::NONE));
            app.world_mut().entity_mut(home).insert(Loc::new(Qrz { q: 3, r: 0, z: deep + 1 }));
            let hunter = long(&mut app, home, (3, 0));
            app.world_mut().get_mut::<AttackRange>(hunter).unwrap().0 = 1;
            let prey = actor(&mut app, Side::PLAYERS, HOLE.0);
            let foe = Qrz { q: HOLE.0, r: HOLE.1, z: 1 };
            app.world_mut().entity_mut(hunter).insert(Shut::of(foe, [foe]));
            let front = |app: &App| *app.world().get::<Loc>(hunter).unwrap();
            assert!(live(&mut app, 200, |app| front(app).distance(&Loc::new(foe)) <= 1 && front(app).flat_distance(&foe) == 0), "{deep} deep it came only to {:?}", front(&app));
            live(&mut app, 24, |_| false);
            assert!(front(&app).z > foe.z && front(&app).distance(&Loc::new(foe)) <= 1, "it hangs at {:?}", front(&app));
            let position = *app.world().get::<Position>(hunter).unwrap();
            let over = (position.tile.z - foe.z) as f32 * common::grid::RISE + position.offset.y;
            assert!((over - movement::HANGS).abs() < 0.05, "it hangs {over} over its foe");
            let snap = common_bevy::systems::targeting::Ground::of(common_bevy::message::AbilityType::Snap, lies(&app, hunter).into_iter(), app.world().get::<Heading>(hunter), &Tuning::default()).unwrap();
            assert!(snap.covers(Loc::new(foe)), "and snaps at it from there");
            assert!(lies(&app, hunter)[1..].iter().all(|tile| tile.z == deep + 1), "the rest of it is on the rim: {:?}", lies(&app, hunter));

            app.world_mut().entity_mut(prey).despawn();
            app.world_mut().entity_mut(hunter).insert(Shut::NONE);
            let heading = *app.world().get::<Heading>(hunter).unwrap();
            let next = actor(&mut app, Side::PLAYERS, 0);
            stand(&mut app, next, Qrz { q: 12, r: 3, z: deep });
            assert!(live(&mut app, 200, |app| front(app).flat_distance(&foe) == 1), "it stays in the hole at {:?}", front(&app));
            assert_eq!((front(&app).q, front(&app).r), (HOLE.0 - 1, HOLE.1), "out the way it came");
            assert!(app.world().get::<Heading>(hunter).unwrap().turn_toward(heading).1 <= 3, "backing");
            assert!(live(&mut app, 400, |app| lies(app, hunter).iter().any(|tile| tile.distance(app.world().get::<Loc>(next).unwrap()) <= 1)), "and on to the next: {:?}", lies(&app, hunter));
        }
    }

    /// Along a ridge a tile wide that turns at every other tile, too high to
    /// come back up, one runs to its target, or leaps from where it turns to
    /// where it comes round again, and never down off the edge, from wherever
    /// in its tile and whichever way it faces.
    #[test]
    fn a_ridge_is_run_along_and_not_off() {
        const HIGH: i32 = 6;
        let ridge: Vec<(i32, i32)> = [(0, 0), (1, 0), (2, 0), (2, 1), (2, 2), (3, 1), (4, 0), (5, 0), (6, -1), (6, 0), (6, 1), (7, 1), (8, 1)].to_vec();
        for (n, four) in (0..24).flat_map(|n| [(n, false), (n, true)]) {
            let (mut app, home) = ground();
            lay(&mut app, |q, r| (if ridge.contains(&(q, r)) { HIGH } else { 0 }, common::Cover::NONE));
            let hunter = npc(&mut app, home, 0);
            on_four(&mut app, hunter, four);
            let prey = actor(&mut app, Side::PLAYERS, 8);
            stand(&mut app, prey, Qrz { q: 8, r: 1, z: HIGH });
            let tile = Qrz { q: 0, r: 0, z: HIGH + 1 };
            let at = Vec2::from_angle(n as f32 * 2.4) * 0.7 * (n as f32 / 24.0).sqrt();
            app.world_mut().entity_mut(hunter).insert((
                Loc::new(tile),
                Position::new(tile, Vec3::new(at.x, 0.0, at.y)),
                Turn { heading: Heading::from_slot(n * 7), ..Turn::default() },
                ActorAttributes::default(),
            ));
            app.update();
            let came = live(&mut app, 400, |app| strikes(app, hunter, prey) || app.world().get::<Loc>(hunter).unwrap().z < HIGH);
            assert!(came && strikes(&app, hunter, prey), "from {at}, slot {}: at {:?}", n * 7 % 24, app.world().get::<Loc>(hunter));
        }
    }

    /// A ring of blockades with one player in it, and one more ring round
    /// that: gone over, each.
    #[test]
    fn no_ring_of_blockades_keeps_it_off() {
        let blockade = common::building::Construct { kind: common::building::Kind::Blockade, of: common::Material::Hardwood }.raised(common::Cover::NONE).unwrap();
        for four in [false, true] {
            let (mut app, home) = ground();
            lay(&mut app, |q, r| (0, if [3, 5].contains(&qrz::hex_distance((q, r), (9, 0))) { blockade } else { common::Cover::NONE }));
            let hunter = npc(&mut app, home, 1);
            on_four(&mut app, hunter, four);
            let prey = actor(&mut app, Side::PLAYERS, 9);
            stand(&mut app, prey, Qrz { q: 9, r: 0, z: 0 });
            assert!(live(&mut app, 200, |app| strikes(app, hunter, prey)), "on four legs {four}, it stands at {:?}", app.world().get::<Loc>(hunter));
        }
    }

    /// One whose target gets up where nothing leads lets it go and walks
    /// home, and does not take it again from there; one whose target only
    /// jumps keeps after it.
    #[test]
    fn a_target_with_no_way_to_it_is_let_go() {
        let (mut app, home) = ground();
        lay(&mut app, |q, r| (if qrz::hex_distance((q, r), (12, 0)) <= 2 { 6 } else { 0 }, common::Cover::NONE));
        let hunter = npc(&mut app, home, 5);
        let prey = actor(&mut app, Side::PLAYERS, 8);
        stand(&mut app, prey, Qrz { q: 8, r: 0, z: 0 });
        assert!(live(&mut app, 8, |app| target_of(app, hunter) == Some(prey)));

        stand(&mut app, prey, Qrz { q: 8, r: 0, z: 3 });
        app.world_mut().entity_mut(prey).insert((Heading::default(), AirTime { state: common_bevy::components::Air::Rising(60), ..default() }));
        live(&mut app, 2, |_| false);
        assert_eq!(target_of(&app, hunter), Some(prey), "in the air over ground it stands on, it is still come at");

        app.world_mut().entity_mut(prey).insert(AirTime::default());
        stand(&mut app, prey, Qrz { q: 12, r: 0, z: 6 });
        assert!(live(&mut app, 8, |app| app.world().get::<Status>(hunter).unwrap().returning), "up there it is let go");
        assert!(live(&mut app, 80, |app| !app.world().get::<Status>(hunter).unwrap().returning), "and it comes home");
        live(&mut app, 80, |_| false);
        assert_eq!(target_of(&app, hunter), None);
    }
}
