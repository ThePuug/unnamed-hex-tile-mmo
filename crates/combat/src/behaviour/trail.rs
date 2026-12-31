//! The way an NPC takes where its next step is not simply nearer: found
//! once, over all it can climb ([`Climb`]), and followed until it is walked
//! or what it leads to has moved.
//!
//! Most ground asks for none: where every step toward a goal is there on
//! foot ([`path::open`]) an NPC picks its steps by what it wants of them,
//! and no search is run. A wall, a ledge or a ring of blockades is what a
//! way is for.

use std::time::Duration;

use bevy::prelude::*;
use common_bevy::{components::Air, message::AbilityType, moment::Moment, path, resources::map::Map, systems::movement::Climb};
use qrz::Qrz;

/// The most tiles a search for a way opens: a way round what a camp raises,
/// or up the ledges of a hillside, is found well inside it, and a target
/// walled off costs no more.
const SEARCH: usize = 1500;

/// The most a search opens for a body longer than a tile, which opens a tile
/// once for each way into it, and for one on its way home: a chase leads as far
/// as its leash, round whatever stands between, and one that finds no way back
/// from it never comes.
const FAR: usize = 4 * SEARCH;

/// How long a goal no way led to is taken to have none still: a search that
/// fails opens every tile it may.
pub const SHUT: Duration = Duration::from_secs(3);

/// What leads an NPC to a goal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lead {
    /// Every step nearer is there on foot
    Open,
    /// By a way: the tile it steps onto next, and how many steps are left,
    /// that one among them
    Along(Qrz, usize),
    /// Nothing does
    Shut,
}

/// What a way is found for: a place, or to bring a blow to bear on a foe there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Goal {
    /// The floor tile it leads toward
    pub at: Qrz,
    /// The blow, of a body longer than a tile: it lands from where that lies,
    /// and its way is to lie so. Going straight serves no such goal
    pub blow: Option<AbilityType>,
}

impl From<Qrz> for Goal {
    fn from(at: Qrz) -> Self {
        Goal { at, blow: None }
    }
}

/// An NPC's way to where it is going, where it needs one.
#[derive(Clone, Component, Debug, Default)]
pub struct Trail {
    /// What the way is for, and from where that was last looked at with the
    /// ground open
    goal: Option<Goal>,
    open_from: Option<Qrz>,
    /// The tiles still to step onto, the next last
    way: Vec<Qrz>,
    /// The tile it was last led from
    led: Option<Qrz>,
    /// The goals no way led to of late, and when that was found: its place
    /// round a target, and the target
    shut: [Option<(Goal, Moment)>; 2],
    /// The tile a step off the ground is bound for, until it is down
    pub onto: Option<Qrz>,
    /// Since when it has sought, by its foe and rested, to bring the blow
    /// whose turn it is to bear on it
    pub seeks: Option<Moment>,
}

impl Trail {
    /// Whether no way was found a while ago at most to `goal`, or to a tile
    /// `climb` steps onto from there: what could come to the one could go on to
    /// the other. So a foe that walks about where nothing comes to it is not
    /// searched for at each tile.
    fn is_shut(&mut self, map: &Map, goal: Goal, climb: Climb, now: Moment) -> bool {
        let leads = |shut: Goal| shut == goal || shut.blow == goal.blow && goal.at.flat_distance(&shut.at) == 1 && climb.takes(map, goal.at, shut.at);
        let shut = self.shut.iter_mut().flatten().find(|&&mut (shut, since)| now.since(since) < SHUT && leads(shut));
        shut.map(|(shut, _)| *shut = goal).is_some()
    }

    /// Notes the step from the floor tile `from` onto `next` as one it goes
    /// through with, where it leaves the ground: a jump, a gap, or a drop past
    /// a walk.
    pub fn steps(&mut self, map: &Map, from: Qrz, next: Qrz) {
        if from.flat_distance(&next) > 1 || !Climb::WALK.takes(map, from, next) {
            self.onto = Some(next);
        }
    }

    /// Whether it has begun its jump, in `air`, to the tile it is for: it
    /// goes on ahead there, though it may have stood until now.
    pub fn takes_off(&self, air: Air) -> bool {
        self.onto.is_some() && matches!(air, Air::Crouching { .. } | Air::Rising(_) | Air::Striding { .. })
    }

    /// The step its way takes from `at`, a tile of it or one beside where it
    /// begins.
    pub fn onward(&self, at: Qrz) -> Option<Qrz> {
        let come = self.way.iter().rposition(|&tile| tile == at).unwrap_or(self.way.len());
        self.way[..come].last().copied()
    }

    /// The step its way takes after `next`, where that is the one it takes
    /// now.
    pub fn after(&self, next: Qrz) -> Option<Qrz> {
        match self.way.as_slice() {
            [.., after, now] if *now == next => Some(*after),
            _ => None,
        }
    }

    /// What leads from the floor tile `from`, by what `climb` steps, to
    /// `goal`: to the first tile `reached` holds of. A body longer than a tile
    /// goes by its turns from the tiles it `came` over, and may back onto
    /// them ([`path::search`]); `reached` is told how it would lie on a tile,
    /// two of those behind it, nearest first. A way once found is
    /// kept to while the goal stays: ground that looks open again a step
    /// along it may lead back into what it goes round.
    #[allow(clippy::too_many_arguments)]
    pub fn lead(&mut self, map: &Map, from: Qrz, came: &[Qrz], goal: impl Into<Goal>, reached: impl Fn(Qrz, &[Qrz]) -> bool, climb: Climb, now: Moment) -> Lead {
        self.within(if came.is_empty() { SEARCH } else { FAR }, map, from, came, goal.into(), reached, climb, now)
    }

    /// What leads it home from the floor tile `from`, to the first tile
    /// `reached` holds of about `place`, as [`Self::lead`] does, looked for as
    /// far as a chase may have led.
    #[allow(clippy::too_many_arguments)]
    pub fn lead_home(&mut self, map: &Map, from: Qrz, came: &[Qrz], place: Qrz, reached: impl Fn(Qrz, &[Qrz]) -> bool, climb: Climb, now: Moment) -> Lead {
        self.within(FAR, map, from, came, place.into(), reached, climb, now)
    }

    #[allow(clippy::too_many_arguments)]
    fn within(&mut self, most: usize, map: &Map, from: Qrz, came: &[Qrz], goal: Goal, reached: impl Fn(Qrz, &[Qrz]) -> bool, climb: Climb, now: Moment) -> Lead {
        if self.is_shut(map, goal, climb, now) {
            return Lead::Shut;
        }
        // A step begun to bring a blow to bear it goes through with, wherever its
        // foe has gone since, or it would sway about with every step of that
        let stays = self.led.replace(from) == Some(from);
        let begun = stays && !self.way.is_empty() && goal.blow.is_some() && self.goal.is_some_and(|had| had.blow == goal.blow);
        let same = self.goal == Some(goal) || begun;
        let last = came.first().copied();
        // On a tile it only cuts the corner of it goes on to the one its way
        // has next as from the tile it was on
        let cuts = |next: Qrz| last.is_some_and(|last| last.flat_distance(&next) == 1 && climb.takes(map, last, next)) && path::goes_on(came.get(1).copied(), next);
        let behind = came.iter().copied().find(|&tile| path::stands_on(map, tile));
        let backs = |next: Qrz| behind == Some(next) && came.len() > 1;
        let goes = |next: Qrz| climb.goes(map, from, next) && (path::goes_on(last, path::first_over(from, next)) || cuts(next) || backs(next));
        // What it has come to of its way is behind it, with whatever it went
        // over on its way there: a jump at a run leaves from a tile it was
        // never led from
        if let Some(come) = self.way.iter().rposition(|&tile| same && tile == from) {
            self.way.truncate(come);
        }
        if same {
            if self.open_from == Some(from) {
                return Lead::Open;
            }
            if let Some(&next) = self.way.last().filter(|&&next| goes(next)) {
                return Lead::Along(next, self.way.len());
            }
        }
        let open = || goal.blow.is_none() && path::open(map, from, last, goal.at, |at| reached(at, &[]));
        let on_one = !self.way.is_empty();
        (self.goal, self.open_from) = (Some(goal), None);
        self.way.clear();
        if !on_one && open() {
            self.open_from = Some(from);
            return Lead::Open;
        }
        let Some(mut way) = path::search(map, from, came, goal.at, &reached, climb, most) else {
            self.goal = None;
            self.shut = [Some((goal, now)), self.shut[0].filter(|&(shut, _)| shut != goal)];
            return Lead::Shut;
        };
        // As short as straight, and on foot: the ground is open again
        if way.len() as i32 <= from.flat_distance(&goal.at) && open() || way.is_empty() {
            self.open_from = Some(from);
            return Lead::Open;
        }
        way.reverse();
        self.way = way;
        Lead::Along(self.way[self.way.len() - 1], self.way.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::components::entity_type::{decorator::Decorator, EntityType};

    /// Flat ground 14 tiles round the origin, each tile's level as `lies`
    /// says.
    fn ground(lies: impl Fn(i32, i32) -> i32) -> Map {
        wide(14, lies)
    }

    /// The same, `far` tiles round it.
    fn wide(far: i32, lies: impl Fn(i32, i32) -> i32) -> Map {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        for q in -far..=far {
            for r in (-far).max(-q - far)..=far.min(-q + far) {
                map.insert(Qrz { q, r, z: lies(q, r) }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
            }
        }
        map
    }

    /// Follows its lead from `from` to `goal`, a step at a time, onto the
    /// first nearer tile where the ground is open: the tiles stepped onto.
    fn follow(map: &Map, from: Qrz, goal: Qrz) -> Option<Vec<Qrz>> {
        let (mut trail, mut at, mut came) = (Trail::default(), from, Vec::new());
        while at != goal {
            at = match trail.lead(map, at, &[], goal, |at, _| at == goal, Climb::BOUND, Moment::ZERO) {
                Lead::Open => map.steps(at, Climb::WALK).find(|next| next.flat_distance(&goal) < at.flat_distance(&goal))?,
                Lead::Along(next, _) => next,
                Lead::Shut => return None,
            };
            came.push(at);
            assert!(came.len() < 60, "it goes on and on: {came:?}");
        }
        Some(came)
    }

    #[test]
    fn open_ground_asks_for_no_way() {
        let map = ground(|_, _| 0);
        let (from, goal) = (Qrz { q: -6, r: 0, z: 0 }, Qrz { q: 6, r: 0, z: 0 });
        assert_eq!(Trail::default().lead(&map, from, &[], goal, |at, _| at == goal, Climb::BOUND, Moment::ZERO), Lead::Open);
        assert_eq!(follow(&map, from, goal).map(|came| came.len()), Some(12));
    }

    /// A pocket open toward the one inside it: straight at its goal lies a
    /// wall, and the way leads out and round without turning back in.
    #[test]
    fn a_pocket_is_left_and_gone_round() {
        let wall = |q: i32, r: i32| q == 2 && (-4..=2).contains(&r) || (r == -4 || r == 2) && (-3..=2).contains(&q);
        let map = ground(move |q, r| if wall(q, r) { 9 } else { 0 });
        let (from, goal) = (Qrz { q: 0, r: 0, z: 0 }, Qrz { q: 6, r: -2, z: 0 });
        let came = follow(&map, from, goal).expect("there is a way round");
        assert!(came.iter().all(|at| at.z == 0) && came.len() > 6, "{came:?}");
    }

    /// Up a pillar no bound tops nothing leads, and it is not looked for
    /// again at once.
    #[test]
    fn a_perch_out_of_reach_is_shut_for_a_while() {
        let map = ground(|q, r| if (q, r) == (4, 0) { 4 } else { 0 });
        let (from, goal) = (Qrz { q: 0, r: 0, z: 0 }, Qrz { q: 4, r: 0, z: 4 });
        let mut trail = Trail::default();
        assert_eq!(trail.lead(&map, from, &[], goal, |at, _| at == goal, Climb::BOUND, Moment::ZERO), Lead::Shut);
        // A ledge beside it, and it can be come to by that
        map.insert(Qrz { q: 3, r: 0, z: 2 }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
        map.remove(Qrz { q: 3, r: 0, z: 0 });
        assert_eq!(trail.lead(&map, from, &[], goal, |at, _| at == goal, Climb::BOUND, Moment::ZERO + SHUT / 2), Lead::Shut, "not yet looked for again");
        assert!(matches!(trail.lead(&map, from, &[], goal, |at, _| at == goal, Climb::BOUND, Moment::ZERO + SHUT), Lead::Along(..)));
    }

    /// Behind a wall as long as its chase was, a way home is found that a foe
    /// there would not be followed by.
    #[test]
    fn a_way_home_is_looked_for_further_than_one_to_a_foe() {
        let map = wide(44, |q, r| if q == 4 && (-40..=40).contains(&r) { 9 } else { 0 });
        let (from, home) = (Qrz { q: 0, r: 0, z: 0 }, Qrz { q: 8, r: 0, z: 0 });
        let there = |at: Qrz, _: &[Qrz]| at == home;
        assert_eq!(Trail::default().lead(&map, from, &[], home, there, Climb::BOUND, Moment::ZERO), Lead::Shut);
        assert!(matches!(Trail::default().lead_home(&map, from, &[], home, there, Climb::BOUND, Moment::ZERO), Lead::Along(_, left) if left > 40));
    }

    /// One walking about on ground nothing comes to is not looked for at each
    /// tile of it, but once it has come down it is.
    #[test]
    fn a_perch_is_shut_wherever_on_it_a_foe_walks() {
        let map = ground(|q, r| if (4..=6).contains(&q) && r.abs() <= 1 { 4 } else { 0 });
        let (from, now) = (Qrz { q: 0, r: 0, z: 0 }, Moment::ZERO);
        let mut trail = Trail::default();
        let mut lead = |goal: Qrz, now: Moment| {
            let searched = std::cell::Cell::new(false);
            let lead = trail.lead(&map, from, &[], goal, |at, _| { searched.set(true); at == goal }, Climb::BOUND, now);
            (lead, searched.get())
        };
        let on = |q: i32| Qrz { q, r: 0, z: 4 };
        assert_eq!(lead(on(4), now), (Lead::Shut, true));
        assert_eq!(lead(on(5), now), (Lead::Shut, false));
        assert_eq!(lead(on(6), now), (Lead::Shut, false), "a step at a time");
        assert_eq!(lead(on(4), now), (Lead::Shut, true), "and no further");
        assert_eq!(lead(on(5), now + SHUT), (Lead::Shut, true), "nor for longer than one that stands");
        assert_ne!(lead(Qrz { q: 7, r: 0, z: 0 }, now + SHUT).0, Lead::Shut);
    }
}
