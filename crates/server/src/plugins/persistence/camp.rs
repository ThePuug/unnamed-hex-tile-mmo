//! A camp as the store keeps it. Its times are moments of the calendar,
//! kept as they are; what it holds is kept as a pile's is, each stack by
//! its number ([`stored`]).

use std::time::Duration;

use common_bevy::systems::When;
use qrz::Qrz;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use common_bevy::chart::Leg;

use super::stored;
use crate::systems::{
    haul::Trip,
    settlers::{Camp, Step},
};

/// A leg of a way as kept, each of its tiles as `[q, r, z]`, or in an older
/// row as `[q, r]`, the open ground there.
#[derive(Serialize, Deserialize)]
struct Stretch {
    from: Vec<i32>,
    by: Vec<i32>,
    to: Vec<i32>,
    steps: u32,
}

impl Stretch {
    fn of(leg: &Leg) -> Stretch {
        let tile = |tile: Qrz| vec![tile.q, tile.r, tile.z];
        Stretch { from: tile(leg.from), by: tile(leg.by), to: tile(leg.to), steps: leg.steps }
    }

    fn leg(&self, open: impl Fn(i32, i32) -> i32) -> Option<Leg> {
        let tile = |tile: &[i32]| match *tile {
            [q, r, z] => Some(Qrz { q, r, z }),
            [q, r] => Some(Qrz { q, r, z: open(q, r) }),
            _ => None,
        };
        Some(Leg { from: tile(&self.from)?, by: tile(&self.by)?, to: tile(&self.to)?, steps: self.steps })
    }
}

/// A wagon's trip as kept: its times the calendar's, what it carries as
/// a pile's is.
#[derive(Serialize, Deserialize)]
struct Road {
    to: (i32, i32),
    way: Vec<Stretch>,
    done: usize,
    /// The milliseconds of daytime put into the leg it is on.
    spare: u64,
    back: bool,
    counted: When,
    cargo: Vec<Value>,
}

#[derive(Serialize, Deserialize)]
struct State {
    arrives: When,
    arrived: bool,
    /// How many of its other settlers have walked in.
    #[serde(default)]
    joined: u8,
    /// The tiles an older row stood its things on, off any site: they are
    /// recalled as tiles to clear.
    #[serde(default, skip_serializing)]
    post: Option<(i32, i32)>,
    #[serde(default, skip_serializing)]
    own: Option<(i32, i32)>,
    #[serde(default, skip_serializing)]
    spare: Option<(i32, i32)>,
    #[serde(default, skip_serializing)]
    wagon: Option<(i32, i32)>,
    /// In older rows alone, whose `rising` stands off any site.
    #[serde(default, skip_serializing)]
    claimed: Option<bool>,
    /// What it has of the things it took down: hide, wood, stone.
    #[serde(default)]
    credit: (u32, u32, u32),
    #[serde(default)]
    clearing: Vec<(i32, i32)>,
    stock: Vec<Value>,
    worked: When,
    /// The one thing an older row has begun, as one of `risings`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rising: Option<(u32, (i32, i32), u64)>,
    /// What its planners have begun and not yet raised, one thing to a
    /// zone: the step, by its number, the tile, and the milliseconds of
    /// work its stage still wants.
    #[serde(default)]
    risings: Vec<(u32, (i32, i32), u64)>,
    /// What is loaded on its wagon.
    #[serde(default)]
    load: Vec<Value>,
    #[serde(default)]
    trip: Option<Road>,
}

/// What a camp holds that this build cannot play, as the store kept it,
/// each in the list it is written back into: a stack loaded or carried
/// keeps the player whose it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dormant {
    stock: Vec<Value>,
    load: Vec<Value>,
    cargo: Vec<Value>,
}

impl Dormant {
    /// Takes in what `other` holds, of a camp that is this one now. What
    /// its wagon carried is on this one's.
    pub fn join(&mut self, other: Dormant) {
        self.stock.extend(other.stock);
        self.load.extend(other.load.into_iter().chain(other.cargo));
    }

    /// How many things it holds.
    pub fn count(&self) -> usize {
        self.stock.len() + self.load.len() + self.cargo.len()
    }
}

/// `camp`, holding `dormant` besides, as the store keeps it. What its
/// trip carried is on its wagon once the trip is done.
pub fn kept(camp: &Camp, dormant: &Dormant) -> String {
    let still = |held: &[Value]| held.to_vec();
    let landed = if camp.trip.is_none() { still(&dormant.cargo) } else { Vec::new() };
    let state = State {
        arrives: camp.arrives,
        arrived: camp.arrived,
        joined: camp.joined,
        rising: None,
        risings: camp.rising.iter().map(|&(step, at, left)| (step.id(), at, left.as_millis() as u64)).collect(),
        post: None,
        own: None,
        spare: None,
        wagon: None,
        claimed: None,
        credit: (camp.credit.hide, camp.credit.wood, camp.credit.stone),
        clearing: camp.clearing.clone(),
        stock: camp.stock.iter().copied().map(stored::stack).chain(still(&dormant.stock)).collect(),
        worked: camp.worked,
        load: camp.load.iter().copied().map(stored::owned).chain(still(&dormant.load)).chain(landed).collect(),
        trip: camp.trip.as_ref().map(|trip| Road {
            to: trip.to,
            way: trip.way.iter().map(Stretch::of).collect(),
            done: trip.done,
            spare: trip.spare.as_millis() as u64,
            back: trip.back,
            counted: trip.counted,
            cargo: trip.cargo.iter().copied().map(stored::owned).chain(still(&dormant.cargo)).collect(),
        }),
    };
    serde_json::to_string(&state).expect("a camp serializes")
}

/// The camp `state` keeps, and what it holds that this build cannot
/// play. None where it cannot be read. One of an older row is to take
/// down what it stood off any site and what it had begun there, and build
/// with that again. `open` is the level of a column's open ground.
pub fn recalled(state: Value, open: impl Fn(i32, i32) -> i32) -> Option<(Camp, Dormant)> {
    let state: State = serde_json::from_value(state).ok()?;
    let mut dormant = Dormant::default();
    let (stock, unstocked) = stored::stacks(state.stock);
    let (load, unloaded) = stored::owneds(state.load);
    (dormant.stock, dormant.load) = (unstocked, unloaded);
    let trip = match state.trip {
        Some(road) => {
            let (cargo, lost) = stored::owneds(road.cargo);
            dormant.cargo = lost;
            let way = road.way.iter().map(|leg| leg.leg(&open)).collect::<Option<Vec<Leg>>>()?;
            Some(Trip { to: road.to, way, done: road.done, spare: Duration::from_millis(road.spare), stopped: false, back: road.back, counted: road.counted, cargo })
        }
        None => None,
    };
    // What a row with `claimed` had begun stands off any site too
    let (old, begun) = (state.claimed.is_some(), state.rising.map(|(_, at, _)| at));
    let camp = Camp {
        arrives: state.arrives,
        arrived: state.arrived,
        joined: state.joined,
        rising: state.risings.into_iter().chain(state.rising.filter(|_| !old)).filter_map(|(step, at, left)| Some((Step::kept_as(step)?, at, Duration::from_millis(left)))).collect(),
        credit: common::building::Needs { hide: state.credit.0, wood: state.credit.1, stone: state.credit.2 },
        clearing: state
            .clearing
            .into_iter()
            .chain([state.post, state.own, state.spare, state.wagon, begun.filter(|_| old)].into_iter().flatten())
            .collect(),
        stock,
        worked: state.worked,
        load,
        trip,
    };
    Some((camp, dormant))
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::{Material, Stack, Stackable};

    /// A camp comes back as it was kept, its times the calendar's own;
    /// what this build cannot play of its materials stays kept.
    #[test]
    fn a_camp_is_recalled_as_it_was_kept() {
        let mut camp = Camp::founded(When(1_000_000));
        camp.rising = vec![(Step::Clear, (5, 2), Duration::from_secs(40)), (Step::Home, (8, 2), Duration::from_secs(90))];
        camp.credit = common::building::Needs { hide: 1, wood: 8, stone: 2 };
        camp.clearing = vec![(5, 2), (6, 2)];
        camp.worked = When(1_500_000);
        camp.joined = 3;
        camp.stock = vec![Stack { kind: Stackable::Material(Material::Hide), count: 4 }];
        let whose = |who, material, count| crate::systems::haul::Owned { who, stack: Stack { kind: Stackable::Material(material), count } };
        camp.load = vec![whose(Some(common::network::Identity::Key([3; 16])), Material::Fibre, 2), whose(None, Material::Fibre, 1)];
        let leg = Leg { from: Qrz { q: 1, r: 2, z: 7 }, by: Qrz { q: 3, r: 4, z: 8 }, to: Qrz { q: 4, r: 4, z: 8 }, steps: 5 };
        let mut trip = Trip::begun((90, -40), vec![leg, leg], vec![whose(Some(common::network::Identity::Key([5; 16])), Material::Softwood, 9)], When(1_600_000));
        (trip.done, trip.spare, trip.back) = (1, Duration::from_millis(700), true);
        camp.trip = Some(trip);
        let coin = serde_json::json!({"coin": 1, "count": 2});
        let anns = serde_json::json!({"coin": 1, "count": 2, "provider": "key", "name": "ab"});
        let odd = Dormant { stock: vec![coin.clone()], load: vec![anns.clone()], cargo: vec![anns.clone(), coin] };
        let text = kept(&camp, &odd);
        let (back, dormant) = recalled(serde_json::from_str(&text).unwrap(), |_, _| 0).unwrap();
        assert_eq!((&back, &dormant), (&camp, &odd));
        let mut flat: Value = serde_json::from_str(&text).unwrap();
        flat["trip"]["way"] = serde_json::json!([{"from": [1, 2], "by": [3, 4], "to": [4, 4], "steps": 5}, {"from": [4, 4], "by": [4, 4], "to": [4, 4], "steps": 0}]);
        let way = recalled(flat, |q, _| q * 10).unwrap().0.trip.unwrap().way;
        assert_eq!((way.len(), way[0].from, way[0].to), (2, Qrz { q: 1, r: 2, z: 10 }, Qrz { q: 4, r: 4, z: 40 }), "an older way is over the open ground");
        let home = Camp { trip: None, ..camp };
        let (_, dormant) = recalled(serde_json::from_str(&kept(&home, &odd)).unwrap(), |_, _| 0).unwrap();
        assert_eq!((dormant.stock.len(), dormant.load.len(), dormant.cargo.len()), (1, 3, 0), "what a trip carried is on the wagon once it is done");
        assert!(recalled(serde_json::json!("no camp"), |_, _| 0).is_none());
        let old = serde_json::json!({"arrives": 5, "arrived": true, "post": [1, 2], "own": [3, -1], "spare": null, "wagon": null, "claimed": true, "fortifying": false, "stock": [], "worked": 9, "rising": [2, [4, 4], 100]});
        let (on, _) = recalled(old, |_, _| 0).unwrap();
        assert_eq!((on.clearing, on.rising), (vec![(1, 2), (3, -1), (4, 4)], Vec::new()), "what an old camp stood off its sites comes down, and what it had begun");
    }
}
